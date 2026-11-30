use crate::captions::{shift_srt_for_clip, srt_to_karaoke_ass};
use crate::config::AppConfig;
use crate::error::{KanalCastError, Result};
use crate::http::kanalcast_temp_dir;
use crate::models::{
    ClipPreset, ClipResult, FaceTrackKeyframe, FaceTrackResult, Platform, VerticalCropMode,
    VideoProbe,
};
use crate::tracker::{analyze_subject_trajectory, build_dynamic_crop_x_expr};
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

pub(crate) fn validate_local_video_path(path: &Path) -> Result<()> {
    let s = path.to_string_lossy();
    if s.trim().is_empty() || s.trim_start().starts_with('-') {
        return Err(KanalCastError::Validation(
            "Invalid media input path.".into(),
        ));
    }
    if !path.is_file() {
        return Err(KanalCastError::Media(format!(
            "Video file does not exist: {}",
            path.display()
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

    /// Build a platform-compliant 1080x1920 9:16 vertical clip (Shorts, IG Reels, TikTok, FB Reels)
    /// using BT.709 H.264 High + AAC 48kHz normalized to target LUFS (default -14.0).
    pub fn render_vertical_clip(
        &self,
        input_path: &Path,
        output_path: &Path,
        preset: &ClipPreset,
        subtitle_srt_path: Option<&Path>,
    ) -> Result<ClipResult> {
        if !preset.start_sec.is_finite()
            || !preset.end_sec.is_finite()
            || preset.start_sec < 0.0
            || preset.end_sec <= preset.start_sec
        {
            return Err(KanalCastError::Validation(
                "Clip start_sec must be >= 0 and end_sec must be greater than start_sec.".into(),
            ));
        }

        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let probe = self.probe(input_path)?;
        if probe.width == 0 || probe.height == 0 {
            return Err(KanalCastError::Media(
                "Invalid video dimensions (width or height is 0).".into(),
            ));
        }

        // Shift subtitles strictly to clip-relative `[0..duration]` and generate stylized `.ass`
        // karaoke captions when enabled, copying into a clean ASCII temp path so paths can never
        // break or inject into FFmpeg `-filter_complex`.
        let mut _srt_guard: Option<TempFileGuard> = None;
        let mut karaoke_burned = false;
        let safe_sub_path: Option<(PathBuf, bool)> = if preset.burn_subtitles {
            if let Some(srt) = subtitle_srt_path {
                if let Ok(raw_srt) = std::fs::read_to_string(srt) {
                    if preset.karaoke_subtitles {
                        let ass_content = srt_to_karaoke_ass(
                            &raw_srt,
                            preset.start_sec,
                            preset.end_sec,
                            &preset.subtitle_style,
                        );
                        let tmp =
                            kanalcast_temp_dir().join(format!("kanalcast_sub_{}.ass", Uuid::new_v4()));
                        std::fs::write(&tmp, ass_content)?;
                        _srt_guard = Some(TempFileGuard(tmp.clone()));
                        karaoke_burned = true;
                        Some((tmp, true))
                    } else {
                        let shifted = shift_srt_for_clip(&raw_srt, preset.start_sec, preset.end_sec);
                        let final_srt = if shifted.trim().is_empty() {
                            raw_srt
                        } else {
                            shifted
                        };
                        let tmp =
                            kanalcast_temp_dir().join(format!("kanalcast_sub_{}.srt", Uuid::new_v4()));
                        std::fs::write(&tmp, final_srt)?;
                        _srt_guard = Some(TempFileGuard(tmp.clone()));
                        Some((tmp, false))
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        // Optional opt-in Face & Moving-Character Auto-Tracking trajectory analysis.
        let tracked_keyframes: Option<Vec<FaceTrackKeyframe>> = if preset.auto_track_face {
            match analyze_subject_trajectory(
                &self.ffmpeg_bin,
                input_path,
                preset.start_sec,
                preset.end_sec,
            ) {
                Ok(res) if !res.keyframes.is_empty() => Some(res.keyframes),
                _ => None,
            }
        } else {
            None
        };
        let face_tracked = tracked_keyframes.is_some();

        let duration = preset.end_sec - preset.start_sec;
        let filter_complex = build_vertical_filter_advanced(
            preset,
            probe.width,
            probe.height,
            safe_sub_path.as_ref().map(|(p, is_ass)| (p.as_path(), *is_ass)),
            tracked_keyframes.as_deref(),
        );

        let mut cmd = new_command(&self.ffmpeg_bin);
        cmd.args([
            "-y",
            "-protocol_whitelist",
            "file",
            "-ss",
            &format!("{:.3}", preset.start_sec),
            "-t",
            &format!("{:.3}", duration),
            "-i",
        ])
        .arg(input_path)
        .args(["-filter_complex", &filter_complex])
        .args(["-map", "[vout]", "-map", "0:a?"])
        .args([
            "-c:v",
            "libx264",
            "-crf",
            "16",
            "-preset",
            "medium",
            "-profile:v",
            "high",
            "-level:v",
            "4.2",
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
            "30",
            "-af",
            &format!(
                "loudnorm=I={:.1}:TP=-1.5:LRA=11",
                preset.target_lufs.clamp(-20.0, -10.0)
            ),
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-ar",
            "48000",
            "-movflags",
            "+faststart",
        ])
        .arg(output_path);

        let out = cmd.output().map_err(|e| {
            KanalCastError::Media(format!("Failed to execute FFmpeg clip render: {e}"))
        })?;

        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(KanalCastError::Media(format!(
                "FFmpeg clip render failed:\n{}",
                tail_lines(&stderr, 20)
            )));
        }

        let thumb_path = output_path.with_extension("jpg");
        let thumb_ok = self
            .extract_thumbnail(output_path, &thumb_path, (duration * 0.25).min(2.0))
            .is_ok();

        let out_probe = self.probe(output_path)?;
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
        })
    }

    /// Runs the opt-in pure-Rust Face & Moving-Character tracker for live Studio preview.
    pub fn analyze_face_track(
        &self,
        video_path: &Path,
        start_sec: f64,
        end_sec: f64,
    ) -> Result<FaceTrackResult> {
        analyze_subject_trajectory(&self.ffmpeg_bin, video_path, start_sec, end_sec)
    }

    pub fn extract_thumbnail(
        &self,
        video_path: &Path,
        output_jpg: &Path,
        timestamp_sec: f64,
    ) -> Result<String> {
        validate_local_video_path(video_path)?;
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
            .args(["-frames:v", "1", "-vf", "scale='min(1280,iw)':-2", "-q:v", "3"])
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
    let offset = preset.crop_x_offset.clamp(-1.0, 1.0);
    let base_chain = if let Some(kfs) = tracked_keyframes.filter(|k| !k.is_empty()) {
        let target_crop_w = ((src_h as f64) * 9.0 / 16.0).round().max(16.0) as u32;
        let crop_w = target_crop_w.min(src_w);
        let x_expr = build_dynamic_crop_x_expr(kfs, src_w, crop_w);
        format!(
            "[0:v]crop={crop_w}:{src_h}:'{x_expr}':0,scale=1080:1920:flags=lanczos,setsar=1[vbase]"
        )
    } else {
        match preset.crop_mode {
            VerticalCropMode::Crop => {
                // Compute exact 9:16 crop width from source height, centered with horizontal pan offset.
                let target_crop_w = ((src_h as f64) * 9.0 / 16.0).round().max(16.0) as u32;
                let crop_w = target_crop_w.min(src_w);
                let max_pan = (src_w.saturating_sub(crop_w)) as f64 / 2.0;
                let crop_x = (((src_w.saturating_sub(crop_w)) as f64 / 2.0)
                    + (offset as f64 * max_pan))
                    .round()
                    .clamp(0.0, src_w.saturating_sub(crop_w) as f64)
                    as u32;
                format!(
                    "[0:v]crop={crop_w}:{src_h}:{crop_x}:0,scale=1080:1920:flags=lanczos,setsar=1[vbase]"
                )
            }
            VerticalCropMode::PadBlur => {
                // Keep full 16:9 visual fidelity in the center over a darkened Gaussian-blurred backdrop.
                "[0:v]split=2[bg][fg];\
                 [bg]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,boxblur=28:2,eq=brightness=-0.18:saturation=0.85[bg2];\
                 [fg]scale=1080:-2:flags=lanczos[fg2];\
                 [bg2][fg2]overlay=(W-w)/2:(H-h)/2,setsar=1[vbase]"
                    .to_string()
            }
            VerticalCropMode::PadSolid => {
                // Preserve crisp 16:9 studio visuals over canonical #0B0F1E obsidian canvas.
                "[0:v]scale=1080:-2:flags=lanczos,pad=1080:1920:(ow-iw)/2:(oh-ih)/2:color=#0B0F1E,setsar=1[vbase]"
                    .to_string()
            }
        }
    };

    if preset.burn_subtitles {
        if let Some((sub_path, is_ass)) = subtitle {
            let escaped = escape_ffmpeg_subtitle_path(sub_path);
            if is_ass {
                return format!("{base_chain};[vbase]ass='{escaped}'[vout]");
            }
            // MarginV=340 keeps captions strictly above TikTok/Reels/Shorts bottom UI dead-zones.
            return format!(
                "{base_chain};[vbase]subtitles='{escaped}':force_style='FontName=Arial,FontSize=16,Bold=1,PrimaryColour=&H00DDEBF2,OutlineColour=&H001E0F0B,BorderStyle=1,Outline=2,Shadow=0,Alignment=2,MarginV=340'[vout]"
            );
        }
    }

    format!("{base_chain};[vbase]null[vout]")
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
            crop_x_offset: 0.0,
            burn_subtitles: false,
            target_lufs: -14.0,
            reason: "Opening hook".into(),
            auto_track_face: false,
            karaoke_subtitles: true,
            subtitle_style: "karaoke".into(),
            score: None,
        };
        let f = build_vertical_filter(&preset, 1920, 1080, None);
        assert!(f.contains("crop=608:1080:656:0"));
        assert!(f.contains("scale=1080:1920"));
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
}
