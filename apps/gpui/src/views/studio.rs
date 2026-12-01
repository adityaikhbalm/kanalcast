use super::helpers::{inset_card, kv_row, panel_card, pill_tab, tag_badge};
use crate::media::{VideoFramePlayer, VideoPlaybackFrame, generate_demo_video, scaled_even_dimensions};
use crate::state::AppStore;
use crate::state::Locale;
use crate::state::studio::{
    ClipBuilderMode, StudioPlatformTarget, StudioToolTab, apply_crop_pan, clamp_clip_range,
    compute_crop_box_rect, compute_montage_total_sec, format_mm_ss, update_yt_title_and_score,
};
use crate::theme::Palette;
use gpui::prelude::FluentBuilder;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_component::{Sizable, StyledExt};
use kanalcast_core::http::kanalcast_temp_dir;
use kanalcast_core::models::VerticalCropMode;
use kanalcast_core::seo::import_project;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const STAGE_WIDTH: f32 = 544.0;
const STAGE_HEIGHT: f32 = 306.0;

pub struct StudioView {
    store: Entity<AppStore>,
    player: Arc<VideoFramePlayer>,
    current_frame: Option<VideoPlaybackFrame>,
    title_input: Entity<InputState>,
    pan_slider: Entity<SliderState>,
    timeline_slider: Entity<SliderState>,
    _subscriptions: Vec<Subscription>,
    _frame_task: Task<()>,
}

impl Drop for StudioView {
    fn drop(&mut self) {
        self.player.stop();
    }
}

impl StudioView {
    pub fn new(store: Entity<AppStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial_title = store.read(cx).studio.yt_title.clone();
        let initial_pan = store.read(cx).studio.crop_x_offset;

        let title_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Tulis judul YouTube untuk analisa CTR real-time...")
                .default_value(initial_title)
        });

        let pan_slider = cx.new(|_| {
            SliderState::new()
                .min(-1.0)
                .max(1.0)
                .step(0.05)
                .default_value(SliderValue::Single(initial_pan))
        });

        let timeline_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(1000.0)
                .step(1.0)
                .default_value(SliderValue::Single(0.0))
        });

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.observe(&store, |_, _, cx| cx.notify()));

        subscriptions.push(cx.subscribe_in(
            &title_input,
            window,
            |this, state, ev, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    let next = state.read(cx).value().to_string();
                    this.store.update(cx, |s, cx| {
                        update_yt_title_and_score(&mut s.studio, next);
                        cx.notify();
                    });
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &pan_slider,
            window,
            |this, _, ev: &SliderEvent, _, cx| {
                let SliderEvent::Change(val) = ev;
                let pan = apply_crop_pan(val.start());
                this.store.update(cx, |s, cx| {
                    s.studio.crop_x_offset = pan;
                    cx.notify();
                });
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &timeline_slider,
            window,
            |this, _, ev: &SliderEvent, _, cx| {
                let SliderEvent::Change(val) = ev;
                let permille = val.start().clamp(0.0, 1000.0) as f64;
                let dur = {
                    let s = this.store.read(cx);
                    s.studio
                        .project
                        .as_ref()
                        .and_then(|p| p.probe.as_ref())
                        .map(|p| p.duration_sec)
                        .unwrap_or(10.0)
                        .max(1.0)
                };
                let target_sec = (permille / 1000.0) * dur;
                this.seek_to(target_sec, cx);
            },
        ));

        let player = Arc::new(VideoFramePlayer::new());
        let (init_video, init_sec, init_dur) = {
            let s = store.read(cx);
            let path = s.studio.project.as_ref().and_then(|pr| {
                pr.master_video_path
                    .as_deref()
                    .or(pr.share_video_path.as_deref())
                    .map(PathBuf::from)
            });
            let (w, h, d) = s
                .studio
                .project
                .as_ref()
                .and_then(|pr| pr.probe.as_ref())
                .map(|pb| (pb.width, pb.height, pb.duration_sec.max(1.0)))
                .unwrap_or((1280, 720, 10.0));
            (path.map(|p| (p, w, h, s.config.ffmpeg_bin.clone())), s.studio.clip_start, d)
        };
        if let Some((path, w, h, ffmpeg_bin)) = init_video {
            let (out_w, out_h) = scaled_even_dimensions(w, h, 640, 360);
            let target = init_sec.clamp(0.0, init_dur);
            player.decode_frame_async(ffmpeg_bin, path, target, out_w, out_h);
            let permille = ((target / init_dur) * 1000.0).clamp(0.0, 1000.0) as f32;
            timeline_slider.update(cx, |sl, cx| {
                sl.set_value(SliderValue::Single(permille), window, cx);
            });
        }

        let frame_task = cx.spawn_in(window, async move |this, cx| {
            loop {
                let (playing, delay_ms) = this
                    .read_with(cx, |view, cx| {
                        let p = view.store.read(cx).studio.is_playing;
                        (p, if p { 16 } else { 90 })
                    })
                    .unwrap_or((false, 120));

                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;

                let Ok(()) = this.update_in(cx, |view, window, cx| {
                    let latest = view.player.latest_frame();
                    let cur_seq = view.current_frame.as_ref().map(|f| f.seq).unwrap_or(0);
                    if let Some(frame) = latest {
                        if frame.seq > cur_seq {
                            let ts = frame.timestamp_sec;
                            if let Some(prev) = view.current_frame.replace(frame) {
                                let _ = window.drop_image(prev.image);
                            }
                            if playing {
                                let dur = view.store.update(cx, |s, _| {
                                    s.studio.playback_sec = ts;
                                    s.studio
                                        .project
                                        .as_ref()
                                        .and_then(|p| p.probe.as_ref())
                                        .map(|p| p.duration_sec)
                                        .unwrap_or(10.0)
                                        .max(1.0)
                                });
                                let permille = ((ts / dur) * 1000.0).clamp(0.0, 1000.0) as f32;
                                view.timeline_slider.update(cx, |sl, cx| {
                                    sl.set_value(SliderValue::Single(permille), window, cx);
                                });
                            }
                            cx.notify();
                        }
                    }
                }) else {
                    break;
                };
            }
        });

        Self {
            store,
            player,
            current_frame: None,
            title_input,
            pan_slider,
            timeline_slider,
            _subscriptions: subscriptions,
            _frame_task: frame_task,
        }
    }

    fn active_video_info(&self, cx: &App) -> Option<(PathBuf, u32, u32, f64, String)> {
        let store = self.store.read(cx);
        let proj = store.studio.project.as_ref()?;
        let path_str = proj
            .master_video_path
            .as_deref()
            .or(proj.share_video_path.as_deref())?;
        let (w, h, dur) = proj
            .probe
            .as_ref()
            .map(|p| (p.width, p.height, p.duration_sec))
            .unwrap_or((1280, 720, 30.0));
        Some((
            PathBuf::from(path_str),
            w,
            h,
            dur.max(1.0),
            store.config.ffmpeg_bin.clone(),
        ))
    }

    fn seek_to(&mut self, target_sec: f64, cx: &mut Context<Self>) {
        let Some((path, src_w, src_h, dur, ffmpeg_bin)) = self.active_video_info(cx) else {
            return;
        };
        let clamped = target_sec.clamp(0.0, dur);
        let (out_w, out_h) = scaled_even_dimensions(src_w, src_h, 640, 360);

        let playing = self.store.update(cx, |s, cx| {
            s.studio.playback_sec = clamped;
            cx.notify();
            s.studio.is_playing
        });

        if playing {
            self.player
                .start_playback_stream(ffmpeg_bin, path, clamped, out_w, out_h, 24);
        } else {
            self.player
                .decode_frame_async(ffmpeg_bin, path, clamped, out_w, out_h);
        }
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        let Some((path, src_w, src_h, dur, ffmpeg_bin)) = self.active_video_info(cx) else {
            return;
        };
        let (out_w, out_h) = scaled_even_dimensions(src_w, src_h, 640, 360);
        let (now_playing, start_sec) = self.store.update(cx, |s, cx| {
            s.studio.is_playing = !s.studio.is_playing;
            if s.studio.playback_sec >= dur - 0.2 {
                s.studio.playback_sec = s.studio.clip_start;
            }
            cx.notify();
            (s.studio.is_playing, s.studio.playback_sec)
        });

        if now_playing {
            self.player
                .start_playback_stream(ffmpeg_bin, path, start_sec, out_w, out_h, 24);
        } else {
            self.player.stop();
        }
    }

    fn import_path_async(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.player.stop();
        let cfg = self.store.update(cx, |s, cx| {
            s.studio.is_playing = false;
            s.studio.busy_message = Some(format!("Loading {}...", path.display()));
            s.studio.status_banner = None;
            cx.notify();
            s.config.clone()
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { import_project(&path, &cfg) })
                .await;

            let _ = this.update_in(cx, |view, window, cx| {
                match result {
                    Ok(imported) => {
                        let msg = format!("Loaded project: {}", imported.name);
                        view.store.update(cx, |s, cx| {
                            let cfg = s.config.clone();
                            s.studio.apply_imported_project(imported, &cfg);
                            s.studio.busy_message = None;
                            s.studio.status_banner = Some((false, msg));
                            cx.notify();
                        });
                        let (title, start) = {
                            let s = view.store.read(cx);
                            (s.studio.yt_title.clone(), s.studio.clip_start)
                        };
                        view.title_input.update(cx, |input, cx| {
                            input.set_value(title, window, cx);
                        });
                        view.player.clear_cached_frame();
                        view.seek_to(start, cx);
                    }
                    Err(e) => {
                        view.store.update(cx, |s, cx| {
                            s.studio.busy_message = None;
                            s.studio.status_banner = Some((true, e.to_string()));
                            cx.notify();
                        });
                    }
                }
            });
        })
        .detach();
    }

    fn pick_video_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    rfd::FileDialog::new()
                        .add_filter("Video Files", &["mp4", "mov", "mkv", "webm"])
                        .pick_file()
                })
                .await;

            if let Some(path) = picked {
                let _ = this.update_in(cx, |view, window, cx| {
                    view.import_path_async(path, window, cx);
                });
            }
        })
        .detach();
    }

    fn pick_project_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move { rfd::FileDialog::new().pick_folder() })
                .await;

            if let Some(path) = picked {
                let _ = this.update_in(cx, |view, window, cx| {
                    view.import_path_async(path, window, cx);
                });
            }
        })
        .detach();
    }

    fn load_demo_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.player.stop();
        let (ffmpeg_bin, cfg) = self.store.update(cx, |s, cx| {
            s.studio.is_playing = false;
            s.studio.busy_message = Some("Generating 1280x720 demo MP4 via FFmpeg...".into());
            s.studio.status_banner = None;
            cx.notify();
            (s.config.ffmpeg_bin.clone(), s.config.clone())
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let demo_path = generate_demo_video(&ffmpeg_bin)?;
                    let imported = import_project(&demo_path, &cfg)?;
                    anyhow::Ok(imported)
                })
                .await;

            let _ = this.update_in(cx, |view, window, cx| match result {
                Ok(imported) => {
                    view.store.update(cx, |s, cx| {
                        let cfg = s.config.clone();
                        s.studio.apply_imported_project(imported, &cfg);
                        s.studio.busy_message = None;
                        s.studio.status_banner =
                            Some((false, "Demo Video 16:9 ready. Click Play for 24fps GPU preview!".into()));
                        cx.notify();
                    });
                    let title = view.store.read(cx).studio.yt_title.clone();
                    view.title_input.update(cx, |input, cx| {
                        input.set_value(title, window, cx);
                    });
                    view.seek_to(1.0, cx);
                }
                Err(e) => {
                    view.store.update(cx, |s, cx| {
                        s.studio.busy_message = None;
                        s.studio.status_banner = Some((true, format!("Demo error: {e}")));
                        cx.notify();
                    });
                }
            });
        })
        .detach();
    }

    fn render_vertical_clip_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((input_path, _, _, _, _)) = self.active_video_info(cx) else {
            self.store.update(cx, |s, cx| {
                s.studio.status_banner =
                    Some((true, "Load MP4 or Demo Video first before rendering.".into()));
                cx.notify();
            });
            return;
        };

        let (cfg, preset) = self.store.update(cx, |s, cx| {
            s.studio.busy_message = Some("Rendering 9:16 clip via FFmpeg (kanalcast-core)...".into());
            s.studio.status_banner = None;
            cx.notify();
            (s.config.clone(), s.studio.build_active_preset())
        });

        cx.spawn_in(window, async move |this, cx| {
            let out_dir = kanalcast_temp_dir().join("kanalcast_gpui_renders");
            let stamp = chrono::Utc::now().format("%H%M%S");
            let out_path = out_dir.join(format!("gpui_clip_{stamp}.mp4"));

            let result = cx
                .background_executor()
                .spawn(async move {
                    let _ = std::fs::create_dir_all(&out_dir);
                    let media = kanalcast_core::media::MediaEngine::from_config(&cfg);
                    media.render_vertical_clip(&input_path, &out_path, &preset, None)
                })
                .await;

            let _ = this.update_in(cx, |view, _, cx| match result {
                Ok(clip) => {
                    let banner = format!(
                        "Rendered 9:16 clip ({}x{}, {:.1}s) -> {}",
                        clip.width, clip.height, clip.duration_sec, clip.output_path
                    );
                    view.store.update(cx, |s, cx| {
                        s.studio.busy_message = None;
                        s.studio.rendered_clips.insert(0, clip);
                        s.studio.status_banner = Some((false, banner));
                        cx.notify();
                    });
                }
                Err(e) => {
                    view.store.update(cx, |s, cx| {
                        s.studio.busy_message = None;
                        s.studio.status_banner = Some((true, format!("Render failed: {e}")));
                        cx.notify();
                    });
                }
            });
        })
        .detach();
    }
}

impl Render for StudioView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let p = Palette::for_mode(store.theme_mode);
        let is_en = store.locale == Locale::En;
        let studio = &store.studio;

        let loaded_path = studio
            .project
            .as_ref()
            .and_then(|pr| {
                pr.master_video_path
                    .as_deref()
                    .or(pr.share_video_path.as_deref())
                    .or(Some(pr.root_dir.as_str()))
            })
            .unwrap_or(if is_en {
                "No video loaded yet (click Pilih MP4 or Demo Video 16:9)"
            } else {
                "Belum ada video dimuat (klik Pilih MP4 atau Demo Video 16:9)"
            })
            .to_string();

        let (src_w, src_h, duration) = studio
            .project
            .as_ref()
            .and_then(|pr| pr.probe.as_ref())
            .map(|pb| (pb.width, pb.height, pb.duration_sec.max(1.0)))
            .unwrap_or((1280, 720, 10.0));

        let crop_rect = compute_crop_box_rect(studio.crop_mode, studio.crop_x_offset, src_w, src_h);
        let show_side_dimmers = !matches!(
            studio.crop_mode,
            VerticalCropMode::PadBlur | VerticalCropMode::PadSolid
        );

        let left_scrim_w = STAGE_WIDTH * crop_rect.left_frac;
        let box_w = STAGE_WIDTH * crop_rect.width_frac;
        let right_scrim_left = left_scrim_w + box_w;
        let top_dead_h = STAGE_HEIGHT * 0.11;
        let bottom_dead_h = STAGE_HEIGHT * crop_rect.safe_bottom_frac;

        div()
            .v_flex()
            .gap_4()
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .child(
                        div()
                            .v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xl()
                                    .font_bold()
                                    .text_color(p.text)
                                    .child("Studio & Auto-Clip 9:16"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(p.text_muted)
                                    .child(if is_en {
                                        "Native GPUI Direct3D preview + Safe-Zone 9:16 overlay + kanalcast-core FFmpeg render."
                                    } else {
                                        "Preview GPU Direct3D native + Overlay Zona Aman 9:16 + Render FFmpeg kanalcast-core."
                                    }),
                            ),
                    )
                    .child(tag_badge(
                        "120 FPS GPUI Native",
                        p.accent_soft,
                        p.accent,
                        p.accent_border,
                    )),
            )
            // Source Import Bar
            .child(
                panel_card(&p)
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(220.0))
                                    .overflow_hidden()
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(p.bg_inset)
                                    .border_1()
                                    .border_color(p.border)
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .child(loaded_path),
                            )
                            .child(
                                div()
                                    .h_flex()
                                    .flex_wrap()
                                    .flex_shrink_0()
                                    .gap_2()
                                    .child(
                                        Button::new("btn-pick-mp4")
                                            .primary()
                                            .label(if is_en { "Pick MP4" } else { "Pilih MP4" })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.pick_video_file(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("btn-pick-dir")
                                            .label(if is_en { "Pick Folder" } else { "Pilih Folder" })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.pick_project_folder(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("btn-demo-video")
                                            .label("Demo Video 16:9")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.load_demo_video(window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("btn-render-916")
                                            .warning()
                                            .label(if is_en { "Render 9:16" } else { "Render Klip 9:16" })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.render_vertical_clip_action(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .when_some(studio.busy_message.clone(), |el, busy| {
                        el.child(tag_badge(busy, p.amber_soft, p.amber, p.amber_border))
                    })
                    .when_some(studio.status_banner.clone(), |el, (is_err, text)| {
                        let (bg, fg, br) = if is_err {
                            (p.danger_soft, p.danger, p.danger_border)
                        } else {
                            (p.accent_soft, p.accent, p.accent_border)
                        };
                        el.child(tag_badge(text, bg, fg, br))
                    }),
            )
            // Main 2-Column Studio Grid
            .child(
                div()
                    .h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_4()
                    .items_start()
                    // Left Column: Stage + Playback + Tool Deck
                    .child(
                        div()
                            .v_flex()
                            .flex_shrink_0()
                            .gap_4()
                            .w(px(STAGE_WIDTH + 34.0))
                            .child(
                                panel_card(&p)
                                    .child(
                                        div()
                                            .h_flex()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_base()
                                                    .font_bold()
                                                    .text_color(p.text)
                                                    .child("Preview Video & Auto-Clip 9:16"),
                                            )
                                            .child(tag_badge(
                                                format!(
                                                    "{} -> {}",
                                                    format_mm_ss(studio.clip_start),
                                                    format_mm_ss(studio.clip_end)
                                                ),
                                                p.bg_inset,
                                                p.text_secondary,
                                                p.border,
                                            )),
                                    )
                                    // 16:9 Video Stage with Live BGRA RenderImage & 9:16 Overlay
                                    .child(
                                        div()
                                            .relative()
                                            .w(px(STAGE_WIDTH))
                                            .h(px(STAGE_HEIGHT))
                                            .rounded(px(8.0))
                                            .overflow_hidden()
                                            .bg(p.bg_inset)
                                            .border_1()
                                            .border_color(p.border)
                                            .child(if let Some(frame) = &self.current_frame {
                                                img(frame.image.clone())
                                                    .size_full()
                                                    .object_fit(ObjectFit::Contain)
                                                    .into_any_element()
                                            } else {
                                                div()
                                                    .size_full()
                                                    .v_flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .gap_1()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_semibold()
                                                            .text_color(p.text_secondary)
                                                            .child(if is_en {
                                                                "Stage Ready (16:9 -> 9:16 Safe Zone)"
                                                            } else {
                                                                "Stage Siap (16:9 -> Zona Aman 9:16)"
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(p.text_muted)
                                                            .child("Klik 'Demo Video 16:9' atau 'Pilih MP4' di atas"),
                                                    )
                                                    .into_any_element()
                                            })
                                            // 9:16 Crop & Safe-Zone Overlay
                                            .when(studio.project.is_some() || self.current_frame.is_some(), |stage| {
                                                let mut scrim = p.bg_canvas;
                                                scrim.a = 0.62;
                                                let mut dead_top = p.accent;
                                                dead_top.a = 0.16;
                                                let mut dead_ui = p.amber;
                                                dead_ui.a = 0.16;
                                                let mut dead_bot = p.danger;
                                                dead_bot.a = 0.22;

                                                stage
                                                    .when(show_side_dimmers && left_scrim_w > 1.0, |s| {
                                                        s.child(
                                                            div()
                                                                .absolute()
                                                                .left(px(0.0))
                                                                .top(px(0.0))
                                                                .w(px(left_scrim_w))
                                                                .h(px(STAGE_HEIGHT))
                                                                .bg(scrim),
                                                        )
                                                    })
                                                    .when(
                                                        show_side_dimmers && right_scrim_left < STAGE_WIDTH - 1.0,
                                                        |s| {
                                                            s.child(
                                                                div()
                                                                    .absolute()
                                                                    .left(px(right_scrim_left))
                                                                    .top(px(0.0))
                                                                    .w(px((STAGE_WIDTH - right_scrim_left).max(0.0)))
                                                                    .h(px(STAGE_HEIGHT))
                                                                    .bg(scrim),
                                                            )
                                                        },
                                                    )
                                                    .child(
                                                        div()
                                                            .absolute()
                                                            .left(px(left_scrim_w))
                                                            .top(px(0.0))
                                                            .w(px(box_w))
                                                            .h(px(STAGE_HEIGHT))
                                                            .border_2()
                                                            .border_color(p.accent)
                                                            // Top Status Dead Zone
                                                            .child(
                                                                div()
                                                                    .absolute()
                                                                    .top(px(0.0))
                                                                    .left(px(0.0))
                                                                    .right(px(0.0))
                                                                    .h(px(top_dead_h))
                                                                    .bg(dead_top)
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .flex()
                                                                    .text_xs()
                                                                    .text_color(p.text)
                                                                    .child("9:16 Safe Header"),
                                                            )
                                                            // Right UI Buttons Dead Zone
                                                            .child(
                                                                div()
                                                                    .absolute()
                                                                    .top(px(top_dead_h))
                                                                    .right(px(0.0))
                                                                    .bottom(px(bottom_dead_h))
                                                                    .w(px(box_w * crop_rect.safe_right_frac))
                                                                    .bg(dead_ui)
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .flex()
                                                                    .text_xs()
                                                                    .text_color(p.amber)
                                                                    .child("UI"),
                                                            )
                                                            // Bottom Caption Dead Zone
                                                            .child(
                                                                div()
                                                                    .absolute()
                                                                    .bottom(px(0.0))
                                                                    .left(px(0.0))
                                                                    .right(px(0.0))
                                                                    .h(px(bottom_dead_h))
                                                                    .bg(dead_bot)
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .flex()
                                                                    .text_xs()
                                                                    .text_color(p.text)
                                                                    .child("Zona Mati Caption & Kontrol"),
                                                            ),
                                                    )
                                            }),
                                    )
                                    // Playback + Timeline Scrubber Row
                                    .child(
                                        div()
                                            .h_flex()
                                            .gap_2()
                                            .child(
                                                Button::new("btn-play-pause")
                                                    .small()
                                                    .primary()
                                                    .label(if studio.is_playing { "Pause" } else { "Play 24fps" })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.toggle_play(cx);
                                                    })),
                                            )
                                            .child(
                                                Button::new("btn-seek-back")
                                                    .small()
                                                    .label("-2s")
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        let target = (this.store.read(cx).studio.playback_sec - 2.0).max(0.0);
                                                        this.seek_to(target, cx);
                                                        let p_val = ((target / duration) * 1000.0) as f32;
                                                        this.timeline_slider.update(cx, |s, cx| {
                                                            s.set_value(SliderValue::Single(p_val), window, cx);
                                                        });
                                                    })),
                                            )
                                            .child(
                                                Button::new("btn-seek-fwd")
                                                    .small()
                                                    .label("+2s")
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        let target = (this.store.read(cx).studio.playback_sec + 2.0).min(duration);
                                                        this.seek_to(target, cx);
                                                        let p_val = ((target / duration) * 1000.0) as f32;
                                                        this.timeline_slider.update(cx, |s, cx| {
                                                            s.set_value(SliderValue::Single(p_val), window, cx);
                                                        });
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .child(Slider::new(&self.timeline_slider).horizontal()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(p.text_secondary)
                                                    .child(format!(
                                                        "{} / {}",
                                                        format_mm_ss(studio.playback_sec),
                                                        format_mm_ss(duration)
                                                    )),
                                            ),
                                    ),
                            )
                            // Tool Tabs Deck Underneath Video
                            .child(self.render_tool_deck(store, &p, is_en, cx)),
                    )
                    // Right Column: 6-Platform SEO Composer
                    .child(self.render_composer_column(store, &p, is_en, cx)),
            )
    }
}

impl StudioView {
    fn render_tool_deck(
        &self,
        store: &AppStore,
        p: &Palette,
        is_en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let studio = &store.studio;
        let tabs = [
            (StudioToolTab::Clips, if is_en { "AI Clips & Render" } else { "Klip AI & Render" }),
            (StudioToolTab::Framing, if is_en { "Framing & Auto-Track" } else { "Framing & Lacak Subjek" }),
            (StudioToolTab::Chapters, if is_en { "Video Chapters" } else { "Bab Video" }),
        ];

        panel_card(p)
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .children(tabs.iter().map(|&(t, label)| {
                        let e = self.store.clone();
                        pill_tab(format!("studio-tool-{label}"), label, studio.tool_tab == t, p)
                            .on_click(move |_, _, cx| {
                                e.update(cx, |s, cx| {
                                    s.studio.tool_tab = t;
                                    cx.notify();
                                });
                            })
                    })),
            )
            .child(match studio.tool_tab {
                StudioToolTab::Clips => self.render_clips_tab(store, p, is_en, cx).into_any_element(),
                StudioToolTab::Framing => self.render_framing_tab(store, p, is_en, cx).into_any_element(),
                StudioToolTab::Chapters => self.render_chapters_tab(store, p, is_en, cx).into_any_element(),
            })
    }

    fn render_clips_tab(
        &self,
        store: &AppStore,
        p: &Palette,
        is_en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let studio = &store.studio;
        let e1 = self.store.clone();
        let e2 = self.store.clone();

        let presets = studio
            .project
            .as_ref()
            .map(|pr| pr.recommended_clips.as_slice())
            .unwrap_or(&[]);

        div()
            .v_flex()
            .gap_3()
            .child(
                div()
                    .h_flex()
                    .gap_2()
                    .child(
                        pill_tab(
                            "clip-mode-standalone",
                            if is_en { "Standalone Clips" } else { "Potongan Utuh" },
                            studio.builder_mode == ClipBuilderMode::Standalone,
                            p,
                        )
                        .on_click(move |_, _, cx| {
                            e1.update(cx, |s, cx| {
                                s.studio.builder_mode = ClipBuilderMode::Standalone;
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        pill_tab(
                            "clip-mode-montage",
                            format!("Highlight Montage ({})", studio.montage_segments.len()),
                            studio.builder_mode == ClipBuilderMode::Montage,
                            p,
                        )
                        .on_click(move |_, _, cx| {
                            e2.update(cx, |s, cx| {
                                s.studio.builder_mode = ClipBuilderMode::Montage;
                                cx.notify();
                            });
                        }),
                    ),
            )
            .child(if studio.builder_mode == ClipBuilderMode::Standalone {
                if presets.is_empty() {
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child("Belum ada preset klip direkomendasikan.")
                        .into_any_element()
                } else {
                    div()
                        .v_flex()
                        .gap_2()
                        .children(presets.iter().take(4).enumerate().map(|(idx, preset)| {
                            let active = studio.selected_preset_id.as_deref() == Some(preset.id.as_str());
                            let preset_clone = preset.clone();
                            inset_card(p)
                                .id(("preset-card", idx))
                                .cursor_pointer()
                                .border_color(if active { p.accent } else { p.border })
                                .bg(if active { p.accent_soft } else { p.bg_inset })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let pan = this.store.update(cx, |s, cx| {
                                        s.studio.select_preset(&preset_clone);
                                        cx.notify();
                                        s.studio.crop_x_offset
                                    });
                                    this.pan_slider.update(cx, |sl, cx| {
                                        sl.set_value(SliderValue::Single(pan), window, cx);
                                    });
                                    let start = this.store.read(cx).studio.clip_start;
                                    this.seek_to(start, cx);
                                }))
                                .child(
                                    div()
                                        .h_flex()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_bold()
                                                .text_color(p.text)
                                                .child(preset.label.clone()),
                                        )
                                        .child(tag_badge(
                                            format!(
                                                "{} - {}",
                                                format_mm_ss(preset.start_sec),
                                                format_mm_ss(preset.end_sec)
                                            ),
                                            p.bg_surface,
                                            p.accent,
                                            p.border,
                                        )),
                                )
                        }))
                        .into_any_element()
                }
            } else {
                let total_sec =
                    compute_montage_total_sec(&studio.montage_segments, studio.montage_crossfade);
                div()
                    .v_flex()
                    .gap_2()
                    .child(
                        div()
                            .h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(p.text_secondary)
                                    .child(format!(
                                        "Montage Scenes: {} | Total {:.1}s",
                                        studio.montage_segments.len(),
                                        total_sec
                                    )),
                            )
                            .child(tag_badge(
                                if studio.montage_crossfade { "Crossfade" } else { "Hard Cut" },
                                p.accent_soft,
                                p.accent,
                                p.accent_border,
                            )),
                    )
                    .children(studio.montage_segments.iter().enumerate().map(|(i, seg)| {
                        inset_card(p)
                            .h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.text)
                                    .child(format!("#{} {} - {}", i + 1, seg.role, seg.note)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.accent)
                                    .child(format!(
                                        "{} - {}",
                                        format_mm_ss(seg.start_sec),
                                        format_mm_ss(seg.end_sec)
                                    )),
                            )
                    }))
                    .into_any_element()
            })
            .when(!studio.rendered_clips.is_empty(), |el| {
                el.child(
                    div()
                        .v_flex()
                        .gap_1()
                        .pt_2()
                        .border_t_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .text_xs()
                                .font_bold()
                                .text_color(p.text_secondary)
                                .child(format!("Hasil Render 9:16 ({})", studio.rendered_clips.len())),
                        )
                        .children(studio.rendered_clips.iter().take(3).map(|clip| {
                            div()
                                .text_xs()
                                .text_color(p.accent)
                                .child(format!(
                                    "{}x{} ({:.1}s) -> {}",
                                    clip.width, clip.height, clip.duration_sec, clip.output_path
                                ))
                        })),
                )
            })
    }

    fn render_framing_tab(
        &self,
        store: &AppStore,
        p: &Palette,
        is_en: bool,
        _cx: &Context<Self>,
    ) -> Div {
        let studio = &store.studio;
        let modes = [
            (VerticalCropMode::Crop, "Crop 9:16"),
            (VerticalCropMode::PadBlur, "Pad Blur"),
            (VerticalCropMode::PadSolid, "Pad Solid"),
            (VerticalCropMode::SplitTopFace, "Split Face"),
            (VerticalCropMode::SplitTopScreen, "Split Screen"),
        ];
        let e_track = self.store.clone();
        let e_start = self.store.clone();
        let e_end = self.store.clone();

        div()
            .v_flex()
            .gap_3()
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap_2()
                    .children(modes.iter().map(|&(mode, label)| {
                        let e = self.store.clone();
                        pill_tab(
                            format!("crop-mode-{label}"),
                            label,
                            studio.crop_mode == mode,
                            p,
                        )
                        .on_click(move |_, _, cx| {
                            e.update(cx, |s, cx| {
                                s.studio.crop_mode = mode;
                                cx.notify();
                            });
                        })
                    })),
            )
            .child(
                div()
                    .h_flex()
                    .gap_3()
                    .child(
                        div()
                            .w(px(120.0))
                            .text_xs()
                            .text_color(p.text_secondary)
                            .child(format!("Pan X: {:.0}%", studio.crop_x_offset * 100.0)),
                    )
                    .child(div().flex_1().child(Slider::new(&self.pan_slider).horizontal())),
            )
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .child(
                        pill_tab(
                            "toggle-autotrack",
                            if studio.auto_track_face {
                                "Auto-Track ON (ONNX Vision)"
                            } else {
                                "Auto-Track OFF"
                            },
                            studio.auto_track_face,
                            p,
                        )
                        .on_click(move |_, _, cx| {
                            e_track.update(cx, |s, cx| {
                                s.studio.auto_track_face = !s.studio.auto_track_face;
                                if s.studio.auto_track_face {
                                    s.studio.crop_mode = VerticalCropMode::Crop;
                                }
                                cx.notify();
                            });
                        }),
                    )
                    .child(
                        div()
                            .h_flex()
                            .gap_2()
                            .child(
                                Button::new("btn-set-in")
                                    .small()
                                    .label(if is_en { "Set In = Now" } else { "In = Posisi" })
                                    .on_click(move |_, _, cx| {
                                        e_start.update(cx, |s, cx| {
                                            let (cs, ce) = clamp_clip_range(
                                                s.studio.playback_sec,
                                                s.studio.clip_end,
                                                600.0,
                                            );
                                            s.studio.clip_start = cs;
                                            s.studio.clip_end = ce;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Button::new("btn-set-out")
                                    .small()
                                    .label(if is_en { "Set Out = Now" } else { "Out = Posisi" })
                                    .on_click(move |_, _, cx| {
                                        e_end.update(cx, |s, cx| {
                                            let (cs, ce) = clamp_clip_range(
                                                s.studio.clip_start,
                                                s.studio.playback_sec.max(s.studio.clip_start + 1.0),
                                                600.0,
                                            );
                                            s.studio.clip_start = cs;
                                            s.studio.clip_end = ce;
                                            cx.notify();
                                        });
                                    }),
                            ),
                    ),
            )
    }

    fn render_chapters_tab(
        &self,
        store: &AppStore,
        p: &Palette,
        _is_en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let chapters = store
            .studio
            .project
            .as_ref()
            .map(|pr| pr.chapters.as_slice())
            .unwrap_or(&[]);

        if chapters.is_empty() {
            return div()
                .text_xs()
                .text_color(p.text_muted)
                .child("Belum ada bab terdeteksi untuk proyek ini.");
        }

        div()
            .v_flex()
            .gap_1()
            .children(chapters.iter().enumerate().take(8).map(|(idx, ch)| {
                let start = ch.start_sec;
                inset_card(p)
                    .id(("gpui-chap", idx))
                    .cursor_pointer()
                    .h_flex()
                    .gap_3()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.seek_to(start, cx);
                        let dur = this
                            .store
                            .read(cx)
                            .studio
                            .project
                            .as_ref()
                            .and_then(|pr| pr.probe.as_ref())
                            .map(|pb| pb.duration_sec)
                            .unwrap_or(10.0)
                            .max(1.0);
                        this.timeline_slider.update(cx, |sl, cx| {
                            sl.set_value(
                                SliderValue::Single(((start / dur) * 1000.0) as f32),
                                window,
                                cx,
                            );
                        });
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_bold()
                            .text_color(p.accent)
                            .child(format_mm_ss(ch.start_sec)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text)
                            .child(ch.title.clone()),
                    )
            }))
    }

    fn render_composer_column(
        &self,
        store: &AppStore,
        p: &Palette,
        is_en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let studio = &store.studio;
        let ctr_score = studio.title_score.as_ref();
        let title_len = studio.yt_title.chars().count();
        let tags_len = studio.yt_tags.chars().count();
        let targets = [
            (StudioPlatformTarget::YouTube, "YouTube"),
            (StudioPlatformTarget::YouTubeShorts, "YT Shorts"),
            (StudioPlatformTarget::Instagram, "Instagram"),
            (StudioPlatformTarget::TikTok, "TikTok"),
            (StudioPlatformTarget::Facebook, "Facebook"),
            (StudioPlatformTarget::Threads, "Threads"),
        ];

        panel_card(p)
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .text_base()
                    .font_bold()
                    .text_color(p.text)
                    .child(if is_en {
                        "Multi-Platform SEO Composer"
                    } else {
                        "Composer & Optimasi SEO"
                    }),
            )
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap_1()
                    .p(px(4.0))
                    .rounded(px(8.0))
                    .bg(p.bg_inset)
                    .border_1()
                    .border_color(p.border)
                    .children(targets.iter().map(|&(t, label)| {
                        let e = self.store.clone();
                        pill_tab(
                            format!("seo-target-{label}"),
                            label,
                            studio.platform_target == t,
                            p,
                        )
                        .on_click(move |_, _, cx| {
                            e.update(cx, |s, cx| {
                                s.studio.platform_target = t;
                                cx.notify();
                            });
                        })
                    })),
            )
            .child(match studio.platform_target {
                StudioPlatformTarget::YouTube => {
                    let score_val = ctr_score.map(|s| s.score).unwrap_or(0);
                    let (s_bg, s_fg, s_br) = if score_val >= 80 {
                        (p.accent_soft, p.accent, p.accent_border)
                    } else {
                        (p.amber_soft, p.amber, p.amber_border)
                    };
                    let variants = studio
                        .seo
                        .as_ref()
                        .map(|pkg| pkg.title_variants.as_slice())
                        .unwrap_or(&[]);
                    let tags_pct = ((tags_len as f32 / 500.0) * 100.0).clamp(0.0, 100.0);

                    div()
                        .v_flex()
                        .min_w_0()
                        .gap_3()
                        .child(
                            div()
                                .v_flex()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .h_flex()
                                        .flex_wrap()
                                        .justify_between()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(p.text_secondary)
                                                .child("Judul YouTube (live score_title)"),
                                        )
                                        .child(
                                            div()
                                                .h_flex()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(if title_len > 100 { p.danger } else { p.text_muted })
                                                        .child(format!("{title_len}/100")),
                                                )
                                                .when_some(ctr_score, |el, sc| {
                                                    el.child(tag_badge(
                                                        format!("CTR: {}/100", sc.score),
                                                        s_bg,
                                                        s_fg,
                                                        s_br,
                                                    ))
                                                }),
                                        ),
                                )
                                .child(Input::new(&self.title_input).cleanable(false)),
                        )
                        .when(!variants.is_empty(), |el| {
                            el.child(
                                div()
                                    .v_flex()
                                    .gap_1()
                                    .children(variants.iter().enumerate().take(3).map(|(idx, v)| {
                                        let v_title = v.title.clone();
                                        inset_card(p)
                                            .id(("title-variant", idx))
                                            .cursor_pointer()
                                            .h_flex()
                                            .gap_2()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                let next = v_title.clone();
                                                this.title_input.update(cx, |inp, cx| {
                                                    inp.set_value(next.clone(), window, cx);
                                                });
                                                this.store.update(cx, |s, cx| {
                                                    update_yt_title_and_score(&mut s.studio, next);
                                                    cx.notify();
                                                });
                                            }))
                                            .child(tag_badge(
                                                format!("{}", v.score),
                                                p.accent_soft,
                                                p.accent,
                                                p.accent_border,
                                            ))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .text_xs()
                                                    .text_color(p.text_secondary)
                                                    .child(v.title.clone()),
                                            )
                                    })),
                            )
                        })
                        .child(
                            inset_card(p)
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(p.text_muted)
                                        .child("Deskripsi YouTube (Generated by kanalcast-core)"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.text)
                                        .child(if studio.yt_description.trim().is_empty() {
                                            "Impor video atau Demo Video untuk menghasilkan deskripsi SEO otomatis.".to_string()
                                        } else {
                                            studio.yt_description.clone()
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .h_flex()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.text_secondary)
                                                .child("Budget Tag YouTube"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if tags_len > 500 { p.danger } else { p.text_muted })
                                                .child(format!("{tags_len}/500")),
                                        ),
                                )
                                .child(
                                    div()
                                        .h(px(6.0))
                                        .w_full()
                                        .rounded(px(999.0))
                                        .bg(p.bg_inset)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative(tags_pct / 100.0))
                                                .bg(if tags_len > 500 { p.danger } else { p.accent }),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .child(studio.yt_tags.clone()),
                                ),
                        )
                        .into_any_element()
                }
                StudioPlatformTarget::YouTubeShorts => inset_card(p)
                    .child(kv_row("Shorts Title", studio.shorts_title.clone(), p))
                    .into_any_element(),
                StudioPlatformTarget::Instagram => inset_card(p)
                    .child(kv_row("Instagram Reels Caption", studio.ig_caption.clone(), p))
                    .into_any_element(),
                StudioPlatformTarget::TikTok => inset_card(p)
                    .child(kv_row("TikTok Caption", studio.tt_caption.clone(), p))
                    .into_any_element(),
                StudioPlatformTarget::Facebook => inset_card(p)
                    .child(kv_row("Facebook Title", studio.fb_title.clone(), p))
                    .into_any_element(),
                StudioPlatformTarget::Threads => inset_card(p)
                    .child(kv_row("Threads Post", studio.th_text.clone(), p))
                    .into_any_element(),
            })
    }
}
