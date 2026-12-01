use crate::application::AppModel;
use crate::domain::{
    ClipBuilderMode, Locale, OperationFeedback, PlatformTarget, PlaybackPosition, StageViewMode,
    StudioToolTab, SubtitlePreset, YouTubeTitle, compute_montage_duration_sec, compute_safe_zone,
};
use crate::ui::app::Message;
use crate::ui::overlay::SafeZoneCanvas;
use crate::ui::theme::{
    BadgeTone, CalmPalette, badge, input_style, inset_card, kv_row, panel_card, pill_button,
    preset_card_button, primary_button, progress_bar_style, slider_style, warning_button,
};
use crate::ui::timeline::TimelineCanvas;
use crate::ui::views::vertical_preview;
use iced::border::Radius;
use iced::widget::{
    button, canvas, column, container, image, progress_bar, row, slider, space, stack, text,
    text_input,
};
use iced::{Alignment, Background, Border, ContentFit, Element, Fill, Length};
use kanalcast_core::models::VerticalCropMode;

pub const STAGE_WIDTH: f32 = 544.0;
pub const STAGE_HEIGHT: f32 = 306.0;

pub fn view<'a>(
    model: &'a AppModel,
    cached_handle: Option<&'a image::Handle>,
) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;
    let studio = &model.studio;

    let header = row![
        column![
            text("Studio & Auto-Clip 9:16").size(22).color(p.text),
            text(if is_en {
                "16:9 Stage + 9:16 Safe Zone + Mobile Feed Preview + 6-Platform SEO Composer."
            } else {
                "Stage 16:9 + Zona Aman 9:16 + Pratinjau Feed HP + Composer SEO 6 Platform."
            })
            .size(13)
            .color(p.text_muted),
        ]
        .spacing(4),
        space().width(Fill),
        badge("Calm Cobalt Native", BadgeTone::Accent, mode),
    ]
    .align_y(Alignment::Center);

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
            "No video loaded yet (click Pick MP4 or Demo Video 16:9)"
        } else {
            "Belum ada video dimuat (klik Pilih MP4 atau Demo Video 16:9)"
        });

    let path_pill = container(
        text(loaded_path)
            .size(12)
            .color(p.text_secondary)
            .wrapping(text::Wrapping::WordOrGlyph),
    )
    .width(Fill)
    .padding([8, 12])
    .style(move |_| container::Style {
        background: Some(Background::Color(p.bg_inset)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: Radius::from(6.0),
        },
        ..Default::default()
    });

    let import_buttons = row![
        primary_button(
            if is_en { "Pick MP4" } else { "Pilih MP4" },
            mode,
            Message::PickVideo,
        ),
        pill_button(
            if is_en { "Pick Folder" } else { "Pilih Folder" },
            false,
            mode,
            Message::PickFolder,
        ),
        pill_button("Demo Video 16:9", false, mode, Message::LoadDemo),
        warning_button(
            if is_en { "Render 9:16" } else { "Render Klip 9:16" },
            mode,
            Message::RenderVerticalClip,
        ),
    ]
    .spacing(8)
    .wrap();

    let mut import_col = column![
        row![path_pill, import_buttons]
            .spacing(12)
            .align_y(Alignment::Center)
            .width(Fill)
    ]
    .spacing(8);

    // Metadata chips when project has video probe (matches Tauri StudioImportBar)
    if let Some(proj) = &studio.project {
        if let Some(probe) = &proj.probe {
            let orient = if probe.is_vertical() { "9:16" } else { "16:9" };
            let meta_row = row![
                badge(format!("{}x{} ({orient})", probe.width, probe.height), BadgeTone::Accent, mode),
                badge(format!("{:.0} fps", probe.fps), BadgeTone::Neutral, mode),
                badge(probe.video_codec.clone(), BadgeTone::Neutral, mode),
                badge(
                    PlaybackPosition::clamped(probe.duration_sec, probe.duration_sec).format_mm_ss(),
                    BadgeTone::Amber,
                    mode,
                ),
            ]
            .spacing(6)
            .wrap();
            import_col = import_col.push(meta_row);
        }
    }

    // Quick-switcher chips for saved SQLite projects
    if !model.telemetry.projects.is_empty() {
        let active_id = studio.project.as_ref().map(|pr| pr.id.as_str());
        let mut saved_row = row![
            text(if is_en { "Saved:" } else { "Proyek:" })
                .size(11)
                .color(p.text_muted),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        for saved in model.telemetry.projects.iter().take(4) {
            let is_cur = active_id == Some(saved.id.as_str());
            saved_row = saved_row.push(pill_button(
                saved.name.clone(),
                is_cur,
                mode,
                Message::SwitchSavedProject(Box::new(saved.clone())),
            ));
        }
        import_col = import_col.push(saved_row.wrap());
    }

    match &studio.feedback {
        OperationFeedback::Idle => {}
        OperationFeedback::Busy(msg) => {
            import_col = import_col.push(badge(msg.clone(), BadgeTone::Amber, mode));
        }
        OperationFeedback::Success(msg) => {
            import_col = import_col.push(badge(msg.clone(), BadgeTone::Accent, mode));
        }
        OperationFeedback::Error(msg) => {
            import_col = import_col.push(badge(msg.clone(), BadgeTone::Danger, mode));
        }
    }

    let import_bar = panel_card(import_col, mode);

    // Stage Card: 16:9 Safe Zone vs 9:16 Phone Preview
    let (src_w, src_h) = studio.source_dimensions();
    let safe_zone = compute_safe_zone(studio.crop_mode, studio.pan_offset, src_w, src_h);
    let duration = studio.duration_sec();

    let stage_content: Element<'a, Message> = match studio.stage_view_mode {
        StageViewMode::VerticalFeed9x16 => {
            vertical_preview::view(model, cached_handle, STAGE_WIDTH, STAGE_HEIGHT)
        }
        StageViewMode::Source16x9 => {
            let base_stage: Element<'a, Message> = if let Some(handle) = cached_handle {
                image(handle.clone())
                    .width(Length::Fixed(STAGE_WIDTH))
                    .height(Length::Fixed(STAGE_HEIGHT))
                    .content_fit(ContentFit::Contain)
                    .into()
            } else {
                container(
                    column![
                        text(if is_en {
                            "Stage Ready (16:9 -> 9:16 Safe Zone)"
                        } else {
                            "Stage Siap (16:9 -> Zona Aman 9:16)"
                        })
                        .size(14)
                        .color(p.text_secondary),
                        text(if is_en {
                            "Click 'Demo Video 16:9' or 'Pick MP4' above"
                        } else {
                            "Klik 'Demo Video 16:9' atau 'Pilih MP4' di atas"
                        })
                        .size(12)
                        .color(p.text_muted),
                    ]
                    .spacing(4)
                    .align_x(Alignment::Center),
                )
                .width(Length::Fixed(STAGE_WIDTH))
                .height(Length::Fixed(STAGE_HEIGHT))
                .center_x(Length::Fixed(STAGE_WIDTH))
                .center_y(Length::Fixed(STAGE_HEIGHT))
                .into()
            };

            if studio.project.is_some() || cached_handle.is_some() {
                let overlay = canvas(SafeZoneCanvas {
                    geometry: safe_zone,
                    mode,
                    is_en,
                })
                .width(Length::Fixed(STAGE_WIDTH))
                .height(Length::Fixed(STAGE_HEIGHT));

                stack![base_stage, overlay]
                    .width(Length::Fixed(STAGE_WIDTH))
                    .height(Length::Fixed(STAGE_HEIGHT))
                    .into()
            } else {
                base_stage
            }
        }
    };

    let stage_box = container(stage_content)
        .width(Length::Fixed(STAGE_WIDTH))
        .height(Length::Fixed(STAGE_HEIGHT))
        .clip(true)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.bg_inset)),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: Radius::from(8.0),
            },
            ..Default::default()
        });

    let stage_mode_bar = row![
        pill_button(
            if is_en { "Stage 16:9 + Safe Zone" } else { "Stage 16:9 + Zona Aman" },
            studio.stage_view_mode == StageViewMode::Source16x9,
            mode,
            Message::SelectStageViewMode(StageViewMode::Source16x9),
        ),
        pill_button(
            if is_en { "Preview 9:16 Feed" } else { "Pratinjau 9:16 HP" },
            studio.stage_view_mode == StageViewMode::VerticalFeed9x16,
            mode,
            Message::SelectStageViewMode(StageViewMode::VerticalFeed9x16),
        ),
        space().width(Fill),
        badge(
            format!(
                "{} -> {} ({:.0}s)",
                PlaybackPosition::clamped(studio.clip_range.start_sec(), duration).format_mm_ss(),
                PlaybackPosition::clamped(studio.clip_range.end_sec(), duration).format_mm_ss(),
                studio.clip_range.duration_sec()
            ),
            BadgeTone::Neutral,
            mode,
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fixed(STAGE_WIDTH));

    let chapter_starts: Vec<f64> = studio
        .project
        .as_ref()
        .map(|pr| pr.chapters.iter().map(|c| c.start_sec).collect())
        .unwrap_or_default();

    let visual_timeline = canvas(TimelineCanvas {
        duration_sec: duration,
        playhead_sec: studio.playback_pos.seconds(),
        clip_start_sec: studio.clip_range.start_sec(),
        clip_end_sec: studio.clip_range.end_sec(),
        is_montage: studio.builder_mode == ClipBuilderMode::Montage,
        montage_segments: studio.montage_segments.clone(),
        chapter_starts,
        mode,
    })
    .width(Length::Fixed(STAGE_WIDTH))
    .height(Length::Fixed(24.0));

    let permille = studio.playback_pos.to_permille(duration);
    let playback_controls = row![
        primary_button(
            if studio.playback_status.is_playing() {
                "Pause"
            } else {
                "Play 24fps"
            },
            mode,
            Message::TogglePlayback,
        ),
        pill_button("-5s", false, mode, Message::SeekBy(-5.0)),
        pill_button("+5s", false, mode, Message::SeekBy(5.0)),
        pill_button("Set In", false, mode, Message::SetInCurrent),
        pill_button("Set Out", false, mode, Message::SetOutCurrent),
        container(
            slider(0.0..=1000.0, permille, Message::ScrubPermille)
                .step(1.0_f32)
                .style(slider_style(mode)),
        )
        .width(Fill),
        text(format!(
            "{} / {}",
            studio.playback_pos.format_mm_ss(),
            PlaybackPosition::clamped(duration, duration).format_mm_ss()
        ))
        .size(12)
        .color(p.text_secondary),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fixed(STAGE_WIDTH));

    let preview_card = panel_card(
        column![
            stage_mode_bar,
            stage_box,
            visual_timeline,
            playback_controls,
        ]
        .spacing(8),
        mode,
    )
    .width(Length::Fixed(STAGE_WIDTH + 32.0));

    let tool_deck = render_tool_deck(model, is_en).width(Length::Fixed(STAGE_WIDTH + 32.0));

    let left_col = column![preview_card, tool_deck].spacing(14);
    let right_col = render_composer_column(model, is_en);

    let main_grid = row![left_col, right_col]
        .spacing(14)
        .align_y(Alignment::Start)
        .width(Fill);

    column![header, import_bar, main_grid]
        .spacing(14)
        .width(Fill)
        .into()
}

fn render_tool_deck<'a>(model: &'a AppModel, is_en: bool) -> iced::widget::Container<'a, Message> {
    let mode = model.theme_mode;
    let studio = &model.studio;

    let tabs = row![
        pill_button(
            if is_en { "AI Clips & Render" } else { "Klip AI & Render" },
            studio.tool_tab == StudioToolTab::Clips,
            mode,
            Message::SelectToolTab(StudioToolTab::Clips),
        ),
        pill_button(
            if is_en { "Framing & Auto-Track" } else { "Framing & Lacak Subjek" },
            studio.tool_tab == StudioToolTab::Framing,
            mode,
            Message::SelectToolTab(StudioToolTab::Framing),
        ),
        pill_button(
            if is_en { "Video Chapters" } else { "Bab Video" },
            studio.tool_tab == StudioToolTab::Chapters,
            mode,
            Message::SelectToolTab(StudioToolTab::Chapters),
        ),
    ]
    .spacing(8)
    .wrap();

    let body = match studio.tool_tab {
        StudioToolTab::Clips => render_clips_tab(model, is_en),
        StudioToolTab::Framing => render_framing_tab(model, is_en),
        StudioToolTab::Chapters => render_chapters_tab(model, is_en),
    };

    panel_card(column![tabs, body].spacing(12), mode)
}

fn render_clips_tab<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let studio = &model.studio;
    let dur = studio.duration_sec();

    let builder_toggle = row![
        pill_button(
            if is_en { "Standalone Clips" } else { "Potongan Utuh" },
            studio.builder_mode == ClipBuilderMode::Standalone,
            mode,
            Message::SelectBuilderMode(ClipBuilderMode::Standalone),
        ),
        pill_button(
            format!("Highlight Montage ({})", studio.montage_segments.len()),
            studio.builder_mode == ClipBuilderMode::Montage,
            mode,
            Message::SelectBuilderMode(ClipBuilderMode::Montage),
        ),
    ]
    .spacing(8)
    .wrap();

    let body: Element<'a, Message> = if studio.builder_mode == ClipBuilderMode::Standalone {
        let presets = studio
            .project
            .as_ref()
            .map(|pr| pr.recommended_clips.as_slice())
            .unwrap_or(&[]);

        if presets.is_empty() {
            text(if is_en {
                "No recommended clip presets yet."
            } else {
                "Belum ada preset klip direkomendasikan."
            })
            .size(12)
            .color(p.text_muted)
            .into()
        } else {
            let mut col = column![].spacing(8);
            for preset in presets.iter().take(4) {
                let active = studio.selected_preset_id.as_deref() == Some(preset.id.as_str());
                let s_lbl = PlaybackPosition::clamped(preset.start_sec, dur).format_mm_ss();
                let e_lbl = PlaybackPosition::clamped(preset.end_sec, dur).format_mm_ss();
                let score_lbl = preset
                    .score
                    .map(|sc| format!("{sc}/100"))
                    .unwrap_or_else(|| "AI".to_string());
                col = col.push(preset_card_button(
                    column![
                        row![
                            text(preset.label.clone()).size(12).color(p.text),
                            space().width(Fill),
                            badge(score_lbl, BadgeTone::Amber, mode),
                            badge(format!("{s_lbl} - {e_lbl}"), BadgeTone::Accent, mode),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                        if preset.reason.is_empty() {
                            text("").size(10)
                        } else {
                            text(preset.reason.clone())
                                .size(11)
                                .color(p.text_muted)
                                .wrapping(text::Wrapping::WordOrGlyph)
                        },
                    ]
                    .spacing(3),
                    active,
                    mode,
                    Message::SelectPreset(Box::new(preset.clone())),
                ));
            }
            col.into()
        }
    } else {
        let total_sec =
            compute_montage_duration_sec(&studio.montage_segments, studio.montage_crossfade);
        let mut col = column![
            row![
                text(format!(
                    "Montage: {} scene | {:.1}s",
                    studio.montage_segments.len(),
                    total_sec
                ))
                .size(12)
                .color(p.text_secondary),
                space().width(Fill),
                pill_button(
                    if is_en { "+ Add In..Out" } else { "+ Tambah In..Out" },
                    false,
                    mode,
                    Message::AddCurrentRangeToMontage,
                ),
                pill_button(
                    if studio.montage_crossfade { "Crossfade" } else { "Hard Cut" },
                    studio.montage_crossfade,
                    mode,
                    Message::ToggleMontageCrossfade,
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .wrap(),
        ]
        .spacing(8);

        for (idx, seg) in studio.montage_segments.iter().enumerate() {
            let s_lbl = PlaybackPosition::clamped(seg.start_sec, dur).format_mm_ss();
            let e_lbl = PlaybackPosition::clamped(seg.end_sec, dur).format_mm_ss();
            col = col.push(inset_card(
                row![
                    text(format!("#{} {} ({s_lbl}-{e_lbl})", idx + 1, seg.role))
                        .size(12)
                        .color(p.text),
                    space().width(Fill),
                    pill_button("^", false, mode, Message::MoveMontageSegment { index: idx, up: true }),
                    pill_button("v", false, mode, Message::MoveMontageSegment { index: idx, up: false }),
                    pill_button("X", false, mode, Message::RemoveMontageSegment(idx)),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
                mode,
                false,
            ));
        }
        col.into()
    };

    // Subtitle preset + Audio DSP controls (matches Tauri StudioClipsTab)
    let mut sub_row = row![
        pill_button(
            if studio.burn_subtitles {
                if is_en { "Subtitle: ON" } else { "Subtitle: AKTIF" }
            } else if is_en {
                "Subtitle: OFF"
            } else {
                "Subtitle: MATI"
            },
            studio.burn_subtitles,
            mode,
            Message::ToggleBurnSubtitles,
        ),
    ]
    .spacing(6);
    for preset in SubtitlePreset::ALL {
        sub_row = sub_row.push(pill_button(
            preset.label(),
            studio.subtitle_preset == preset,
            mode,
            Message::SelectSubtitlePreset(preset),
        ));
    }

    let dsp_row = row![
        pill_button(
            if studio.remove_silence {
                if is_en { "Jump-Cut Silence: ON" } else { "Hapus Hening: AKTIF" }
            } else if is_en {
                "Jump-Cut Silence: OFF"
            } else {
                "Hapus Hening: MATI"
            },
            studio.remove_silence,
            mode,
            Message::ToggleRemoveSilence,
        ),
        pill_button(
            if studio.voice_enhance {
                if is_en { "Voice Enhance DSP: ON" } else { "Jernihkan Suara: AKTIF" }
            } else if is_en {
                "Voice Enhance DSP: OFF"
            } else {
                "Jernihkan Suara: MATI"
            },
            studio.voice_enhance,
            mode,
            Message::ToggleVoiceEnhance,
        ),
    ]
    .spacing(8)
    .wrap();

    let style_deck = inset_card(
        column![sub_row.wrap(), dsp_row].spacing(8),
        mode,
        false,
    );

    let mut out = column![builder_toggle, body, style_deck].spacing(10);
    if !studio.rendered_clips.is_empty() {
        let mut renders = column![
            text(format!("Rendered 9:16 Bin ({})", studio.rendered_clips.len()))
                .size(12)
                .color(p.text_secondary),
        ]
        .spacing(4);
        for clip in studio.rendered_clips.iter().take(3) {
            renders = renders.push(inset_card(
                column![
                    row![
                        badge(format!("{}x{}", clip.width, clip.height), BadgeTone::Accent, mode),
                        badge(format!("{:.1}s", clip.duration_sec), BadgeTone::Neutral, mode),
                        badge(clip.encoder_used.clone(), BadgeTone::Neutral, mode),
                    ]
                    .spacing(6),
                    text(clip.output_path.clone())
                        .size(11)
                        .color(p.text_secondary)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(4),
                mode,
                false,
            ));
        }
        out = out.push(renders);
    }

    out.into()
}

fn render_framing_tab<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let studio = &model.studio;

    let crop_modes = [
        (VerticalCropMode::Crop, "Crop 9:16"),
        (VerticalCropMode::PadBlur, "Pad Blur"),
        (VerticalCropMode::PadSolid, "Pad Solid"),
        (VerticalCropMode::SplitTopFace, "Split Face"),
        (VerticalCropMode::SplitTopScreen, "Split Screen"),
    ];

    let mut mode_row = row![].spacing(8);
    for (crop_mode, label) in crop_modes {
        mode_row = mode_row.push(pill_button(
            label,
            studio.crop_mode == crop_mode,
            mode,
            Message::SelectCropMode(crop_mode),
        ));
    }

    let pan_row = row![
        container(
            text(format!("Pan X: {:.0}%", studio.pan_offset.value() * 100.0))
                .size(12)
                .color(p.text_secondary)
        )
        .width(96),
        container(
            slider(-1.0..=1.0, studio.pan_offset.value(), Message::PanChanged)
                .step(0.05_f32)
                .style(slider_style(mode)),
        )
        .width(Fill),
        pill_button("Kiri", false, mode, Message::PanChanged(-0.7)),
        pill_button("Tengah", false, mode, Message::PanChanged(0.0)),
        pill_button("Kanan", false, mode, Message::PanChanged(0.7)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let vision_mode_row = row![
        text("ONNX Subject:").size(11).color(p.text_muted),
        pill_button(
            "Auto",
            studio.vision_subject_mode == "auto",
            mode,
            Message::SelectVisionSubjectMode("auto".to_string()),
        ),
        pill_button(
            if is_en { "Human & Animal" } else { "Manusia & Hewan" },
            studio.vision_subject_mode == "human_animal",
            mode,
            Message::SelectVisionSubjectMode("human_animal".to_string()),
        ),
        pill_button(
            "Anime / 2D / 3D",
            studio.vision_subject_mode == "anime_character",
            mode,
            Message::SelectVisionSubjectMode("anime_character".to_string()),
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .wrap();

    let vision_tier_row = row![
        text(if is_en { "Model Tier:" } else { "Akurasi:" }).size(11).color(p.text_muted),
        pill_button(
            if is_en { "Light" } else { "Ringan" },
            studio.vision_model_tier == "light",
            mode,
            Message::SelectVisionModelTier("light".to_string()),
        ),
        pill_button(
            if is_en { "Medium" } else { "Sedang" },
            studio.vision_model_tier == "medium",
            mode,
            Message::SelectVisionModelTier("medium".to_string()),
        ),
        pill_button(
            if is_en { "Heavy" } else { "Berat" },
            studio.vision_model_tier == "heavy",
            mode,
            Message::SelectVisionModelTier("heavy".to_string()),
        ),
        space().width(Fill),
        pill_button(
            if studio.auto_track_face {
                "Auto-Track: ON"
            } else {
                "Auto-Track: OFF"
            },
            studio.auto_track_face,
            mode,
            Message::ToggleAutoTrack,
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .wrap();

    column![mode_row.wrap(), pan_row, vision_mode_row, vision_tier_row]
        .spacing(10)
        .into()
}

fn render_chapters_tab<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let dur = model.studio.duration_sec();
    let chapters = model
        .studio
        .project
        .as_ref()
        .map(|pr| pr.chapters.as_slice())
        .unwrap_or(&[]);

    if chapters.is_empty() {
        return text(if is_en {
            "No chapters detected for this project yet."
        } else {
            "Belum ada bab terdeteksi untuk proyek ini."
        })
        .size(12)
        .color(p.text_muted)
        .into();
    }

    let mut col = column![].spacing(6);
    for ch in chapters.iter().take(8) {
        let start = ch.start_sec;
        let ts = PlaybackPosition::clamped(start, dur).format_mm_ss();
        col = col.push(
            button(
                row![
                    badge(ts, BadgeTone::Accent, mode),
                    text(ch.title.clone()).size(12).color(p.text),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .padding([8, 10])
            .on_press(Message::JumpChapter(start))
            .style(move |_, status| {
                let bg = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    p.bg_hover
                } else {
                    p.bg_inset
                };
                button::Style {
                    background: Some(Background::Color(bg)),
                    text_color: p.text,
                    border: Border {
                        color: p.border,
                        width: 1.0,
                        radius: Radius::from(8.0),
                    },
                    ..Default::default()
                }
            }),
        );
    }
    col.into()
}

fn render_composer_column<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let studio = &model.studio;

    let targets = [
        (PlatformTarget::YouTube, "YouTube"),
        (PlatformTarget::YouTubeShorts, "YT Shorts"),
        (PlatformTarget::Instagram, "Instagram"),
        (PlatformTarget::TikTok, "TikTok"),
        (PlatformTarget::Facebook, "Facebook"),
        (PlatformTarget::Threads, "Threads"),
    ];

    let mut target_row = row![].spacing(6);
    for (t, label) in targets {
        target_row = target_row.push(pill_button(
            label,
            studio.platform_target == t,
            mode,
            Message::SelectPlatformTarget(t),
        ));
    }
    let target_bar = container(target_row.wrap())
        .width(Fill)
        .padding(6)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.bg_inset)),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: Radius::from(8.0),
            },
            ..Default::default()
        });

    let body: Element<'a, Message> = match studio.platform_target {
        PlatformTarget::YouTube => {
            let title_len = studio.yt_title.chars().count();
            let tags_len = studio.yt_tags.chars().count();

            let mut header_row = row![
                text(if is_en { "YouTube Title (live CTR)" } else { "Judul YouTube (Audit CTR)" })
                    .size(12)
                    .color(p.text_secondary),
                space().width(Fill),
                text(format!("{title_len}/{}", YouTubeTitle::MAX_CHARS))
                    .size(12)
                    .color(if title_len > YouTubeTitle::MAX_CHARS {
                        p.danger
                    } else {
                        p.text_muted
                    }),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            if let Some(sc) = &studio.title_score {
                header_row = header_row.push(badge(
                    format!("CTR: {}/100", sc.score),
                    if sc.score >= 80 {
                        BadgeTone::Accent
                    } else {
                        BadgeTone::Amber
                    },
                    mode,
                ));
            }

            let title_input = text_input(
                "Tulis judul YouTube untuk analisa CTR real-time...",
                &studio.yt_title,
            )
            .on_input(Message::YoutubeTitleChanged)
            .padding(9)
            .size(13)
            .style(input_style(mode));

            let mut col = column![column![header_row, title_input].spacing(6)].spacing(10);

            if let Some(sc) = &studio.title_score {
                let mut audit_col = column![].spacing(4);
                for st in sc.strengths.iter().take(2) {
                    audit_col = audit_col.push(text(format!("+ {st}")).size(11).color(p.accent));
                }
                for wn in sc.warnings.iter().take(2) {
                    audit_col = audit_col.push(text(format!("! {wn}")).size(11).color(p.amber));
                }
                if !sc.strengths.is_empty() || !sc.warnings.is_empty() {
                    col = col.push(inset_card(audit_col, mode, false));
                }
            }

            let variants = studio
                .seo
                .as_ref()
                .map(|pkg| pkg.title_variants.as_slice())
                .unwrap_or(&[]);
            if !variants.is_empty() {
                let mut var_col = column![].spacing(6);
                for v in variants.iter().take(3) {
                    var_col = var_col.push(preset_card_button(
                        row![
                            badge(format!("{}", v.score), BadgeTone::Accent, mode),
                            text(v.title.clone())
                                .size(12)
                                .color(p.text_secondary)
                                .wrapping(text::Wrapping::WordOrGlyph),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        false,
                        mode,
                        Message::SelectTitleVariant(v.title.clone()),
                    ));
                }
                col = col.push(var_col);
            }

            let desc_text = if studio.yt_description.trim().is_empty() {
                if is_en {
                    "Import a video or click Demo Video to auto-generate SEO description."
                } else {
                    "Impor video atau Demo Video untuk menghasilkan deskripsi SEO otomatis."
                }
            } else {
                studio.yt_description.as_str()
            };
            col = col.push(inset_card(
                column![
                    text(if is_en {
                        "YouTube Description (kanalcast-core)"
                    } else {
                        "Deskripsi YouTube (kanalcast-core)"
                    })
                    .size(11)
                    .color(p.text_muted),
                    text(desc_text)
                        .size(12)
                        .color(p.text)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(6),
                mode,
                false,
            ));

            col = col.push(
                column![
                    row![
                        text("Budget Tag YouTube").size(12).color(p.text_secondary),
                        space().width(Fill),
                        text(format!("{tags_len}/500"))
                            .size(12)
                            .color(if tags_len > 500 { p.danger } else { p.text_muted }),
                    ]
                    .align_y(Alignment::Center),
                    progress_bar(0.0..=500.0, (tags_len as f32).min(500.0))
                        .girth(6)
                        .style(progress_bar_style(mode, tags_len > 500)),
                    text(studio.yt_tags.clone())
                        .size(11)
                        .color(p.text_muted)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(6),
            );

            col.into()
        }
        PlatformTarget::YouTubeShorts => {
            let input = text_input("Shorts Title (#Shorts <= 100 chars)...", &studio.shorts_title)
                .on_input(|v| Message::PlatformCaptionChanged {
                    target: PlatformTarget::YouTubeShorts,
                    value: v,
                })
                .padding(9)
                .size(12)
                .style(input_style(mode));
            column![
                row![
                    badge("9:16 Vertical <= 180s", BadgeTone::Accent, mode),
                    space().width(Fill),
                    text(format!("{}/100", studio.shorts_title.chars().count()))
                        .size(11)
                        .color(p.text_muted),
                ],
                input,
                inset_card(kv_row("Description", studio.ig_caption.clone(), mode), mode, false),
            ]
            .spacing(8)
            .into()
        }
        PlatformTarget::Instagram => {
            let input = text_input("Caption Instagram Reels...", &studio.ig_caption)
                .on_input(|v| Message::PlatformCaptionChanged {
                    target: PlatformTarget::Instagram,
                    value: v,
                })
                .padding(9)
                .size(12)
                .style(input_style(mode));
            column![
                badge("Meta Graph v25.0 Reels (9:16)", BadgeTone::Accent, mode),
                input,
                inset_card(kv_row("Hashtags", studio.yt_tags.clone(), mode), mode, false),
            ]
            .spacing(8)
            .into()
        }
        PlatformTarget::TikTok => {
            let input = text_input("Caption TikTok...", &studio.tt_caption)
                .on_input(|v| Message::PlatformCaptionChanged {
                    target: PlatformTarget::TikTok,
                    value: v,
                })
                .padding(9)
                .size(12)
                .style(input_style(mode));
            column![
                row![
                    pill_button(
                        if studio.tiktok_post_mode == "DIRECT_POST" {
                            "Mode: DIRECT_POST"
                        } else {
                            "Mode: UPLOAD (Draft Inbox)"
                        },
                        studio.tiktok_post_mode == "DIRECT_POST",
                        mode,
                        Message::ToggleTikTokPostMode,
                    ),
                    space().width(Fill),
                    badge("10 MB Chunked", BadgeTone::Neutral, mode),
                ],
                input,
            ]
            .spacing(8)
            .into()
        }
        PlatformTarget::Facebook => {
            let input = text_input("Judul / Caption Facebook...", &studio.fb_title)
                .on_input(|v| Message::PlatformCaptionChanged {
                    target: PlatformTarget::Facebook,
                    value: v,
                })
                .padding(9)
                .size(12)
                .style(input_style(mode));
            column![
                pill_button(
                    if studio.fb_as_reel {
                        "Format: Facebook Reel 9:16"
                    } else {
                        "Format: Feed Video"
                    },
                    studio.fb_as_reel,
                    mode,
                    Message::ToggleFacebookReel,
                ),
                input,
            ]
            .spacing(8)
            .into()
        }
        PlatformTarget::Threads => {
            let th_len = studio.th_text.chars().count();
            let input = text_input("Teks Threads (maks 500 karakter)...", &studio.th_text)
                .on_input(|v| Message::PlatformCaptionChanged {
                    target: PlatformTarget::Threads,
                    value: v,
                })
                .padding(9)
                .size(12)
                .style(input_style(mode));
            column![
                row![
                    badge("Text-only zero R2", BadgeTone::Accent, mode),
                    space().width(Fill),
                    text(format!("{th_len}/500"))
                        .size(12)
                        .color(if th_len > 500 { p.danger } else { p.text_muted }),
                ],
                input,
                progress_bar(0.0..=500.0, (th_len as f32).min(500.0))
                    .girth(6)
                    .style(progress_bar_style(mode, th_len > 500)),
            ]
            .spacing(8)
            .into()
        }
    };

    panel_card(
        column![
            text(if is_en {
                "Multi-Platform SEO Composer"
            } else {
                "Composer & Optimasi SEO"
            })
            .size(15)
            .color(p.text),
            target_bar,
            body,
        ]
        .spacing(12),
        mode,
    )
    .width(Fill)
    .into()
}
