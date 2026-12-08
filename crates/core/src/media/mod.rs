mod filters;
mod qc;
mod render;
mod validation;

pub use filters::{
    build_full_filter_graph, build_full_filter_graph_with_montage, build_kept_speech_segments,
    build_vertical_filter, build_vertical_filter_advanced, extract_silence_spans_from_rms,
    extract_top_audio_peaks, parse_silencedetect_log,
};
pub use qc::{parse_auto_qc_stderr, parse_auto_qc_stderr_with_duration};
pub use validation::{validate_for_platform, validate_for_platform_with_short};

use filters::{parse_fraction, tail_lines};

use crate::config::AppConfig;
use crate::error::{KanalCastError, Result};
use crate::models::{AudioPeak, EncoderCapabilities, FaceTrackResult, VideoProbe};
use crate::process_guard::ChildKillGuard;
use crate::tracker::{analyze_subject_trajectory_with_options, TrackOptions};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

fn has_ntfs_ads_colon(trimmed: &str) -> bool {
    let bytes = trimmed.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b':' {
            let is_drive_letter = idx == 1
                && bytes[0].is_ascii_alphabetic()
                && matches!(bytes.get(2), Some(b'\\') | Some(b'/') | None);
            if !is_drive_letter {
                return true;
            }
        }
    }
    false
}

fn is_windows_reserved_device_name(path: &Path) -> bool {
    for comp in path.components() {
        let std::path::Component::Normal(part) = comp else {
            continue;
        };
        let raw = part.to_string_lossy();
        let trimmed = raw.trim_end_matches([' ', '.']);
        let stem = trimmed.split('.').next().unwrap_or(trimmed);
        let upper = stem.to_ascii_uppercase();
        if matches!(
            upper.as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        ) {
            return true;
        }
    }
    false
}

pub(super) fn reject_unsafe_media_path(path: &Path, label: &str) -> Result<()> {
    let s = path.to_string_lossy();
    let trimmed = s.trim();
    let normalized = trimmed.replace('/', "\\");
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || normalized.starts_with(r"\\")
        || has_ntfs_ads_colon(trimmed)
        || is_windows_reserved_device_name(path)
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(KanalCastError::Validation(format!(
            "Invalid {label} file path."
        )));
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if let Some(Component::Prefix(prefix)) = path.components().next() {
            if matches!(
                prefix.kind(),
                Prefix::UNC(_, _)
                    | Prefix::VerbatimUNC(_, _)
                    | Prefix::Verbatim(_)
                    | Prefix::DeviceNS(_)
            ) {
                return Err(KanalCastError::Validation(format!(
                    "Invalid {label} network or device path."
                )));
            }
        }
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
pub(super) fn new_command(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub(super) struct TempFileGuard(pub(super) PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Single-pass audio analysis result: top energy peaks and adaptive silence spans `(start_sec, end_sec)`.
pub type AudioEnvelope = (Vec<AudioPeak>, Vec<(f64, f64)>);

#[derive(Clone, PartialEq, Eq, Hash)]
struct BinaryCacheKey {
    bin: String,
    size_bytes: u64,
    modified: Option<SystemTime>,
}

fn binary_cache_key(bin: &str) -> BinaryCacheKey {
    let meta = std::fs::metadata(bin).ok();
    BinaryCacheKey {
        bin: bin.to_string(),
        size_bytes: meta.as_ref().map(|m| m.len()).unwrap_or(0),
        modified: meta.and_then(|m| m.modified().ok()),
    }
}

static ENCODER_CACHE: OnceLock<Mutex<HashMap<BinaryCacheKey, EncoderCapabilities>>> =
    OnceLock::new();
static FFMPEG_VERSION_CACHE: OnceLock<Mutex<HashMap<BinaryCacheKey, String>>> = OnceLock::new();

#[derive(Clone, PartialEq, Eq)]
struct ProbeCacheKey {
    ffprobe_bin: String,
    path: PathBuf,
    size_bytes: u64,
    modified: Option<SystemTime>,
}

const MAX_PROBE_CACHE_ENTRIES: usize = 16;

fn probe_cache() -> &'static Mutex<VecDeque<(ProbeCacheKey, VideoProbe)>> {
    static CACHE: OnceLock<Mutex<VecDeque<(ProbeCacheKey, VideoProbe)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_PROBE_CACHE_ENTRIES)))
}

pub struct MediaEngine {
    pub(super) ffmpeg_bin: String,
    pub(super) ffprobe_bin: String,
}

impl MediaEngine {
    pub fn from_config(cfg: &AppConfig) -> Self {
        Self {
            ffmpeg_bin: cfg.ffmpeg_bin.clone(),
            ffprobe_bin: cfg.ffprobe_bin.clone(),
        }
    }

    pub fn check_ffmpeg(&self) -> Result<String> {
        let key = binary_cache_key(&self.ffmpeg_bin);
        let cache = FFMPEG_VERSION_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some(hit) = guard.get(&key) {
                return Ok(hit.clone());
            }
        }
        let mut cmd = new_command(&self.ffmpeg_bin);
        cmd.arg("-version");
        let out = crate::process_guard::run_command_bounded_output(
            &mut cmd,
            Duration::from_secs(10),
            64 * 1024,
            64 * 1024,
            None,
        )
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
        if let Ok(mut guard) = cache.lock() {
            if guard.len() >= 16 {
                guard.clear();
            }
            guard.insert(key, first_line.clone());
        }
        Ok(first_line)
    }

    /// Probes which GPU hardware H.264 encoders (`nvenc`, `qsv`, `amf`) actually initialize on
    /// this machine by running a tiny 50 ms smoke test, cached per FFmpeg binary path + metadata.
    pub fn detect_encoders(&self) -> EncoderCapabilities {
        let key = binary_cache_key(&self.ffmpeg_bin);
        let cache = ENCODER_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some(hit) = guard.get(&key) {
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
            if guard.len() >= 16 {
                guard.clear();
            }
            guard.insert(key, caps.clone());
        }
        caps
    }

    fn smoke_test_encoder(&self, codec: &str) -> bool {
        let Ok(spawned) = new_command(&self.ffmpeg_bin)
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
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        let guard = ChildKillGuard::new(spawned);
        guard
            .wait_with_timeout(Duration::from_secs(5))
            .ok()
            .flatten()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    pub fn probe(&self, video_path: &Path) -> Result<VideoProbe> {
        validate_local_video_path(video_path)?;

        let meta = std::fs::metadata(video_path)?;
        let size_bytes = meta.len();
        let cache_key = ProbeCacheKey {
            ffprobe_bin: self.ffprobe_bin.clone(),
            path: std::fs::canonicalize(video_path).unwrap_or_else(|_| video_path.to_path_buf()),
            size_bytes,
            modified: meta.modified().ok(),
        };
        if let Ok(mut guard) = probe_cache().lock() {
            if let Some(pos) = guard.iter().position(|(k, _)| *k == cache_key) {
                if let Some(entry) = guard.remove(pos) {
                    let mut hit = entry.1.clone();
                    hit.path = video_path.to_string_lossy().into_owned();
                    guard.push_back(entry);
                    return Ok(hit);
                }
            }
        }

        let mut cmd = new_command(&self.ffprobe_bin);
        cmd.args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(video_path);
        let output = crate::process_guard::run_command_bounded_output(
            &mut cmd,
            Duration::from_secs(30),
            2 * 1024 * 1024,
            256 * 1024,
            None,
        )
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

        let raw_width = vstream["width"].as_u64().unwrap_or(0) as u32;
        let raw_height = vstream["height"].as_u64().unwrap_or(0) as u32;
        let rotation = vstream["tags"]["rotate"]
            .as_str()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .or_else(|| {
                vstream["side_data_list"]
                    .as_array()
                    .and_then(|arr| arr.iter().find_map(|item| item["rotation"].as_i64()))
            })
            .unwrap_or(0);
        let (width, height) = if rotation.abs() % 180 == 90 {
            (raw_height, raw_width)
        } else {
            (raw_width, raw_height)
        };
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

        let probe = VideoProbe {
            path: video_path.to_string_lossy().into_owned(),
            width,
            height,
            duration_sec,
            fps,
            video_codec,
            audio_codec,
            size_bytes,
            bitrate_kbps,
        };
        if let Ok(mut guard) = probe_cache().lock() {
            guard.retain(|(k, _)| *k != cache_key);
            while guard.len() >= MAX_PROBE_CACHE_ENTRIES {
                guard.pop_front();
            }
            guard.push_back((cache_key, probe.clone()));
        }
        Ok(probe)
    }

    /// Scans audio energy across a video in 50 ms mono PCM chunks (4 kHz 16-bit) and returns both
    /// 1-second vocal energy peaks and adaptive acoustic pause spans `(start_sec, end_sec)` in one pass.
    pub fn analyze_audio_envelope(&self, video_path: &Path) -> Result<AudioEnvelope> {
        validate_local_video_path(video_path)?;
        let mut child = ChildKillGuard::new(
            new_command(&self.ffmpeg_bin)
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
                .map_err(|e| {
                    KanalCastError::Media(format!("Audio envelope scan failed to start: {e}"))
                })?,
        );

        let Some(stdout) = child.as_mut().and_then(|c| c.stdout.take()) else {
            child.kill_and_wait();
            return Ok((Vec::new(), Vec::new()));
        };

        let mut reader = BufReader::new(stdout);
        // 50 ms of 4000 Hz 16-bit mono PCM = 200 samples = 400 bytes.
        let mut buf = vec![0u8; 400];
        let mut frame_dbs: Vec<f64> = Vec::new();
        let mut windows_db: Vec<(f64, f64)> = Vec::new();
        let mut sec_idx = 0usize;
        let mut sec_frames = 0usize;
        let mut sec_sum_sq = 0.0_f64;
        let mut sec_samples = 0usize;

        let rms_to_db = |sum_sq: f64, count: usize| -> f64 {
            let rms = (sum_sq / count.max(1) as f64).sqrt();
            if rms > 1e-6 {
                20.0 * rms.log10()
            } else {
                -96.0
            }
        };

        // Cap at 2 hours * 20 frames/sec = 144_000 frames (~1.1 MiB) so malformed streams cannot OOM.
        const MAX_ENVELOPE_FRAMES: usize = 144_000;
        while frame_dbs.len() < MAX_ENVELOPE_FRAMES {
            let mut filled = 0usize;
            while filled < buf.len() {
                match reader.read(&mut buf[filled..]) {
                    Ok(0) => break,
                    Ok(n) => filled += n,
                    Err(_) => break,
                }
            }
            if filled < 40 {
                break;
            }
            let sample_count = filled / 2;
            let mut frame_sum_sq = 0.0_f64;
            for chunk in buf[..(sample_count * 2)].as_chunks::<2>().0 {
                let s = i16::from_le_bytes(*chunk) as f64 / 32768.0;
                frame_sum_sq += s * s;
            }
            frame_dbs.push(rms_to_db(frame_sum_sq, sample_count));
            sec_sum_sq += frame_sum_sq;
            sec_samples += sample_count;
            sec_frames += 1;

            if sec_frames == 20 {
                windows_db.push((sec_idx as f64 + 0.5, rms_to_db(sec_sum_sq, sec_samples)));
                sec_idx += 1;
                sec_frames = 0;
                sec_sum_sq = 0.0;
                sec_samples = 0;
            }
        }
        if sec_samples >= 200 {
            windows_db.push((sec_idx as f64 + 0.5, rms_to_db(sec_sum_sq, sec_samples)));
        }
        // Drop pipe reader before waiting so FFmpeg cannot deadlock on a full stdout buffer.
        drop(reader);
        let _ = child.wait();

        let peaks = extract_top_audio_peaks(&windows_db, 10, 22.0);
        let silences = extract_silence_spans_from_rms(&frame_dbs, 0.05, 0.15);
        Ok((peaks, silences))
    }

    /// Scans audio energy across a video in 1-second RMS windows via 4 kHz mono PCM streaming
    /// and returns top vocal energy / laughter / climax peaks spaced at least 22 seconds apart.
    pub fn detect_audio_peaks(&self, video_path: &Path) -> Result<Vec<AudioPeak>> {
        self.analyze_audio_envelope(video_path)
            .map(|(peaks, _)| peaks)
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
        self.detect_speech_segments_with_cancel(
            video_path,
            start_sec,
            end_sec,
            threshold_db,
            min_silence_sec,
            None,
        )
    }

    pub fn detect_speech_segments_with_cancel(
        &self,
        video_path: &Path,
        start_sec: f64,
        end_sec: f64,
        threshold_db: f32,
        min_silence_sec: f32,
        cancel_flag: Option<&AtomicBool>,
    ) -> Result<(Vec<(f64, f64)>, f64)> {
        if cancel_flag.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
            return Err(KanalCastError::Validation("Render cancelled by user.".into()));
        }
        validate_local_video_path(video_path)?;
        let dur = (end_sec - start_sec).max(0.1);
        let db = threshold_db.clamp(-55.0, -18.0);
        let min_d = min_silence_sec.clamp(0.25, 2.5);

        let mut child = ChildKillGuard::new(
            new_command(&self.ffmpeg_bin)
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
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| KanalCastError::Media(format!("FFmpeg silencedetect failed: {e}")))?,
        );

        let mut silence_lines = String::new();
        const MAX_SILENCE_LOG_BYTES: usize = 256 * 1024;
        if let Some(stderr) = child.as_mut().and_then(|c| c.stderr.take()) {
            for line in BufReader::new(stderr).lines().map_while(std::result::Result::ok) {
                if cancel_flag.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
                    child.kill_and_wait();
                    return Err(KanalCastError::Validation("Render cancelled by user.".into()));
                }
                if (line.contains("silence_start:") || line.contains("silence_end:"))
                    && silence_lines.len() + line.len() < MAX_SILENCE_LOG_BYTES
                {
                    silence_lines.push_str(&line);
                    silence_lines.push('\n');
                }
            }
        }
        let _ = child.wait();
        let silences = parse_silencedetect_log(&silence_lines, dur);
        Ok(build_kept_speech_segments(&silences, dur, 0.10, 24))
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
        let mut cmd = new_command(&self.ffmpeg_bin);
        cmd.args([
            "-y",
            "-v",
            "error",
            "-nostats",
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
        .arg(output_jpg);
        let out = crate::process_guard::run_command_bounded_output(
            &mut cmd,
            Duration::from_secs(60),
            16 * 1024,
            256 * 1024,
            None,
        )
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
        let mut cmd = new_command(&self.ffmpeg_bin);
        cmd.args([
            "-y",
            "-v",
            "error",
            "-nostats",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(video_path)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-b:a", "48k"])
        .arg(output_mp3);
        let out = crate::process_guard::run_command_bounded_output(
            &mut cmd,
            Duration::from_secs(600),
            16 * 1024,
            256 * 1024,
            None,
        )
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
        let mut cmd = new_command(&self.ffmpeg_bin);
        cmd.args([
            "-y",
            "-v",
            "error",
            "-nostats",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(video_path)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(output_wav);
        let out = crate::process_guard::run_command_bounded_output(
            &mut cmd,
            Duration::from_secs(600),
            16 * 1024,
            256 * 1024,
            None,
        )
        .map_err(|e| KanalCastError::Media(format!("FFmpeg WAV extract failed: {e}")))?;

        if !out.status.success() {
            return Err(KanalCastError::Media(format!(
                "WAV audio extraction failed: {}",
                tail_lines(&String::from_utf8_lossy(&out.stderr), 12)
            )));
        }
        Ok(output_wav.to_string_lossy().into_owned())
    }

    /// Splits a large MP3 into fixed-duration copy-muxed segments (`{prefix}_000.mp3`, ...) for
    /// online Whisper APIs with a 25 MB upload limit.
    pub fn split_audio_segments(
        &self,
        input_mp3: &Path,
        segment_sec: u32,
        out_dir: &Path,
        prefix: &str,
    ) -> Result<Vec<PathBuf>> {
        validate_local_video_path(input_mp3)?;
        std::fs::create_dir_all(out_dir)?;
        let pattern = out_dir.join(format!("{prefix}_%03d.mp3"));
        let seg_str = segment_sec.max(60).to_string();
        let mut cmd = new_command(&self.ffmpeg_bin);
        cmd.args([
            "-y",
            "-v",
            "error",
            "-nostats",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(input_mp3)
        .args([
            "-f",
            "segment",
            "-segment_time",
            &seg_str,
            "-c",
            "copy",
            "-reset_timestamps",
            "1",
        ])
        .arg(&pattern);
        let out = crate::process_guard::run_command_bounded_output(
            &mut cmd,
            Duration::from_secs(300),
            16 * 1024,
            256 * 1024,
            None,
        );

        let out = match out {
            Ok(o) => o,
            Err(e) => {
                for idx in 0..1000usize {
                    let candidate = out_dir.join(format!("{prefix}_{idx:03}.mp3"));
                    if candidate.is_file() {
                        let _ = std::fs::remove_file(&candidate);
                    } else {
                        break;
                    }
                }
                return Err(KanalCastError::Media(format!(
                    "FFmpeg audio split failed: {e}"
                )));
            }
        };

        if !out.status.success() {
            for idx in 0..1000usize {
                let candidate = out_dir.join(format!("{prefix}_{idx:03}.mp3"));
                if candidate.is_file() {
                    let _ = std::fs::remove_file(&candidate);
                } else {
                    break;
                }
            }
            return Err(KanalCastError::Media(format!(
                "Audio splitting failed: {}",
                tail_lines(&String::from_utf8_lossy(&out.stderr), 10)
            )));
        }

        let mut chunks = Vec::new();
        for idx in 0..1000usize {
            let candidate = out_dir.join(format!("{prefix}_{idx:03}.mp3"));
            if candidate.is_file() {
                chunks.push(candidate);
            } else {
                break;
            }
        }
        if chunks.is_empty() {
            return Err(KanalCastError::Media(
                "FFmpeg audio segmentation produced zero output files.".into(),
            ));
        }
        Ok(chunks)
    }

    /// Probes the duration (in seconds) of an audio-only file without requiring a video stream.
    pub fn probe_audio_duration(&self, audio_path: &Path) -> Result<f64> {
        validate_local_video_path(audio_path)?;
        let mut cmd = new_command(&self.ffprobe_bin);
        cmd.args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(audio_path);
        let out = crate::process_guard::run_command_bounded_output(
            &mut cmd,
            Duration::from_secs(30),
            64 * 1024,
            128 * 1024,
            None,
        )
        .map_err(|e| KanalCastError::Media(format!("ffprobe audio failed: {e}")))?;
        if !out.status.success() {
            return Err(KanalCastError::Media(format!(
                "ffprobe audio failed: {}",
                tail_lines(&String::from_utf8_lossy(&out.stderr), 6)
            )));
        }
        let dur: f64 = String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse()
            .map_err(|_| KanalCastError::Media("Invalid audio duration from ffprobe.".into()))?;
        if !dur.is_finite() || dur <= 0.0 {
            return Err(KanalCastError::Media("Audio duration was zero or non-finite.".into()));
        }
        Ok(dur)
    }
}

#[cfg(test)]
mod tests;
