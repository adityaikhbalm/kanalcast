use super::filters::{build_full_filter_graph_with_montage, tail_lines};
use super::{new_command, reject_unsafe_media_path, validate_local_asset_path, MediaEngine, TempFileGuard};
use crate::captions::{
    build_clip_ass, build_clip_ass_for_segments, montage_output_layout, AssRenderOptions, TimeRemapper,
};
use crate::error::{KanalCastError, Result};
use crate::http::kanalcast_temp_dir;
use crate::models::{ClipPreset, ClipResult, FaceTrackKeyframe, RenderProgressEvent, VerticalCropMode, WordTimestamp};
use crate::process_guard::ChildKillGuard;
use crate::seo::sanitize_montage_segments;
use crate::tracker::{analyze_subject_trajectory_with_cancel, remap_keyframes, TrackOptions};
use crate::whisper::load_words_sidecar;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

impl MediaEngine {
    /// Backward-compatible clip render API (used by CLI and unit tests).
    pub fn render_vertical_clip(
        &self,
        input_path: &Path,
        output_path: &Path,
        preset: &ClipPreset,
        subtitle_srt_path: Option<&Path>,
    ) -> Result<ClipResult> {
        self.render_vertical_clip_with_progress(
            input_path,
            output_path,
            preset,
            subtitle_srt_path,
            None,
            |_| {},
        )
    }

    pub fn render_vertical_clip_with_progress<F>(
        &self,
        input_path: &Path,
        output_path: &Path,
        preset: &ClipPreset,
        subtitle_srt_path: Option<&Path>,
        explicit_words: Option<&[WordTimestamp]>,
        on_progress: F,
    ) -> Result<ClipResult>
    where
        F: FnMut(RenderProgressEvent),
    {
        self.render_vertical_clip_with_cancel(
            input_path,
            output_path,
            preset,
            subtitle_srt_path,
            explicit_words,
            None,
            on_progress,
        )
    }

    /// Full studio 1080x1920 9:16 vertical clip renderer supporting optional cancellation via `AtomicBool`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_vertical_clip_with_cancel<F>(
        &self,
        input_path: &Path,
        output_path: &Path,
        preset: &ClipPreset,
        subtitle_srt_path: Option<&Path>,
        explicit_words: Option<&[WordTimestamp]>,
        cancel_flag: Option<&AtomicBool>,
        mut on_progress: F,
    ) -> Result<ClipResult>
    where
        F: FnMut(RenderProgressEvent),
    {
        if !preset.start_sec.is_finite()
            || !preset.end_sec.is_finite()
            || preset.start_sec < 0.0
            || preset.end_sec <= preset.start_sec
        {
            return Err(KanalCastError::Validation(
                "Clip start_sec must be >= 0 and end_sec must be greater than start_sec.".into(),
            ));
        }

        reject_unsafe_media_path(output_path, "clip output")?;
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let probe = self.probe(input_path)?;
        if probe.width == 0 || probe.height == 0 {
            return Err(KanalCastError::Media(
                "Invalid video dimensions (width or height is 0).".into(),
            ));
        }
        let has_source_audio = probe.audio_codec.is_some();
        let (clip_start, clip_end) = if probe.duration_sec > 0.5 {
            let max_d = probe.duration_sec;
            let cs = preset.start_sec.clamp(0.0, (max_d - 0.1).max(0.0));
            let ce = preset.end_sec.clamp((cs + 0.1).min(max_d), max_d);
            (cs, ce)
        } else {
            (preset.start_sec, preset.end_sec)
        };

        // Validate optional external overlay / BGM paths strictly before building FFmpeg arguments.
        let bgm_path_opt: Option<PathBuf> = preset
            .bgm_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        if let Some(ref bp) = bgm_path_opt {
            validate_local_asset_path(bp, &["mp3", "wav", "m4a", "aac", "ogg", "flac"], "BGM audio")?;
        }

        let watermark_path_opt: Option<PathBuf> = preset
            .watermark_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        if let Some(ref wp) = watermark_path_opt {
            validate_local_asset_path(wp, &["png", "jpg", "jpeg", "webp"], "watermark image")?;
        }

        let clip_label = preset.label.clone();
        let montage_pairs: Vec<(f64, f64)> = preset
            .montage_segments
            .as_deref()
            .map(|raw| sanitize_montage_segments(raw, probe.duration_sec))
            .filter(|segs| segs.len() >= 2)
            .map(|segs| segs.into_iter().map(|s| (s.start_sec, s.end_sec)).collect())
            .unwrap_or_default();
        let is_montage = montage_pairs.len() >= 2;
        let want_crossfade = preset
            .montage_transition
            .as_deref()
            .map(|t| t.trim().eq_ignore_ascii_case("crossfade"))
            .unwrap_or(false);
        let montage_fade_sec = if is_montage
            && want_crossfade
            && montage_pairs.iter().all(|&(s, e)| (e - s) >= 1.2)
        {
            0.20
        } else {
            0.0
        };

        let raw_duration = if is_montage {
            let (_, tot) = montage_output_layout(&montage_pairs, montage_fade_sec);
            tot
        } else {
            (clip_end - clip_start).max(0.1)
        };

        on_progress(RenderProgressEvent {
            clip_label: clip_label.clone(),
            percent: 2,
            out_time_sec: 0.0,
            total_sec: raw_duration,
            speed: String::new(),
            stage: "prepare".into(),
        });

        // 1. Optional 2-Pass Jump-Cut Auto Silence Removal (skipped for multi-scene Highlight Montage).
        let mut kept_segments: Vec<(f64, f64)> = Vec::new();
        let mut silence_removed_sec = 0.0_f64;
        let mut remapper_opt: Option<TimeRemapper> = None;

        if !is_montage && preset.remove_silence && has_source_audio {
            on_progress(RenderProgressEvent {
                clip_label: clip_label.clone(),
                percent: 6,
                out_time_sec: 0.0,
                total_sec: raw_duration,
                speed: String::new(),
                stage: "silence_scan".into(),
            });
            match self.detect_speech_segments_with_cancel(
                input_path,
                clip_start,
                clip_end,
                preset.silence_threshold_db,
                preset.silence_min_sec,
                cancel_flag,
            ) {
                Ok((segs, removed)) => {
                    if removed >= 0.35 && !segs.is_empty() {
                        let rm = TimeRemapper::from_kept_segments(&segs);
                        if rm.output_duration() >= 1.0 {
                            kept_segments = segs;
                            silence_removed_sec = removed;
                            remapper_opt = Some(rm);
                        }
                    }
                }
                Err(err)
                    if cancel_flag
                        .map(|f| f.load(Ordering::Relaxed))
                        .unwrap_or(false) =>
                {
                    return Err(err);
                }
                Err(_) => {}
            }
        }

        let effective_duration = if is_montage {
            raw_duration
        } else {
            remapper_opt
                .as_ref()
                .map(|r| r.output_duration())
                .unwrap_or(raw_duration)
                .max(0.1)
        };

        // 2. Load `.SRT` + optional word-level sidecar JSON and compile `.ASS` overlay (subtitles + Hook Banner + Outro CTA).
        let mut _srt_guard: Option<TempFileGuard> = None;
        let mut karaoke_burned = false;
        let mut word_level_synced = false;

        let raw_srt_opt = if preset.burn_subtitles {
            subtitle_srt_path.and_then(|p| {
                const MAX_SRT_BYTES: u64 = 16 * 1024 * 1024;
                crate::path_safety::reject_unsafe_local_path(p, "subtitle SRT", true).ok()?;
                let meta = std::fs::metadata(p).ok()?;
                if !meta.is_file() || meta.len() > MAX_SRT_BYTES {
                    return None;
                }
                std::fs::read_to_string(p).ok()
            })
        } else {
            None
        };
        let sidecar_words = if explicit_words.is_none() && preset.burn_subtitles {
            subtitle_srt_path.and_then(load_words_sidecar)
        } else {
            None
        };
        let effective_words: Option<&[WordTimestamp]> =
            explicit_words.or(sidecar_words.as_deref());

        let has_hook = preset
            .hook_banner_text
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let has_outro = preset
            .outro_cta_text
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let want_ass = (preset.burn_subtitles && raw_srt_opt.is_some())
            || has_hook
            || has_outro;

        let safe_sub_path: Option<(PathBuf, bool)> = if want_ass {
            let ass_opts = AssRenderOptions {
                style_name: preset.subtitle_style.clone(),
                font_name: preset.subtitle_font.clone(),
                font_size: preset.subtitle_font_size,
                position: preset.subtitle_position.clone(),
                max_words: preset.subtitle_max_words,
                karaoke: preset.karaoke_subtitles,
                burn_subtitles: preset.burn_subtitles && raw_srt_opt.is_some(),
                hook_banner_text: preset.hook_banner_text.clone(),
                hook_banner_sec: preset.hook_banner_sec,
                outro_cta_text: preset.outro_cta_text.clone(),
            };
            let (ass_content, used_words) = if is_montage {
                build_clip_ass_for_segments(
                    raw_srt_opt.as_deref(),
                    effective_words,
                    &montage_pairs,
                    montage_fade_sec,
                    &ass_opts,
                )
            } else {
                build_clip_ass(
                    raw_srt_opt.as_deref(),
                    effective_words,
                    clip_start,
                    clip_end,
                    remapper_opt.as_ref(),
                    &ass_opts,
                )
            };
            let tmp = kanalcast_temp_dir().join(format!("kanalcast_sub_{}.ass", Uuid::new_v4()));
            std::fs::write(&tmp, ass_content)?;
            _srt_guard = Some(TempFileGuard(tmp.clone()));
            karaoke_burned = preset.burn_subtitles && raw_srt_opt.is_some() && preset.karaoke_subtitles;
            word_level_synced = used_words;
            Some((tmp, true))
        } else {
            None
        };

        // 3. Optional opt-in AI Vision / Active-Speaker Auto-Tracking (supports standalone jump-cuts and montages).
        let track_opts = TrackOptions {
            subject_mode: preset
                .vision_subject_mode
                .clone()
                .unwrap_or_else(|| "auto".into()),
            model_tier: preset
                .vision_model_tier
                .clone()
                .unwrap_or_else(|| "light".into()),
        };
        let tracked_keyframes: Option<Vec<FaceTrackKeyframe>> = if preset.auto_track_face
            && matches!(preset.crop_mode, VerticalCropMode::Crop)
        {
            let custom_clean: Option<Vec<FaceTrackKeyframe>> = preset
                .custom_track_keyframes
                .as_ref()
                .map(|custom| {
                    let mut clean: Vec<FaceTrackKeyframe> = custom
                        .iter()
                        .filter(|kf| kf.time_sec.is_finite() && kf.center_x_norm.is_finite())
                        .map(|kf| FaceTrackKeyframe {
                            time_sec: kf.time_sec.max(0.0),
                            center_x_norm: kf.center_x_norm.clamp(0.16, 0.84),
                            confidence: kf.confidence.clamp(0.0, 1.0),
                            scene_cut: kf.scene_cut,
                        })
                        .collect();
                    clean.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
                    clean
                })
                .filter(|c| !c.is_empty());

            if let Some(clean) = custom_clean {
                let kfs = if let Some(ref rm) = remapper_opt {
                    remap_keyframes(&clean, rm)
                } else {
                    clean
                };
                Some(crate::tracker::downsample_keyframes(
                    &kfs,
                    crate::tracker::MAX_DYNAMIC_CROP_KEYFRAMES,
                ))
            } else if is_montage {
                on_progress(RenderProgressEvent {
                    clip_label: clip_label.clone(),
                    percent: 12,
                    out_time_sec: 0.0,
                    total_sec: effective_duration,
                    speed: String::new(),
                    stage: "face_track".into(),
                });
                let (layout, _) = montage_output_layout(&montage_pairs, montage_fade_sec);
                let mut combined_kfs: Vec<FaceTrackKeyframe> = Vec::new();
                for (seg_idx, &(s, e)) in montage_pairs.iter().enumerate() {
                    let res = match analyze_subject_trajectory_with_cancel(
                        &self.ffmpeg_bin,
                        input_path,
                        s,
                        e,
                        &track_opts,
                        cancel_flag,
                    ) {
                        Ok(r) => r,
                        Err(err)
                            if cancel_flag
                                .map(|f| f.load(Ordering::Relaxed))
                                .unwrap_or(false) =>
                        {
                            return Err(err);
                        }
                        Err(_) => continue,
                    };
                    {
                        let base_t = layout[seg_idx].0;
                        let seg_visible_end = if seg_idx + 1 < montage_pairs.len() {
                            layout[seg_idx + 1].0 - 0.01
                        } else {
                            effective_duration
                        };
                        for (kf_idx, mut kf) in res.keyframes.into_iter().enumerate() {
                            kf.time_sec += base_t;
                            if kf.time_sec > seg_visible_end {
                                continue;
                            }
                            if seg_idx > 0 && kf_idx == 0 {
                                kf.scene_cut = true;
                            }
                            if let Some(last) = combined_kfs.last() {
                                if kf.time_sec <= last.time_sec {
                                    kf.time_sec = last.time_sec + 0.01;
                                }
                            }
                            combined_kfs.push(kf);
                        }
                    }
                }
                if combined_kfs.is_empty() {
                    None
                } else {
                    Some(crate::tracker::downsample_keyframes(
                        &combined_kfs,
                        crate::tracker::MAX_DYNAMIC_CROP_KEYFRAMES,
                    ))
                }
            } else {
                on_progress(RenderProgressEvent {
                    clip_label: clip_label.clone(),
                    percent: 12,
                    out_time_sec: 0.0,
                    total_sec: effective_duration,
                    speed: String::new(),
                    stage: "face_track".into(),
                });
                match analyze_subject_trajectory_with_cancel(
                    &self.ffmpeg_bin,
                    input_path,
                    clip_start,
                    clip_end,
                    &track_opts,
                    cancel_flag,
                ) {
                    Ok(res) if !res.keyframes.is_empty() => {
                        let kfs = if let Some(ref rm) = remapper_opt {
                            remap_keyframes(&res.keyframes, rm)
                        } else {
                            res.keyframes
                        };
                        Some(kfs)
                    }
                    Err(err)
                        if cancel_flag
                            .map(|f| f.load(Ordering::Relaxed))
                            .unwrap_or(false) =>
                    {
                        return Err(err);
                    }
                    _ => None,
                }
            }
        } else {
            None
        };
        let face_tracked = tracked_keyframes.is_some();

        // 4. Build composable FFmpeg filter_complex graph (video + audio DSP + watermark + progress bar + ASS).
        let target_fps = resolve_output_fps(preset.output_fps, probe.fps);
        let n_video_inputs = if is_montage { montage_pairs.len() } else { 1 };
        let mut next_input_idx = n_video_inputs;
        let bgm_input_idx = if bgm_path_opt.is_some() {
            let idx = next_input_idx;
            next_input_idx += 1;
            Some(idx)
        } else {
            None
        };
        let wm_input_idx = if watermark_path_opt.is_some() {
            let idx = next_input_idx;
            Some(idx)
        } else {
            None
        };

        let (filter_complex, has_output_audio) = build_full_filter_graph_with_montage(
            preset,
            probe.width,
            probe.height,
            has_source_audio,
            effective_duration,
            &kept_segments,
            &montage_pairs,
            montage_fade_sec,
            target_fps,
            safe_sub_path.as_ref().map(|(p, is_ass)| (p.as_path(), *is_ass)),
            tracked_keyframes.as_deref(),
            bgm_input_idx,
            wm_input_idx,
        );

        let video_inputs: Vec<(f64, f64)> = if is_montage {
            montage_pairs
                .iter()
                .map(|&(s, e)| (s, (e - s).max(0.1)))
                .collect()
        } else {
            vec![(clip_start, raw_duration)]
        };
        let chosen_encoder = self.resolve_encoder_choice(&preset.hw_encoder);

        // Try chosen encoder first; if GPU encode ever fails at runtime, automatically fall back to CPU `libx264`.
        let mut actual_encoder = chosen_encoder.clone();
        let render_res = self.execute_ffmpeg_render(
            input_path,
            bgm_path_opt.as_deref(),
            watermark_path_opt.as_deref(),
            output_path,
            &video_inputs,
            effective_duration,
            &filter_complex,
            has_output_audio,
            target_fps,
            &chosen_encoder,
            &clip_label,
            cancel_flag,
            &mut on_progress,
        );

        if let Err(err) = render_res {
            let cancelled = cancel_flag
                .map(|f| f.load(Ordering::Relaxed))
                .unwrap_or(false);
            if !cancelled && chosen_encoder != "libx264" {
                actual_encoder = "libx264".to_string();
                self.execute_ffmpeg_render(
                    input_path,
                    bgm_path_opt.as_deref(),
                    watermark_path_opt.as_deref(),
                    output_path,
                    &video_inputs,
                    effective_duration,
                    &filter_complex,
                    has_output_audio,
                    target_fps,
                    "libx264",
                    &clip_label,
                    cancel_flag,
                    &mut on_progress,
                )?;
            } else {
                return Err(err);
            }
        }

        let thumb_path = output_path.with_extension("jpg");
        let thumb_safe = reject_unsafe_media_path(&thumb_path, "clip thumbnail").is_ok()
            && !std::fs::symlink_metadata(&thumb_path)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
        let thumb_ok = thumb_safe
            && self
                .extract_thumbnail(
                    output_path,
                    &thumb_path,
                    (effective_duration * 0.25).min(2.0),
                )
                .is_ok();

        let out_probe = self.probe(output_path)?;
        on_progress(RenderProgressEvent {
            clip_label,
            percent: 100,
            out_time_sec: out_probe.duration_sec,
            total_sec: out_probe.duration_sec.max(effective_duration),
            speed: String::new(),
            stage: "done".into(),
        });

        Ok(ClipResult {
            output_path: output_path.to_string_lossy().into_owned(),
            thumbnail_path: if thumb_ok {
                Some(thumb_path.to_string_lossy().into_owned())
            } else {
                None
            },
            duration_sec: out_probe.duration_sec,
            width: out_probe.width,
            height: out_probe.height,
            size_bytes: out_probe.size_bytes,
            face_tracked,
            karaoke_burned,
            encoder_used: actual_encoder,
            silence_removed_sec: (silence_removed_sec * 100.0).round() / 100.0,
            voice_enhanced: preset.voice_enhance && has_source_audio,
            bgm_mixed: bgm_path_opt.is_some(),
            word_level_synced,
        })
    }

    fn resolve_encoder_choice(&self, requested: &str) -> String {
        let req = requested.trim().to_ascii_lowercase();
        if req == "cpu" || req == "libx264" {
            return "libx264".to_string();
        }
        let caps = self.detect_encoders();
        let map_codec = |id: &str| match id {
            "nvenc" => "h264_nvenc",
            "qsv" => "h264_qsv",
            "amf" => "h264_amf",
            _ => "libx264",
        };
        if req == "auto" || req.is_empty() {
            return map_codec(&caps.recommended).to_string();
        }
        if caps.available.iter().any(|a| a == &req) {
            return map_codec(&req).to_string();
        }
        "libx264".to_string()
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_ffmpeg_render<F>(
        &self,
        input_path: &Path,
        bgm_path: Option<&Path>,
        watermark_path: Option<&Path>,
        output_path: &Path,
        video_segments: &[(f64, f64)],
        effective_duration: f64,
        filter_complex: &str,
        has_output_audio: bool,
        target_fps: u32,
        encoder: &str,
        clip_label: &str,
        cancel_flag: Option<&AtomicBool>,
        on_progress: &mut F,
    ) -> Result<()>
    where
        F: FnMut(RenderProgressEvent),
    {
        if cancel_flag.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
            return Err(KanalCastError::Validation("Render cancelled by user.".into()));
        }
        let mut cmd = new_command(&self.ffmpeg_bin);
        cmd.args(["-y", "-nostats", "-progress", "pipe:1"]);
        for &(start_sec, raw_dur) in video_segments {
            cmd.args([
                "-protocol_whitelist",
                "file",
                "-ss",
                &format!("{start_sec:.3}"),
                "-t",
                &format!("{raw_dur:.3}"),
                "-i",
            ])
            .arg(input_path);
        }

        if let Some(bgm) = bgm_path {
            cmd.args(["-protocol_whitelist", "file", "-stream_loop", "-1", "-i"])
                .arg(bgm);
        }
        if let Some(wm) = watermark_path {
            cmd.args(["-protocol_whitelist", "file", "-i"]).arg(wm);
        }

        cmd.args(["-filter_complex", filter_complex])
            .args(["-map", "[vout]"]);

        if has_output_audio {
            cmd.args(["-map", "[aout]"]);
        }

        // Video encoder flags (with safe BT.709 High profile across CPU/GPU encoders)
        match encoder {
            "h264_nvenc" => {
                cmd.args([
                    "-c:v", "h264_nvenc", "-preset", "p4", "-rc", "vbr", "-cq", "19", "-b:v", "0",
                    "-profile:v", "high",
                ]);
            }
            "h264_qsv" => {
                cmd.args([
                    "-c:v",
                    "h264_qsv",
                    "-preset",
                    "medium",
                    "-global_quality",
                    "20",
                    "-profile:v",
                    "high",
                ]);
            }
            "h264_amf" => {
                cmd.args([
                    "-c:v",
                    "h264_amf",
                    "-quality",
                    "balanced",
                    "-rc",
                    "cqp",
                    "-qp_i",
                    "19",
                    "-qp_p",
                    "19",
                    "-profile:v",
                    "high",
                ]);
            }
            _ => {
                cmd.args([
                    "-c:v", "libx264", "-crf", "16", "-preset", "medium", "-profile:v", "high",
                    "-level:v", "4.2",
                ]);
            }
        }

        cmd.args([
            "-pix_fmt",
            "yuv420p",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-colorspace",
            "bt709",
            "-color_range",
            "tv",
            "-r",
            &target_fps.to_string(),
        ]);

        if has_output_audio {
            cmd.args(["-c:a", "aac", "-b:a", "192k", "-ar", "48000"]);
        }

        cmd.args(["-movflags", "+faststart"])
            .arg(output_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = ChildKillGuard::new(cmd.spawn().map_err(|e| {
            KanalCastError::Media(format!("Failed to execute FFmpeg clip render: {e}"))
        })?);

        let stderr_pipe = child.as_mut().and_then(|c| c.stderr.take());
        let stderr_handle = std::thread::spawn(move || {
            let mut ring: VecDeque<String> = VecDeque::with_capacity(32);
            if let Some(pipe) = stderr_pipe {
                for line in BufReader::new(pipe).lines().map_while(std::result::Result::ok) {
                    if ring.len() >= 32 {
                        ring.pop_front();
                    }
                    ring.push_back(line);
                }
            }
            ring.into_iter().collect::<Vec<_>>().join("\n")
        });

        let mut last_pct: u8 = 12;
        let mut cur_speed = String::new();
        let mut cancelled_during_run = false;
        if let Some(stdout) = child.as_mut().and_then(|c| c.stdout.take()) {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(std::result::Result::ok) {
                if cancel_flag.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
                    cancelled_during_run = true;
                    break;
                }
                let trimmed = line.trim();
                if let Some(val) = trimmed.strip_prefix("speed=") {
                    cur_speed = val.trim().to_string();
                } else if let Some(val) = trimmed.strip_prefix("out_time_us=") {
                    if let Ok(us) = val.trim().parse::<i64>() {
                        let out_sec = (us.max(0) as f64) / 1_000_000.0;
                        let ratio = (out_sec / effective_duration.max(0.1)).clamp(0.0, 0.99);
                        let pct = (15.0 + ratio * 84.0).round().clamp(15.0, 99.0) as u8;
                        if pct > last_pct {
                            last_pct = pct;
                            on_progress(RenderProgressEvent {
                                clip_label: clip_label.to_string(),
                                percent: pct,
                                out_time_sec: out_sec,
                                total_sec: effective_duration,
                                speed: cur_speed.clone(),
                                stage: format!("render:{encoder}"),
                            });
                        }
                    }
                }
            }
        }

        if cancelled_during_run
            || cancel_flag.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false)
        {
            child.kill_and_wait();
            let _ = stderr_handle.join();
            let _ = std::fs::remove_file(output_path);
            return Err(KanalCastError::Validation("Render cancelled by user.".into()));
        }

        let status = child.wait().map_err(|e| {
            let _ = std::fs::remove_file(output_path);
            KanalCastError::Media(format!("Failed waiting for FFmpeg clip render: {e}"))
        })?;
        let stderr = stderr_handle.join().unwrap_or_default();

        if !status.success() {
            let _ = std::fs::remove_file(output_path);
            return Err(KanalCastError::Media(format!(
                "FFmpeg clip render ({encoder}) failed:\n{}",
                tail_lines(&stderr, 20)
            )));
        }
        Ok(())
    }
}

pub(super) fn resolve_output_fps(requested: u32, src_fps: f64) -> u32 {
    match requested {
        60 => 60,
        0 => src_fps.round().clamp(24.0, 60.0) as u32,
        other if (24..=60).contains(&other) => other,
        _ => 30,
    }
}
