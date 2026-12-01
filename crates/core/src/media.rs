use crate::captions::{
    build_clip_ass, build_clip_ass_for_segments, montage_output_layout, shift_srt_for_segments,
    shift_srt_with_remapper, AssRenderOptions, TimeRemapper,
};
use crate::config::AppConfig;
use crate::error::{KanalCastError, Result};
use crate::http::kanalcast_temp_dir;
use crate::models::{
    AudioPeak, ClipPreset, ClipResult, EncoderCapabilities, FaceTrackKeyframe, FaceTrackResult,
    Platform, RenderProgressEvent, VerticalCropMode, VideoProbe, WordTimestamp,
};
use crate::seo::sanitize_montage_segments;
use crate::tracker::{
    analyze_subject_trajectory_with_options, build_dynamic_crop_x_expr, remap_keyframes,
    TrackOptions,
};
use crate::whisper::load_words_sidecar;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

fn reject_unsafe_media_path(path: &Path, label: &str) -> Result<()> {
    let s = path.to_string_lossy();
    let trimmed = s.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.starts_with(r"\\")
        || trimmed.starts_with("//")
    {
        return Err(KanalCastError::Validation(format!(
            "Invalid {label} file path."
        )));
    }
    Ok(())
}

pub(crate) fn validate_local_video_path(path: &Path) -> Result<()> {
    reject_unsafe_media_path(path, "media input")?;
    if !path.is_file() {
        return Err(KanalCastError::Media(format!(
            "Video file does not exist: {}",
            path.display()
        )));
    }
    Ok(())
}

pub(crate) fn validate_local_asset_path(
    path: &Path,
    allowed_exts: &[&str],
    label: &str,
) -> Result<()> {
    reject_unsafe_media_path(path, label)?;
    if !path.is_file() {
        return Err(KanalCastError::Media(format!(
            "{label} file does not exist: {}",
            path.display()
        )));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !allowed_exts.iter().any(|a| *a == ext) {
        return Err(KanalCastError::Validation(format!(
            "Unsupported {label} extension '.{ext}'. Allowed: {}.",
            allowed_exts.join(", ")
        )));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
fn new_command(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

static ENCODER_CACHE: OnceLock<Mutex<HashMap<String, EncoderCapabilities>>> = OnceLock::new();

pub struct MediaEngine {
    ffmpeg_bin: String,
    ffprobe_bin: String,
}

impl MediaEngine {
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            ffmpeg_bin: cfg.ffmpeg_bin.clone(),
            ffprobe_bin: cfg.ffprobe_bin.clone(),
        }
    }

    pub fn check_ffmpeg(&self) -> Result<String> {
        let out = new_command(&self.ffmpeg_bin)
            .arg("-version")
            .output()
            .map_err(|e| {
                KanalCastError::Media(format!(
                    "FFmpeg binary '{}' not found or failed to start: {e}",
                    self.ffmpeg_bin
                ))
            })?;
        if !out.status.success() {
            return Err(KanalCastError::Media(
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ));
        }
        let first_line = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("ffmpeg")
            .to_string();
        Ok(first_line)
    }

    /// Probes which GPU hardware H.264 encoders (`nvenc`, `qsv`, `amf`) actually initialize on
    /// this machine by running a tiny 50 ms smoke test, cached per FFmpeg binary path.
    pub fn detect_encoders(&self) -> EncoderCapabilities {
        let cache = ENCODER_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some(hit) = guard.get(&self.ffmpeg_bin) {
                return hit.clone();
            }
        }

        let mut available = Vec::new();
        for (id, codec) in [
            ("nvenc", "h264_nvenc"),
            ("qsv", "h264_qsv"),
            ("amf", "h264_amf"),
        ] {
            if self.smoke_test_encoder(codec) {
                available.push(id.to_string());
            }
        }
        available.push("cpu".to_string());
        let recommended = available
            .first()
            .cloned()
            .unwrap_or_else(|| "cpu".to_string());
        let caps = EncoderCapabilities {
            available,
            recommended,
        };

        if let Ok(mut guard) = cache.lock() {
            guard.insert(self.ffmpeg_bin.clone(), caps.clone());
        }
        caps
    }

    fn smoke_test_encoder(&self, codec: &str) -> bool {
        new_command(&self.ffmpeg_bin)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=256x256:d=0.05:r=30",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                codec,
                "-f",
                "null",
                "-",
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    pub fn probe(&self, video_path: &Path) -> Result<VideoProbe> {
        validate_local_video_path(video_path)?;

        let output = new_command(&self.ffprobe_bin)
            .args([
                "-v",
                "quiet",
                "-protocol_whitelist",
                "file",
                "-print_format",
                "json",
                "-show_format",
                "-show_streams",
            ])
            .arg(video_path)
            .output()
            .map_err(|e| {
                KanalCastError::Media(format!(
                    "Failed to run ffprobe '{}': {e}",
                    self.ffprobe_bin
                ))
            })?;

        if !output.status.success() {
            return Err(KanalCastError::Media(format!(
                "ffprobe failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }

        let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        let streams = json["streams"]
            .as_array()
            .ok_or_else(|| KanalCastError::Media("No streams found in ffprobe output".into()))?;

        let vstream = streams
            .iter()
            .find(|s| s["codec_type"].as_str() == Some("video"))
            .ok_or_else(|| KanalCastError::Media("No video stream found".into()))?;
        let astream = streams
            .iter()
            .find(|s| s["codec_type"].as_str() == Some("audio"));

        let width = vstream["width"].as_u64().unwrap_or(0) as u32;
        let height = vstream["height"].as_u64().unwrap_or(0) as u32;
        let video_codec = vstream["codec_name"]
            .as_str()
            .unwrap_or("unknown")
            .to_string();
        let audio_codec = astream
            .and_then(|s| s["codec_name"].as_str())
            .map(String::from);

        let fps = parse_fraction(vstream["avg_frame_rate"].as_str().unwrap_or("30/1"));
        let duration_sec = json["format"]["duration"]
            .as_str()
            .and_then(|d| d.parse::<f64>().ok())
            .or_else(|| {
                vstream["duration"]
                    .as_str()
                    .and_then(|d| d.parse::<f64>().ok())
            })
            .unwrap_or(0.0);

        let size_bytes = std::fs::metadata(video_path)?.len();
        let bitrate_kbps = json["format"]["bit_rate"]
            .as_str()
            .and_then(|b| b.parse::<u64>().ok())
            .map(|b| b / 1000)
            .unwrap_or_else(|| {
                if duration_sec > 0.0 {
                    ((size_bytes as f64 * 8.0) / duration_sec / 1000.0) as u64
                } else {
                    0
                }
            });

        Ok(VideoProbe {
            path: video_path.to_string_lossy().into_owned(),
            width,
            height,
            duration_sec,
            fps,
            video_codec,
            audio_codec,
            size_bytes,
            bitrate_kbps,
        })
    }

    /// Scans audio energy across a video in 1-second RMS windows via 4 kHz mono PCM streaming
    /// and returns top vocal energy / laughter / climax peaks spaced at least 22 seconds apart.
    pub fn detect_audio_peaks(&self, video_path: &Path) -> Result<Vec<AudioPeak>> {
        validate_local_video_path(video_path)?;
        let mut child = new_command(&self.ffmpeg_bin)
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-t",
                "7200",
                "-i",
            ])
            .arg(video_path)
            .args(["-vn", "-ac", "1", "-ar", "4000", "-f", "s16le", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| KanalCastError::Media(format!("Audio peak scan failed to start: {e}")))?;

        let Some(stdout) = child.stdout.take() else {
            let _ = child.wait();
            return Ok(Vec::new());
        };

        let mut reader = BufReader::new(stdout);
        // 1 second of 4000 Hz 16-bit mono PCM = 8000 bytes.
        let mut buf = vec![0u8; 8000];
        let mut windows_db: Vec<(f64, f64)> = Vec::new();
        let mut sec_idx = 0usize;

        loop {
            let mut filled = 0usize;
            while filled < buf.len() {
                match reader.read(&mut buf[filled..]) {
                    Ok(0) => break,
                    Ok(n) => filled += n,
                    Err(_) => break,
                }
            }
            if filled < 400 {
                break;
            }
            let sample_count = filled / 2;
            let mut sum_sq = 0.0_f64;
            for chunk in buf[..(sample_count * 2)].as_chunks::<2>().0 {
                let s = i16::from_le_bytes(*chunk) as f64 / 32768.0;
                sum_sq += s * s;
            }
            let rms = (sum_sq / sample_count as f64).sqrt();
            let db = if rms > 1e-6 {
                20.0 * rms.log10()
            } else {
                -96.0
            };
            windows_db.push((sec_idx as f64 + 0.5, db));
            sec_idx += 1;
        }
        let _ = child.wait();

        Ok(extract_top_audio_peaks(&windows_db, 10, 22.0))
    }

    /// Runs FFmpeg `silencedetect` on `[start_sec, end_sec]` and returns kept speech intervals
    /// `(start, end)` in clip-relative seconds plus total seconds removed.
    pub fn detect_speech_segments(
        &self,
        video_path: &Path,
        start_sec: f64,
        end_sec: f64,
        threshold_db: f32,
        min_silence_sec: f32,
    ) -> Result<(Vec<(f64, f64)>, f64)> {
        validate_local_video_path(video_path)?;
        let dur = (end_sec - start_sec).max(0.1);
        let db = threshold_db.clamp(-55.0, -18.0);
        let min_d = min_silence_sec.clamp(0.25, 2.5);

        let out = new_command(&self.ffmpeg_bin)
            .args([
                "-v",
                "info",
                "-protocol_whitelist",
                "file",
                "-ss",
                &format!("{:.3}", start_sec.max(0.0)),
                "-t",
                &format!("{:.3}", dur),
                "-i",
            ])
            .arg(video_path)
            .args([
                "-vn",
                "-af",
                &format!("silencedetect=noise={db:.1}dB:d={min_d:.2}"),
                "-f",
                "null",
                "-",
            ])
            .output()
            .map_err(|e| KanalCastError::Media(format!("FFmpeg silencedetect failed: {e}")))?;

        let stderr = String::from_utf8_lossy(&out.stderr);
        let silences = parse_silencedetect_log(&stderr, dur);
        Ok(build_kept_speech_segments(&silences, dur, 0.10, 24))
    }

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

    /// Full studio 1080x1920 9:16 vertical clip renderer supporting:
    /// - 5 layouts (`Crop` / Auto-Track, `PadBlur`, `PadSolid`, `SplitTopFace`, `SplitTopScreen`)
    /// - Jump-Cut Silence Removal (`silencedetect` + synchronized subtitle/tracker remapping)
    /// - Word-level karaoke `.ASS` captions, 3s Hook Title Banner, and Closing Outro CTA
    /// - Studio Voice Cleanup (`highpass` + `afftdn` + `acompressor`) & BGM Auto-Ducking (`sidechaincompress`)
    /// - Safe-zone PNG Watermark & Thin Top Retention Progress Bar
    /// - 30/60fps & Hardware GPU encoding (`NVENC`/`QSV`/`AMF`) with automatic `libx264` fallback
    /// - Real-time FFmpeg `-progress pipe:1` streaming callbacks
    pub fn render_vertical_clip_with_progress<F>(
        &self,
        input_path: &Path,
        output_path: &Path,
        preset: &ClipPreset,
        subtitle_srt_path: Option<&Path>,
        explicit_words: Option<&[WordTimestamp]>,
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
            preset.end_sec - preset.start_sec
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
            if let Ok((segs, removed)) = self.detect_speech_segments(
                input_path,
                preset.start_sec,
                preset.end_sec,
                preset.silence_threshold_db,
                preset.silence_min_sec,
            ) {
                if removed >= 0.35 && !segs.is_empty() {
                    let rm = TimeRemapper::from_kept_segments(&segs);
                    if rm.output_duration() >= 1.0 {
                        kept_segments = segs;
                        silence_removed_sec = removed;
                        remapper_opt = Some(rm);
                    }
                }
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
            subtitle_srt_path.and_then(|p| std::fs::read_to_string(p).ok())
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
        let want_ass = (preset.burn_subtitles && raw_srt_opt.is_some() && preset.karaoke_subtitles)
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
                    preset.start_sec,
                    preset.end_sec,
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
        } else if let Some(ref raw_srt) = raw_srt_opt {
            let shifted = if is_montage {
                shift_srt_for_segments(raw_srt, &montage_pairs, montage_fade_sec)
            } else {
                shift_srt_with_remapper(
                    raw_srt,
                    preset.start_sec,
                    preset.end_sec,
                    remapper_opt.as_ref(),
                )
            };
            let final_srt = if shifted.trim().is_empty() {
                raw_srt.clone()
            } else {
                shifted
            };
            let tmp = kanalcast_temp_dir().join(format!("kanalcast_sub_{}.srt", Uuid::new_v4()));
            std::fs::write(&tmp, final_srt)?;
            _srt_guard = Some(TempFileGuard(tmp.clone()));
            Some((tmp, false))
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
                Some(kfs)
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
                let mut combined_kfs = Vec::new();
                for (seg_idx, &(s, e)) in montage_pairs.iter().enumerate() {
                    if let Ok(res) = analyze_subject_trajectory_with_options(
                        &self.ffmpeg_bin,
                        input_path,
                        s,
                        e,
                        &track_opts,
                    ) {
                        let base_t = layout[seg_idx].0;
                        for (kf_idx, mut kf) in res.keyframes.into_iter().enumerate() {
                            kf.time_sec += base_t;
                            if seg_idx > 0 && kf_idx == 0 {
                                kf.scene_cut = true;
                            }
                            combined_kfs.push(kf);
                        }
                    }
                }
                if combined_kfs.is_empty() {
                    None
                } else {
                    Some(combined_kfs)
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
                match analyze_subject_trajectory_with_options(
                    &self.ffmpeg_bin,
                    input_path,
                    preset.start_sec,
                    preset.end_sec,
                    &track_opts,
                ) {
                    Ok(res) if !res.keyframes.is_empty() => {
                        let kfs = if let Some(ref rm) = remapper_opt {
                            remap_keyframes(&res.keyframes, rm)
                        } else {
                            res.keyframes
                        };
                        Some(kfs)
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
            vec![(preset.start_sec, raw_duration)]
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
            &mut on_progress,
        );

        if let Err(err) = render_res {
            if chosen_encoder != "libx264" {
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
                    &mut on_progress,
                )?;
            } else {
                return Err(err);
            }
        }

        let thumb_path = output_path.with_extension("jpg");
        let thumb_ok = self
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
        on_progress: &mut F,
    ) -> Result<()>
    where
        F: FnMut(RenderProgressEvent),
    {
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

        let mut child = cmd.spawn().map_err(|e| {
            KanalCastError::Media(format!("Failed to execute FFmpeg clip render: {e}"))
        })?;

        let stderr_pipe = child.stderr.take();
        let stderr_handle = std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut pipe) = stderr_pipe {
                let _ = pipe.read_to_string(&mut s);
            }
            s
        });

        let mut last_pct: u8 = 12;
        let mut cur_speed = String::new();
        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(std::result::Result::ok) {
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

        let status = child.wait().map_err(|e| {
            KanalCastError::Media(format!("Failed waiting for FFmpeg clip render: {e}"))
        })?;
        let stderr = stderr_handle.join().unwrap_or_default();

        if !status.success() {
            return Err(KanalCastError::Media(format!(
                "FFmpeg clip render ({encoder}) failed:\n{}",
                tail_lines(&stderr, 20)
            )));
        }
        Ok(())
    }

    /// Runs the opt-in AI Vision / Active-Speaker tracker for live Studio preview.
    pub fn analyze_face_track(
        &self,
        video_path: &Path,
        start_sec: f64,
        end_sec: f64,
    ) -> Result<FaceTrackResult> {
        self.analyze_face_track_with_options(video_path, start_sec, end_sec, &TrackOptions::default())
    }

    pub fn analyze_face_track_with_options(
        &self,
        video_path: &Path,
        start_sec: f64,
        end_sec: f64,
        opts: &TrackOptions,
    ) -> Result<FaceTrackResult> {
        analyze_subject_trajectory_with_options(&self.ffmpeg_bin, video_path, start_sec, end_sec, opts)
    }

    pub fn extract_thumbnail(
        &self,
        video_path: &Path,
        output_jpg: &Path,
        timestamp_sec: f64,
    ) -> Result<String> {
        validate_local_video_path(video_path)?;
        reject_unsafe_media_path(output_jpg, "thumbnail output")?;
        if let Some(parent) = output_jpg.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Cap width at 1280px so thumbnails stay well under YouTube's 2 MB limit.
        let out = new_command(&self.ffmpeg_bin)
            .args([
                "-y",
                "-protocol_whitelist",
                "file",
                "-ss",
                &format!("{:.3}", timestamp_sec.max(0.0)),
                "-i",
            ])
            .arg(video_path)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "scale='min(1280,iw)':-2",
                "-q:v",
                "3",
            ])
            .arg(output_jpg)
            .output()
            .map_err(|e| KanalCastError::Media(format!("FFmpeg thumbnail extract failed: {e}")))?;

        if !out.status.success() {
            return Err(KanalCastError::Media(format!(
                "Thumbnail extraction failed: {}",
                tail_lines(&String::from_utf8_lossy(&out.stderr), 10)
            )));
        }
        Ok(output_jpg.to_string_lossy().into_owned())
    }

    /// Extracts a compact 16 kHz mono MP3 (~0.36 MB/min) for Whisper speech-to-SRT APIs.
    pub fn extract_audio_for_whisper(
        &self,
        video_path: &Path,
        output_mp3: &Path,
    ) -> Result<String> {
        validate_local_video_path(video_path)?;
        if let Some(parent) = output_mp3.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let out = new_command(&self.ffmpeg_bin)
            .args(["-y", "-protocol_whitelist", "file", "-i"])
            .arg(video_path)
            .args(["-vn", "-ac", "1", "-ar", "16000", "-b:a", "48k"])
            .arg(output_mp3)
            .output()
            .map_err(|e| KanalCastError::Media(format!("FFmpeg audio extract failed: {e}")))?;

        if !out.status.success() {
            return Err(KanalCastError::Media(format!(
                "Audio extraction failed: {}",
                tail_lines(&String::from_utf8_lossy(&out.stderr), 12)
            )));
        }
        Ok(output_mp3.to_string_lossy().into_owned())
    }

    /// Extracts a 16 kHz mono 16-bit PCM WAV file for local `whisper.cpp` offline transcription.
    pub fn extract_audio_wav_16k(
        &self,
        video_path: &Path,
        output_wav: &Path,
    ) -> Result<String> {
        validate_local_video_path(video_path)?;
        if let Some(parent) = output_wav.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let out = new_command(&self.ffmpeg_bin)
            .args(["-y", "-protocol_whitelist", "file", "-i"])
            .arg(video_path)
            .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
            .arg(output_wav)
            .output()
            .map_err(|e| KanalCastError::Media(format!("FFmpeg WAV extract failed: {e}")))?;

        if !out.status.success() {
            return Err(KanalCastError::Media(format!(
                "WAV audio extraction failed: {}",
                tail_lines(&String::from_utf8_lossy(&out.stderr), 12)
            )));
        }
        Ok(output_wav.to_string_lossy().into_owned())
    }
}

fn resolve_output_fps(requested: u32, src_fps: f64) -> u32 {
    match requested {
        60 => 60,
        0 => src_fps.round().clamp(24.0, 60.0) as u32,
        other if (24..=60).contains(&other) => other,
        _ => 30,
    }
}

/// Parses FFmpeg `silencedetect` stderr lines into `(silence_start, silence_end)` intervals.
pub fn parse_silencedetect_log(stderr: &str, total_dur: f64) -> Vec<(f64, f64)> {
    let mut intervals = Vec::new();
    let mut cur_start: Option<f64> = None;

    for line in stderr.lines() {
        if let Some(idx) = line.find("silence_start:") {
            let tail = line[(idx + "silence_start:".len())..].trim();
            if let Some(tok) = tail.split_whitespace().next() {
                if let Ok(v) = tok.parse::<f64>() {
                    if v.is_finite() {
                        cur_start = Some(v.clamp(0.0, total_dur));
                    }
                }
            }
        } else if let Some(idx) = line.find("silence_end:") {
            let tail = line[(idx + "silence_end:".len())..].trim();
            if let Some(tok) = tail.split_whitespace().next() {
                if let Ok(v) = tok.parse::<f64>() {
                    if v.is_finite() {
                        let s = cur_start.take().unwrap_or(0.0);
                        let e = v.clamp(s, total_dur);
                        if e > s + 0.05 {
                            intervals.push((s, e));
                        }
                    }
                }
            }
        }
    }

    if let Some(s) = cur_start {
        if total_dur > s + 0.05 {
            intervals.push((s, total_dur));
        }
    }
    intervals
}

/// Converts raw silent intervals into natural kept speech intervals with breath padding,
/// capping total concat segments to `max_segments` so FFmpeg filtergraphs stay crisp & fast.
pub fn build_kept_speech_segments(
    silences: &[(f64, f64)],
    total_dur: f64,
    pad_sec: f64,
    max_segments: usize,
) -> (Vec<(f64, f64)>, f64) {
    if silences.is_empty() || total_dur <= 1.0 {
        return (vec![(0.0, total_dur)], 0.0);
    }

    // Trim breath padding off each silence gap so cuts never clip consonant starts/ends.
    let mut cuts: Vec<(f64, f64)> = silences
        .iter()
        .filter_map(|&(s, e)| {
            let cs = if s <= 0.05 { 0.0 } else { (s + pad_sec).min(total_dur) };
            let ce = if e >= total_dur - 0.05 {
                total_dur
            } else {
                (e - pad_sec).max(0.0)
            };
            if ce - cs >= 0.25 {
                Some((cs, ce))
            } else {
                None
            }
        })
        .collect();

    if cuts.is_empty() {
        return (vec![(0.0, total_dur)], 0.0);
    }

    // If too many pauses exist, keep only the longest silence cuts so concat stays <= max_segments.
    let max_cuts = max_segments.saturating_sub(1).max(1);
    if cuts.len() > max_cuts {
        cuts.sort_by(|a, b| {
            (b.1 - b.0)
                .partial_cmp(&(a.1 - a.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        cuts.truncate(max_cuts);
    }
    cuts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    let mut kept = Vec::new();
    let mut cursor = 0.0_f64;
    for (cs, ce) in cuts {
        if cs > cursor + 0.12 {
            kept.push((cursor, cs));
        }
        cursor = cursor.max(ce);
    }
    if total_dur > cursor + 0.12 {
        kept.push((cursor, total_dur));
    }

    if kept.is_empty() {
        return (vec![(0.0, total_dur)], 0.0);
    }

    let kept_total: f64 = kept.iter().map(|(s, e)| e - s).sum();
    let removed = (total_dur - kept_total).max(0.0);
    (kept, removed)
}

/// Extracts top non-overlapping high-energy vocal peaks from 1-second RMS dB buckets.
pub fn extract_top_audio_peaks(
    windows_db: &[(f64, f64)],
    max_peaks: usize,
    min_spacing_sec: f64,
) -> Vec<AudioPeak> {
    if windows_db.is_empty() {
        return Vec::new();
    }
    let mut sorted_dbs: Vec<f64> = windows_db
        .iter()
        .map(|(_, db)| *db)
        .filter(|db| *db > -80.0)
        .collect();
    if sorted_dbs.is_empty() {
        return Vec::new();
    }
    sorted_dbs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pct = if sorted_dbs.len() <= 12 { 0.55 } else { 0.75 };
    let p_idx = ((sorted_dbs.len() as f64) * pct) as usize;
    let floor_db = sorted_dbs[p_idx.min(sorted_dbs.len() - 1)].max(-32.0);

    let mut candidates: Vec<(f64, f64)> = windows_db
        .iter()
        .copied()
        .filter(|(_, db)| *db >= floor_db)
        .collect();
    candidates.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let mut picked: Vec<AudioPeak> = Vec::new();
    for (t, db) in candidates {
        if picked.iter().any(|p| (p.time_sec - t).abs() < min_spacing_sec) {
            continue;
        }
        picked.push(AudioPeak {
            time_sec: t,
            rms_db: (db * 10.0).round() / 10.0,
        });
        if picked.len() >= max_peaks {
            break;
        }
    }
    picked.sort_by(|a, b| {
        a.time_sec
            .partial_cmp(&b.time_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    picked
}

/// Legacy signature preserved for backward compatibility and unit tests.
pub fn build_vertical_filter(
    preset: &ClipPreset,
    src_w: u32,
    src_h: u32,
    subtitle_srt: Option<&Path>,
) -> String {
    build_vertical_filter_advanced(
        preset,
        src_w,
        src_h,
        subtitle_srt.map(|p| (p, false)),
        None,
    )
}

pub fn build_vertical_filter_advanced(
    preset: &ClipPreset,
    src_w: u32,
    src_h: u32,
    subtitle: Option<(&Path, bool)>,
    tracked_keyframes: Option<&[FaceTrackKeyframe]>,
) -> String {
    let eff_dur = (preset.end_sec - preset.start_sec).max(0.5);
    let (graph, _) = build_full_filter_graph(
        preset,
        src_w,
        src_h,
        false,
        eff_dur,
        &[],
        subtitle,
        tracked_keyframes,
        None,
        None,
    );
    graph
}

/// Computes an integer crop rectangle `(crop_w, crop_h, crop_x, crop_y)` matching `target_aspect`
/// inside `src_w x src_h`, zoomed by `zoom` and panned by `x_off, y_off in [-1.0, 1.0]`.
fn compute_split_face_crop(
    src_w: u32,
    src_h: u32,
    target_w: u32,
    target_h: u32,
    zoom: f32,
    x_off: f32,
    y_off: f32,
) -> (u32, u32, u32, u32) {
    let z = (zoom.clamp(1.0, 3.2)) as f64;
    let target_ar = (target_w as f64) / (target_h.max(1) as f64);

    // Base largest rectangle inside src with aspect ratio `target_ar`, then shrink by `1 / z`.
    let base_h = (src_h as f64).min((src_w as f64) / target_ar);
    let base_w = base_h * target_ar;

    let mut cw = (base_w / z).round().clamp(32.0, src_w as f64) as u32;
    let mut ch = (base_h / z).round().clamp(32.0, src_h as f64) as u32;
    // Keep even pixel dimensions for YUV420p safety.
    cw = (cw & !1).max(32).min(src_w);
    ch = (ch & !1).max(32).min(src_h);

    let max_x = src_w.saturating_sub(cw) as f64;
    let max_y = src_h.saturating_sub(ch) as f64;
    let cx = ((max_x / 2.0) * (1.0 + x_off.clamp(-1.0, 1.0) as f64))
        .round()
        .clamp(0.0, max_x) as u32;
    let cy = ((max_y / 2.0) * (1.0 + y_off.clamp(-1.0, 1.0) as f64))
        .round()
        .clamp(0.0, max_y) as u32;

    (cw, ch, cx, cy)
}

/// Composes the full video + audio FFmpeg `-filter_complex` string cleanly with zero label collisions.
/// Returns `(filter_complex, has_output_audio)`.
#[allow(clippy::too_many_arguments)]
pub fn build_full_filter_graph(
    preset: &ClipPreset,
    src_w: u32,
    src_h: u32,
    has_source_audio: bool,
    effective_dur: f64,
    kept_segments: &[(f64, f64)],
    subtitle: Option<(&Path, bool)>,
    tracked_keyframes: Option<&[FaceTrackKeyframe]>,
    bgm_input_idx: Option<usize>,
    wm_input_idx: Option<usize>,
) -> (String, bool) {
    build_full_filter_graph_with_montage(
        preset,
        src_w,
        src_h,
        has_source_audio,
        effective_dur,
        kept_segments,
        &[],
        0.0,
        resolve_output_fps(preset.output_fps, 30.0),
        subtitle,
        tracked_keyframes,
        bgm_input_idx,
        wm_input_idx,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_full_filter_graph_with_montage(
    preset: &ClipPreset,
    src_w: u32,
    src_h: u32,
    has_source_audio: bool,
    effective_dur: f64,
    kept_segments: &[(f64, f64)],
    montage_segments: &[(f64, f64)],
    montage_fade_sec: f64,
    target_fps: u32,
    subtitle: Option<(&Path, bool)>,
    tracked_keyframes: Option<&[FaceTrackKeyframe]>,
    bgm_input_idx: Option<usize>,
    wm_input_idx: Option<usize>,
) -> (String, bool) {
    let mut parts: Vec<String> = Vec::new();
    let eff_dur = effective_dur.max(0.1);

    // 1. Optional Multi-Input Highlight Montage OR Jump-Cut Silence Removal -> `[v_src]` (and `[a_src]`)
    let (v_in, a_in_opt) = if montage_segments.len() >= 2 {
        let n = montage_segments.len();
        if montage_fade_sec > 0.01 {
            let (layout, _) = montage_output_layout(montage_segments, montage_fade_sec);
            for i in 0..n {
                parts.push(format!(
                    "[{i}:v]setpts=PTS-STARTPTS,fps={target_fps},format=yuv420p,setsar=1[mv{i}]"
                ));
                if has_source_audio {
                    parts.push(format!("[{i}:a]asetpts=PTS-STARTPTS[ma{i}]"));
                }
            }
            let mut cur_v = "[mv0]".to_string();
            let mut cur_a = "[ma0]".to_string();
            for (i, item) in layout.iter().enumerate().take(n).skip(1) {
                let offset = item.0.max(0.1);
                let out_v = if i + 1 == n {
                    "[v_src]".to_string()
                } else {
                    format!("[vx{i}]")
                };
                parts.push(format!(
                    "{cur_v}[mv{i}]xfade=transition=fade:duration={montage_fade_sec:.3}:offset={offset:.3}{out_v}"
                ));
                cur_v = out_v;
                if has_source_audio {
                    let out_a = if i + 1 == n {
                        "[a_src]".to_string()
                    } else {
                        format!("[ax{i}]")
                    };
                    parts.push(format!(
                        "{cur_a}[ma{i}]acrossfade=d={montage_fade_sec:.3}:c1=tri:c2=tri{out_a}"
                    ));
                    cur_a = out_a;
                }
            }
            ("[v_src]", if has_source_audio { Some("[a_src]") } else { None })
        } else {
            let mut concat_inputs = String::new();
            for i in 0..n {
                parts.push(format!("[{i}:v]setpts=PTS-STARTPTS,setsar=1[mv{i}]"));
                concat_inputs.push_str(&format!("[mv{i}]"));
                if has_source_audio {
                    parts.push(format!("[{i}:a]asetpts=PTS-STARTPTS[ma{i}]"));
                    concat_inputs.push_str(&format!("[ma{i}]"));
                }
            }
            if has_source_audio {
                parts.push(format!("{concat_inputs}concat=n={n}:v=1:a=1[v_src][a_src]"));
                ("[v_src]", Some("[a_src]"))
            } else {
                parts.push(format!("{concat_inputs}concat=n={n}:v=1:a=0[v_src]"));
                ("[v_src]", None)
            }
        }
    } else if !kept_segments.is_empty() {
        let n = kept_segments.len();
        let mut concat_inputs = String::new();
        for (idx, &(s, e)) in kept_segments.iter().enumerate() {
            parts.push(format!(
                "[0:v]trim=start={s:.3}:end={e:.3},setpts=PTS-STARTPTS[jv{idx}]"
            ));
            concat_inputs.push_str(&format!("[jv{idx}]"));
            if has_source_audio {
                parts.push(format!(
                    "[0:a]atrim=start={s:.3}:end={e:.3},asetpts=PTS-STARTPTS[ja{idx}]"
                ));
                concat_inputs.push_str(&format!("[ja{idx}]"));
            }
        }
        if has_source_audio {
            parts.push(format!("{concat_inputs}concat=n={n}:v=1:a=1[v_src][a_src]"));
            ("[v_src]", Some("[a_src]"))
        } else {
            parts.push(format!("{concat_inputs}concat=n={n}:v=1:a=0[v_src]"));
            ("[v_src]", None)
        }
    } else {
        ("[0:v]", if has_source_audio { Some("[0:a]") } else { None })
    };

    // 2. Vertical 9:16 Reframing -> `[vbase]`
    let offset = preset.crop_x_offset.clamp(-1.0, 1.0);
    if let Some(kfs) = tracked_keyframes.filter(|k| !k.is_empty()) {
        let target_crop_w = ((src_h as f64) * 9.0 / 16.0).round().max(16.0) as u32;
        let crop_w = target_crop_w.min(src_w);
        let x_expr = build_dynamic_crop_x_expr(kfs, src_w, crop_w);
        parts.push(format!(
            "{v_in}crop={crop_w}:{src_h}:'{x_expr}':0,scale=1080:1920:flags=lanczos,setsar=1[vbase]"
        ));
    } else {
        match preset.crop_mode {
            VerticalCropMode::Crop => {
                let target_crop_w = ((src_h as f64) * 9.0 / 16.0).round().max(16.0) as u32;
                let crop_w = target_crop_w.min(src_w);
                let max_pan = (src_w.saturating_sub(crop_w)) as f64 / 2.0;
                let crop_x = (((src_w.saturating_sub(crop_w)) as f64 / 2.0)
                    + (offset as f64 * max_pan))
                    .round()
                    .clamp(0.0, src_w.saturating_sub(crop_w) as f64)
                    as u32;
                parts.push(format!(
                    "{v_in}crop={crop_w}:{src_h}:{crop_x}:0,scale=1080:1920:flags=lanczos,setsar=1[vbase]"
                ));
            }
            VerticalCropMode::PadBlur => {
                parts.push(format!(
                    "{v_in}split=2[bg][fg];\
                     [bg]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,boxblur=28:2,eq=brightness=-0.18:saturation=0.85[bg2];\
                     [fg]scale=1080:-2:flags=lanczos[fg2];\
                     [bg2][fg2]overlay=(W-w)/2:(H-h)/2,setsar=1[vbase]"
                ));
            }
            VerticalCropMode::PadSolid => {
                parts.push(format!(
                    "{v_in}scale=1080:-2:flags=lanczos,pad=1080:1920:(ow-iw)/2:(oh-ih)/2:color=#101318,setsar=1[vbase]"
                ));
            }
            VerticalCropMode::SplitTopFace => {
                // Top 884px = zoomed facecam/speaker crop; Bottom 1036px = full 16:9 screen/gameplay.
                let (cw, ch, cx, cy) = compute_split_face_crop(
                    src_w,
                    src_h,
                    1080,
                    884,
                    preset.split_face_zoom,
                    preset.split_face_x_offset,
                    preset.split_face_y_offset,
                );
                parts.push(format!(
                    "{v_in}split=2[sf_top][sf_bot];\
                     [sf_top]crop={cw}:{ch}:{cx}:{cy},scale=1080:884:flags=lanczos,setsar=1[top_v];\
                     [sf_bot]scale=1080:1036:force_original_aspect_ratio=decrease:flags=lanczos,pad=1080:1036:(ow-iw)/2:(oh-ih)/2:color=#101318,setsar=1[bot_v];\
                     [top_v][bot_v]vstack=inputs=2,setsar=1[vbase]"
                ));
            }
            VerticalCropMode::SplitTopScreen => {
                // Top 960px = full 16:9 screen/slide; Bottom 960px = zoomed facecam/speaker crop.
                let (cw, ch, cx, cy) = compute_split_face_crop(
                    src_w,
                    src_h,
                    1080,
                    960,
                    preset.split_face_zoom,
                    preset.split_face_x_offset,
                    preset.split_face_y_offset,
                );
                parts.push(format!(
                    "{v_in}split=2[ss_top][ss_bot];\
                     [ss_top]scale=1080:960:force_original_aspect_ratio=decrease:flags=lanczos,pad=1080:960:(ow-iw)/2:(oh-ih)/2:color=#101318,setsar=1[top_v];\
                     [ss_bot]crop={cw}:{ch}:{cx}:{cy},scale=1080:960:flags=lanczos,setsar=1[bot_v];\
                     [top_v][bot_v]vstack=inputs=2,setsar=1[vbase]"
                ));
            }
        }
    }

    let mut cur_v = "[vbase]".to_string();

    // 3. Optional Safe-Zone Channel Watermark PNG/WEBP Overlay
    if let Some(wm_idx) = wm_input_idx {
        let opacity = preset.watermark_opacity.clamp(0.1, 1.0);
        let (ox, oy) = match preset.watermark_position.trim().to_ascii_lowercase().as_str() {
            "top_left" => ("44", "210"),
            "bottom_left" => ("44", "H-h-430"),
            _ => ("W-w-44", "210"),
        };
        parts.push(format!(
            "[{wm_idx}:v]scale=156:-1:flags=lanczos,format=rgba,colorchannelmixer=aa={opacity:.2}[wm_scaled];\
             {cur_v}[wm_scaled]overlay={ox}:{oy}[v_wm]"
        ));
        cur_v = "[v_wm]".to_string();
    }

    // 4. Optional Thin Top Retention Progress Bar (pure numeric expression, zero injection risk)
    if preset.show_progress_bar {
        parts.push(format!(
            "color=c=#5CA4F6:s=1080x8:d={eff_dur:.3}[pbar];\
             {cur_v}[pbar]overlay=x='-w+(t/{eff_dur:.3})*w':y=0:shortest=1[v_pb]"
        ));
        cur_v = "[v_pb]".to_string();
    }

    // 5. Optional `.ASS` (Karaoke / Word-Synced Subtitles + Hook Banner + Outro CTA) or `.SRT` -> `[vout]`
    if let Some((sub_path, is_ass)) = subtitle {
        let escaped = escape_ffmpeg_subtitle_path(sub_path);
        if is_ass {
            parts.push(format!("{cur_v}ass='{escaped}'[vout]"));
        } else {
            parts.push(format!(
                "{cur_v}subtitles='{escaped}':force_style='FontName=Segoe UI,FontSize=16,Bold=1,PrimaryColour=&H00F8F5F3,OutlineColour=&H00120E0C,BorderStyle=1,Outline=2,Shadow=0,Alignment=2,MarginL=80,MarginR=135,MarginV=420'[vout]"
            ));
        }
    } else {
        parts.push(format!("{cur_v}null[vout]"));
    }

    // 6. Audio DSP Chain: Voice Enhance + Optional BGM Sidechain Auto-Ducking + Loudnorm -> `[aout]`
    let lufs = preset.target_lufs.clamp(-20.0, -10.0);
    let has_output_audio = if let Some(a_in) = a_in_opt {
        let vox_chain = if preset.voice_enhance {
            format!(
                "{a_in}highpass=f=80,afftdn=nr=10:nf=-45,acompressor=threshold=-18dB:ratio=3:attack=5:release=60[a_vox]"
            )
        } else {
            format!("{a_in}anull[a_vox]")
        };
        parts.push(vox_chain);

        if let Some(bgm_idx) = bgm_input_idx {
            let bgm_vol = preset.bgm_volume.clamp(0.05, 0.80);
            parts.push(format!(
                "[a_vox]asplit=2[vox_mix][vox_sc];\
                 [{bgm_idx}:a]atrim=0:{eff_dur:.3},asetpts=PTS-STARTPTS,volume={bgm_vol:.2}[bg_base];\
                 [bg_base][vox_sc]sidechaincompress=threshold=0.03:ratio=7:attack=12:release=240[bg_ducked];\
                 [vox_mix][bg_ducked]amix=inputs=2:duration=first:dropout_transition=2:normalize=0,loudnorm=I={lufs:.1}:TP=-1.5:LRA=11[aout]"
            ));
        } else {
            parts.push(format!(
                "[a_vox]loudnorm=I={lufs:.1}:TP=-1.5:LRA=11[aout]"
            ));
        }
        true
    } else if let Some(bgm_idx) = bgm_input_idx {
        let bgm_vol = preset.bgm_volume.clamp(0.05, 0.80);
        parts.push(format!(
            "[{bgm_idx}:a]atrim=0:{eff_dur:.3},asetpts=PTS-STARTPTS,volume={bgm_vol:.2},loudnorm=I={lufs:.1}:TP=-1.5:LRA=11[aout]"
        ));
        true
    } else {
        false
    };

    (parts.join(";"), has_output_audio)
}

fn escape_ffmpeg_subtitle_path(path: &Path) -> String {
    let mut out = String::new();
    for ch in path.to_string_lossy().chars() {
        match ch {
            '\\' => out.push('/'),
            ':' => out.push_str("\\:"),
            '\'' => out.push_str("'\\\\\\''"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Validates a probed video against official platform delivery constraints.
/// Returns a list of human-readable warnings/errors; empty vec means fully compliant.
pub fn validate_for_platform(probe: &VideoProbe, platform: Platform) -> Vec<String> {
    validate_for_platform_with_short(probe, platform, false)
}

pub fn validate_for_platform_with_short(
    probe: &VideoProbe,
    platform: Platform,
    is_short: bool,
) -> Vec<String> {
    let mut issues = Vec::new();

    if probe.video_codec != "h264" && probe.video_codec != "hevc" {
        issues.push(format!(
            "Codec '{}' may be rejected or re-transcoded poorly; recommend H.264 (libx264).",
            probe.video_codec
        ));
    }

    match platform {
        Platform::Youtube => {
            if probe.size_bytes > 256 * 1024 * 1024 * 1024 {
                issues.push("Exceeds YouTube 256 GB max file size.".into());
            }
            if probe.duration_sec <= 0.0 {
                issues.push("Video duration is 0s.".into());
            }
            if is_short {
                if probe.width > probe.height {
                    issues.push(format!(
                        "YouTube Shorts requires vertical (9:16) or square (1:1) aspect ratio (got {}x{}). Render a 9:16 clip first.",
                        probe.width, probe.height
                    ));
                }
                if probe.duration_sec > 180.0 {
                    issues.push(format!(
                        "YouTube Shorts max duration is 3 minutes / 180s (got {:.1}s). Trim clip to <= 180s.",
                        probe.duration_sec
                    ));
                }
            }
        }
        Platform::Instagram => {
            if !probe.is_vertical() {
                issues.push(format!(
                    "Instagram Reels API strongly prefers 9:16 vertical video (got {}x{}). Use Auto-Clip 9:16.",
                    probe.width, probe.height
                ));
            }
            if probe.duration_sec < 3.0 || probe.duration_sec > 90.0 {
                issues.push(format!(
                    "Instagram Reels API target duration is 3-90s (got {:.1}s). Trim clip to <= 90s.",
                    probe.duration_sec
                ));
            }
            if probe.size_bytes > 1000 * 1024 * 1024 {
                issues.push("Instagram Reels max size is 1 GB.".into());
            }
        }
        Platform::Tiktok => {
            if probe.duration_sec < 3.0 || probe.duration_sec > 600.0 {
                issues.push(format!(
                    "TikTok Content Posting API supports 3s-600s videos (got {:.1}s).",
                    probe.duration_sec
                ));
            }
            if !probe.is_vertical() {
                issues.push(format!(
                    "TikTok performs far better in 9:16 vertical (got {}x{}).",
                    probe.width, probe.height
                ));
            }
        }
        Platform::Facebook => {
            if probe.duration_sec < 3.0 {
                issues.push("Facebook Reels/Videos require >= 3s duration.".into());
            }
        }
        Platform::Threads => {
            if probe.duration_sec > 300.0 {
                issues.push(format!(
                    "Threads API video max duration is 5 minutes / 300s (got {:.1}s). Trim clip or post text-only.",
                    probe.duration_sec
                ));
            }
            if probe.size_bytes > 1000 * 1024 * 1024 {
                issues.push("Threads API video max file size is 1 GB.".into());
            }
        }
    }

    issues
}

fn parse_fraction(raw: &str) -> f64 {
    if let Some((num, den)) = raw.split_once('/') {
        let n = num.parse::<f64>().unwrap_or(30.0);
        let d = den.parse::<f64>().unwrap_or(1.0);
        if d > 0.0 {
            n / d
        } else {
            30.0
        }
    } else {
        raw.parse::<f64>().unwrap_or(30.0)
    }
}

fn tail_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(count);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_crop_filter_is_deterministic() {
        let preset = ClipPreset {
            id: "c1".into(),
            label: "Hook".into(),
            start_sec: 0.0,
            end_sec: 35.0,
            crop_mode: VerticalCropMode::Crop,
            burn_subtitles: false,
            ..ClipPreset::default()
        };
        let f = build_vertical_filter(&preset, 1920, 1080, None);
        assert!(f.contains("crop=608:1080:656:0"));
        assert!(f.contains("scale=1080:1920"));
    }

    #[test]
    fn split_screen_and_dsp_filtergraph_builds_cleanly() {
        let preset = ClipPreset {
            crop_mode: VerticalCropMode::SplitTopFace,
            split_face_zoom: 1.8,
            split_face_x_offset: 0.6,
            split_face_y_offset: 0.5,
            show_progress_bar: true,
            voice_enhance: true,
            bgm_volume: 0.25,
            ..ClipPreset::default()
        };
        let (graph, has_audio) = build_full_filter_graph(
            &preset,
            1920,
            1080,
            true,
            12.0,
            &[(0.0, 4.0), (6.0, 14.0)],
            None,
            None,
            Some(1),
            Some(2),
        );
        assert!(has_audio);
        assert!(graph.contains("concat=n=2:v=1:a=1[v_src][a_src]"));
        assert!(graph.contains("vstack=inputs=2"));
        assert!(graph.contains("colorchannelmixer=aa=0.65"));
        assert!(graph.contains("color=c=#5CA4F6:s=1080x8"));
        assert!(graph.contains("highpass=f=80,afftdn="));
        assert!(graph.contains("sidechaincompress="));
        assert!(graph.contains("[aout]"));
    }

    #[test]
    fn silencedetect_parser_and_speech_segments_work() {
        let log = "\
[silencedetect @ 0x1] silence_start: 2.0\n\
[silencedetect @ 0x1] silence_end: 4.5 | silence_duration: 2.5\n\
[silencedetect @ 0x1] silence_start: 8.0\n\
[silencedetect @ 0x1] silence_end: 10.0 | silence_duration: 2.0\n";
        let silences = parse_silencedetect_log(log, 12.0);
        assert_eq!(silences.len(), 2);
        let (kept, removed) = build_kept_speech_segments(&silences, 12.0, 0.10, 24);
        assert_eq!(kept.len(), 3);
        assert!(removed > 3.8 && removed < 4.5);
    }

    #[test]
    fn audio_peak_extractor_spaces_and_ranks_peaks() {
        let windows = vec![
            (0.5, -38.0),
            (2.5, -36.0),
            (5.5, -14.0),
            (10.5, -15.0), // too close to 5.5
            (18.5, -35.0),
            (32.5, -11.5),
            (45.5, -37.0),
            (60.5, -12.0),
        ];
        let peaks = extract_top_audio_peaks(&windows, 5, 22.0);
        assert_eq!(peaks.len(), 3);
        assert!((peaks[0].time_sec - 5.5).abs() < 0.01);
        assert!((peaks[1].time_sec - 32.5).abs() < 0.01);
        assert!((peaks[2].time_sec - 60.5).abs() < 0.01);
    }

    #[test]
    fn instagram_validator_flags_landscape_and_long_video() {
        let probe = VideoProbe {
            path: "master.mp4".into(),
            width: 1920,
            height: 1080,
            duration_sec: 306.3,
            fps: 30.0,
            video_codec: "h264".into(),
            audio_codec: Some("aac".into()),
            size_bytes: 73_000_000,
            bitrate_kbps: 2000,
        };
        let issues = validate_for_platform(&probe, Platform::Instagram);
        assert_eq!(issues.len(), 2);
    }

    #[test]
    fn end_to_end_real_ffmpeg_studio_pro_render_pipeline() {
        let cfg = AppConfig::default();
        let media = MediaEngine::from_config(&cfg);
        if media.check_ffmpeg().is_err() {
            // Skip gracefully on environments without FFmpeg installed.
            return;
        }

        let work_dir = kanalcast_temp_dir().join(format!("kc_e2e_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&work_dir).unwrap();
        struct DirGuard(PathBuf);
        impl Drop for DirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _dir_guard = DirGuard(work_dir.clone());

        let src_video = work_dir.join("src_16x9.mp4");
        let bgm_mp3 = work_dir.join("bgm.mp3");
        let logo_png = work_dir.join("logo.png");
        let srt_path = work_dir.join("subtitles.srt");
        let out_split = work_dir.join("out_split_pro.mp4");
        let out_track = work_dir.join("out_track_pro.mp4");
        let out_split_screen = work_dir.join("out_split_screen.mp4");

        // 1. Synthesize 7-second 1280x720 video with speech-band tones [0..2.2s], dead silence [2.2..4.8s], loud climax [4.8..7.0s].
        let gen_vid = new_command(&cfg.ffmpeg_bin)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1280x720:rate=30:duration=7",
                "-f",
                "lavfi",
                "-i",
                "aevalsrc=if(between(t\\,2.2\\,4.8)\\,0\\,if(gte(t\\,5.0)\\,0.45*sin(2*PI*440*t)\\,0.18*sin(2*PI*330*t))):s=48000:d=7",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
            ])
            .arg(&src_video)
            .output()
            .expect("ffmpeg synthetic video");
        assert!(
            gen_vid.status.success(),
            "synthetic video failed: {}",
            String::from_utf8_lossy(&gen_vid.stderr)
        );

        // 2. Synthesize BGM audio + PNG watermark + SRT + word-level sidecar JSON.
        let gen_bgm = new_command(&cfg.ffmpeg_bin)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=220:sample_rate=48000:duration=3",
                "-c:a",
                "libmp3lame",
                "-b:a",
                "96k",
            ])
            .arg(&bgm_mp3)
            .output()
            .expect("ffmpeg bgm");
        assert!(gen_bgm.status.success());

        let gen_logo = new_command(&cfg.ffmpeg_bin)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=#5CA4F6:s=128x128:d=0.1",
                "-frames:v",
                "1",
            ])
            .arg(&logo_png)
            .output()
            .expect("ffmpeg logo");
        assert!(gen_logo.status.success());

        let srt_text = "\
1
00:00:00,200 --> 00:00:02,000
Halo kreator hebat

2
00:00:05,000 --> 00:00:06,800
Fitur pro jalan mulus
";
        std::fs::write(&srt_path, srt_text).unwrap();
        let words = vec![
            WordTimestamp { word: "Halo".into(), start_sec: 0.2, end_sec: 0.7 },
            WordTimestamp { word: "kreator".into(), start_sec: 0.8, end_sec: 1.3 },
            WordTimestamp { word: "hebat".into(), start_sec: 1.4, end_sec: 2.0 },
            WordTimestamp { word: "Fitur".into(), start_sec: 5.0, end_sec: 5.5 },
            WordTimestamp { word: "pro".into(), start_sec: 5.6, end_sec: 5.9 },
            WordTimestamp { word: "jalan".into(), start_sec: 6.0, end_sec: 6.3 },
            WordTimestamp { word: "mulus".into(), start_sec: 6.4, end_sec: 6.8 },
        ];
        crate::whisper::save_words_sidecar(&srt_path, &words).unwrap();

        // 3. Test Audio Peak Detector on real video.
        let peaks = media.detect_audio_peaks(&src_video).unwrap();
        assert!(!peaks.is_empty(), "expected audio peaks on loud tone segment");

        // 4. Test Kitchen-Sink Studio Pro Render (SplitTopFace + Silence Cut + Voice DSP + BGM Auto-Ducking
        //    + Watermark + Progress Bar + Word-Synced Cobalt Karaoke + Hook Banner + Outro CTA + 60fps + Auto GPU).
        let pro_preset = ClipPreset {
            id: "e2e-pro".into(),
            label: "E2E Pro Clip".into(),
            start_sec: 0.0,
            end_sec: 7.0,
            crop_mode: VerticalCropMode::SplitTopFace,
            burn_subtitles: true,
            karaoke_subtitles: true,
            subtitle_style: "cobalt".into(),
            subtitle_font: "Segoe UI".into(),
            subtitle_position: "bottom_safe".into(),
            subtitle_font_size: 58,
            subtitle_max_words: 3,
            hook_banner_text: Some("Hook 3 Detik Pertama!".into()),
            hook_banner_sec: 2.5,
            outro_cta_text: Some("Tonton video lengkapnya!".into()),
            show_progress_bar: true,
            watermark_path: Some(logo_png.to_string_lossy().into_owned()),
            watermark_opacity: 0.7,
            watermark_position: "top_right".into(),
            remove_silence: true,
            silence_threshold_db: -34.0,
            silence_min_sec: 0.6,
            voice_enhance: true,
            bgm_path: Some(bgm_mp3.to_string_lossy().into_owned()),
            bgm_volume: 0.25,
            split_face_zoom: 1.8,
            split_face_x_offset: 0.5,
            split_face_y_offset: 0.5,
            output_fps: 60,
            hw_encoder: "auto".into(),
            ..ClipPreset::default()
        };

        let mut progress_events = Vec::new();
        let res = media
            .render_vertical_clip_with_progress(
                &src_video,
                &out_split,
                &pro_preset,
                Some(&srt_path),
                None,
                |ev| progress_events.push(ev),
            )
            .expect("kitchen-sink studio pro render must succeed");

        assert_eq!(res.width, 1080);
        assert_eq!(res.height, 1920);
        assert!(res.size_bytes > 10_000);
        assert!(res.karaoke_burned);
        assert!(res.word_level_synced, "sidecar word timestamps should activate word_level_synced");
        assert!(res.voice_enhanced);
        assert!(res.bgm_mixed);
        assert!(
            res.silence_removed_sec >= 1.5,
            "expected >= 1.5s dead air cut, got {}",
            res.silence_removed_sec
        );
        assert!(
            res.duration_sec < 5.8,
            "expected trimmed output < 5.8s after silence cut, got {:.2}s",
            res.duration_sec
        );
        assert!(progress_events.iter().any(|p| p.percent == 100));

        // 5. Test Auto-Track Crop + Silence Cut + Hormozi Box style together.
        let track_preset = ClipPreset {
            id: "e2e-track".into(),
            label: "E2E Track Clip".into(),
            start_sec: 0.0,
            end_sec: 7.0,
            crop_mode: VerticalCropMode::Crop,
            auto_track_face: true,
            remove_silence: true,
            subtitle_style: "box".into(),
            subtitle_position: "middle".into(),
            output_fps: 30,
            hw_encoder: "cpu".into(),
            ..ClipPreset::default()
        };
        let res_track = media
            .render_vertical_clip(&src_video, &out_track, &track_preset, Some(&srt_path))
            .expect("auto-track + silence cut render must succeed");
        assert_eq!(res_track.width, 1080);
        assert_eq!(res_track.height, 1920);
        assert!(res_track.face_tracked);
        assert_eq!(res_track.encoder_used, "libx264");

        // 6. Test SplitTopScreen layout cleanly.
        let split_screen_preset = ClipPreset {
            id: "e2e-split-screen".into(),
            label: "E2E SplitTopScreen".into(),
            start_sec: 0.0,
            end_sec: 2.0,
            crop_mode: VerticalCropMode::SplitTopScreen,
            burn_subtitles: false,
            hw_encoder: "cpu".into(),
            ..ClipPreset::default()
        };
        let res_ss = media
            .render_vertical_clip(&src_video, &out_split_screen, &split_screen_preset, None)
            .expect("split_top_screen render must succeed");
        assert_eq!(res_ss.width, 1080);
        assert_eq!(res_ss.height, 1920);
    }

    #[test]
    fn end_to_end_real_ffmpeg_highlight_montage_render() {
        use crate::models::MontageSegment;
        let cfg = AppConfig::default();
        let media = MediaEngine::from_config(&cfg);
        if media.check_ffmpeg().is_err() {
            return;
        }

        let work_dir = kanalcast_temp_dir().join(format!("kc_montage_e2e_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&work_dir).unwrap();
        struct DirGuard(PathBuf);
        impl Drop for DirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = DirGuard(work_dir.clone());

        let src_video = work_dir.join("src_long.mp4");
        let srt_path = work_dir.join("sub.srt");
        let out_cut = work_dir.join("montage_cut.mp4");
        let out_xfade = work_dir.join("montage_xfade.mp4");

        // Create 12-second 16:9 test source with color bands + continuous 440Hz tone.
        let gen_src = Command::new(&media.ffmpeg_bin)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=30:duration=12",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=12",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&src_video)
            .output()
            .unwrap();
        assert!(gen_src.status.success());

        std::fs::write(
            &srt_path,
            "1\n00:00:08,500 --> 00:00:10,500\nHook klimaks pertama\n\n\
             2\n00:00:01,000 --> 00:00:03,000\nFakta awal pembuka\n\n\
             3\n00:00:05,000 --> 00:00:07,000\nPenjelasan inti akhir\n\n",
        )
        .unwrap();

        let segs = vec![
            MontageSegment {
                start_sec: 8.0,
                end_sec: 11.0,
                role: "Hook".into(),
                note: String::new(),
            },
            MontageSegment {
                start_sec: 0.5,
                end_sec: 3.5,
                role: "Inti".into(),
                note: String::new(),
            },
            MontageSegment {
                start_sec: 4.5,
                end_sec: 7.5,
                role: "Penutup".into(),
                note: String::new(),
            },
        ];

        let preset_cut = ClipPreset {
            id: "montage-cut".into(),
            label: "Montage Cut".into(),
            start_sec: 0.5,
            end_sec: 3.5,
            crop_mode: VerticalCropMode::PadBlur,
            burn_subtitles: true,
            karaoke_subtitles: true,
            hw_encoder: "cpu".into(),
            montage_segments: Some(segs.clone()),
            montage_transition: Some("cut".into()),
            ..ClipPreset::default()
        };
        let res_cut = media
            .render_vertical_clip(&src_video, &out_cut, &preset_cut, Some(&srt_path))
            .expect("montage cut render must succeed");
        assert_eq!(res_cut.width, 1080);
        assert_eq!(res_cut.height, 1920);
        assert!(
            res_cut.duration_sec >= 8.2 && res_cut.duration_sec <= 9.8,
            "expected ~9.0s montage cut output, got {:.2}s",
            res_cut.duration_sec
        );

        let preset_xfade = ClipPreset {
            id: "montage-xfade".into(),
            label: "Montage Xfade".into(),
            start_sec: 0.5,
            end_sec: 3.5,
            crop_mode: VerticalCropMode::Crop,
            auto_track_face: true,
            burn_subtitles: true,
            karaoke_subtitles: true,
            hw_encoder: "cpu".into(),
            montage_segments: Some(segs),
            montage_transition: Some("crossfade".into()),
            ..ClipPreset::default()
        };
        let res_xfade = media
            .render_vertical_clip(&src_video, &out_xfade, &preset_xfade, Some(&srt_path))
            .expect("montage crossfade + auto-track render must succeed");
        assert_eq!(res_xfade.width, 1080);
        assert_eq!(res_xfade.height, 1920);
        assert!(res_xfade.face_tracked);
        assert!(
            res_xfade.duration_sec >= 7.8 && res_xfade.duration_sec <= 9.2,
            "expected ~8.6s montage crossfade output, got {:.2}s",
            res_xfade.duration_sec
        );
    }
}
