use super::{new_command, validate_local_video_path, MediaEngine};
use crate::error::{KanalCastError, Result};
use crate::models::{AutoQcReport, AutoQcSpan, PreflightStatus};
use crate::process_guard::ChildKillGuard;
use regex::Regex;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

fn black_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"black_start:([0-9.]+)\s+black_end:([0-9.]+)\s+black_duration:([0-9.]+)")
            .expect("valid blackdetect regex")
    })
}

fn freeze_start_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"freeze_start:\s*([0-9.]+)").expect("valid freeze_start regex")
    })
}

fn freeze_dur_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"freeze_duration:\s*([0-9.]+)").expect("valid freeze_duration regex")
    })
}

fn freeze_end_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"freeze_end:\s*([0-9.]+)").expect("valid freeze_end regex")
    })
}

fn mean_vol_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"mean_volume:\s*(-?[0-9.]+)\s*dB").expect("valid mean_volume regex")
    })
}

fn max_vol_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"max_volume:\s*(-?[0-9.]+)\s*dB").expect("valid max_volume regex")
    })
}

/// Deterministic parser for FFmpeg `blackdetect`, `freezedetect`, and `volumedetect` stderr output.
pub fn parse_auto_qc_stderr(video_path: &str, stderr: &str) -> AutoQcReport {
    parse_auto_qc_stderr_with_duration(video_path, stderr, None)
}

/// Deterministic Auto-QC parser with optional probed duration so freezes that continue until EOF
/// (where FFmpeg emits `freeze_start:` without a closing `freeze_end:`) are still recorded.
pub fn parse_auto_qc_stderr_with_duration(
    video_path: &str,
    stderr: &str,
    total_duration_sec: Option<f64>,
) -> AutoQcReport {
    let mut black_segments = Vec::new();
    let mut freeze_segments = Vec::new();
    let mut mean_volume_db: Option<f64> = None;
    let mut max_volume_db: Option<f64> = None;
    let mut pending_freeze_start: Option<f64> = None;
    let mut pending_freeze_dur: Option<f64> = None;

    for line in stderr.lines() {
        if let Some(caps) = black_re().captures(line) {
            if let (Ok(s), Ok(e), Ok(d)) = (
                caps[1].parse::<f64>(),
                caps[2].parse::<f64>(),
                caps[3].parse::<f64>(),
            ) {
                if black_segments.len() < 64 {
                    black_segments.push(AutoQcSpan {
                        start_sec: s,
                        end_sec: e,
                        duration_sec: d,
                    });
                }
            }
        }
        if let Some(caps) = freeze_start_re().captures(line) {
            pending_freeze_start = caps[1].parse::<f64>().ok();
            pending_freeze_dur = None;
        }
        if let Some(caps) = freeze_dur_re().captures(line) {
            pending_freeze_dur = caps[1].parse::<f64>().ok();
        }
        if let Some(caps) = freeze_end_re().captures(line) {
            if let Ok(end) = caps[1].parse::<f64>() {
                let start = pending_freeze_start
                    .unwrap_or_else(|| (end - pending_freeze_dur.unwrap_or(0.0)).max(0.0));
                let dur = pending_freeze_dur.unwrap_or_else(|| (end - start).max(0.0));
                if freeze_segments.len() < 64 {
                    freeze_segments.push(AutoQcSpan {
                        start_sec: start,
                        end_sec: end,
                        duration_sec: dur,
                    });
                }
                pending_freeze_start = None;
                pending_freeze_dur = None;
            }
        }
        if let Some(caps) = mean_vol_re().captures(line) {
            if let Ok(val) = caps[1].parse::<f64>() {
                mean_volume_db = Some(val);
            }
        }
        if let Some(caps) = max_vol_re().captures(line) {
            if let Ok(val) = caps[1].parse::<f64>() {
                max_volume_db = Some(val);
            }
        }
    }

    // Flush trailing freeze that ran until EOF without an explicit `freeze_end:`.
    if let Some(start) = pending_freeze_start {
        if freeze_segments.len() < 64 {
            let end = total_duration_sec
                .filter(|&d| d.is_finite() && d > start)
                .unwrap_or_else(|| start + pending_freeze_dur.unwrap_or(1.5).max(1.5));
            let dur = pending_freeze_dur
                .filter(|&d| d.is_finite() && d > 0.0)
                .unwrap_or_else(|| (end - start).max(1.5));
            freeze_segments.push(AutoQcSpan {
                start_sec: start,
                end_sec: end,
                duration_sec: dur,
            });
        }
    }

    let clipping_risk = max_volume_db.map(|v| v >= -0.3).unwrap_or(false);
    let too_quiet = mean_volume_db.map(|v| v <= -28.0).unwrap_or(false);

    let mut issues = Vec::new();
    let max_black = black_segments
        .iter()
        .map(|b| b.duration_sec)
        .fold(0.0_f64, f64::max);
    let total_black: f64 = black_segments.iter().map(|b| b.duration_sec).sum();
    let max_freeze = freeze_segments
        .iter()
        .map(|f| f.duration_sec)
        .fold(0.0_f64, f64::max);

    if !black_segments.is_empty() {
        issues.push(format!(
            "Detected {} black-frame span(s) (longest {:.1}s, total {:.1}s).",
            black_segments.len(),
            max_black,
            total_black
        ));
    }
    if !freeze_segments.is_empty() {
        issues.push(format!(
            "Detected {} frozen-frame span(s) (longest {:.1}s).",
            freeze_segments.len(),
            max_freeze
        ));
    }
    if clipping_risk {
        issues.push(format!(
            "Audio peak hits {:.1} dB (clipping/distortion risk; target <= -1.0 dB).",
            max_volume_db.unwrap_or(0.0)
        ));
    }
    if too_quiet {
        issues.push(format!(
            "Average loudness is very quiet ({:.1} dB; target around -14 to -18 dB).",
            mean_volume_db.unwrap_or(-30.0)
        ));
    }

    let status = if max_black >= 5.0 || total_black >= 10.0 || max_freeze >= 5.0 {
        PreflightStatus::Blocked
    } else if !issues.is_empty() {
        PreflightStatus::NeedsAttention
    } else {
        PreflightStatus::Ready
    };

    AutoQcReport {
        video_path: video_path.to_string(),
        status,
        mean_volume_db,
        max_volume_db,
        clipping_risk,
        too_quiet,
        black_segments,
        freeze_segments,
        issues,
    }
}

impl MediaEngine {
    /// Runs a single-pass deterministic FFmpeg Auto-QC scan (`blackdetect`, `freezedetect`,
    /// `volumedetect`) using bounded stderr buffering and RAII child process cleanup.
    pub fn run_video_auto_qc(
        &self,
        video_path: &Path,
        cancel_flag: Option<&AtomicBool>,
    ) -> Result<AutoQcReport> {
        if cancel_flag.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
            return Err(KanalCastError::Validation("Auto-QC cancelled by user.".into()));
        }
        validate_local_video_path(video_path)?;
        let probed_duration = self
            .probe(video_path)
            .ok()
            .map(|p| p.duration_sec)
            .filter(|&d| d.is_finite() && d > 0.0);

        let child = ChildKillGuard::new(
            new_command(&self.ffmpeg_bin)
                .args([
                    "-hide_banner",
                    "-nostdin",
                    "-nostats",
                    "-protocol_whitelist",
                    "file",
                    "-i",
                ])
                .arg(video_path)
                .args([
                    "-vf",
                    "blackdetect=d=0.5:pix_th=0.10,freezedetect=n=-60dB:d=1.5",
                    "-af",
                    "volumedetect",
                    "-f",
                    "null",
                    "-",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| KanalCastError::Media(format!("Failed to start FFmpeg Auto-QC: {e}")))?,
        );

        let mut child = child;
        let stderr = child.as_mut().and_then(|c| c.stderr.take()).ok_or_else(|| {
            child.kill_and_wait();
            KanalCastError::Media("FFmpeg Auto-QC stderr pipe was unavailable.".into())
        })?;

        // Drain stderr on a dedicated bounded reader thread so cancellation and timeout polling
        // stay responsive even when FFmpeg produces zero stderr output on clean videos.
        let reader_handle = std::thread::spawn(move || {
            const MAX_LINE_BYTES: usize = 8 * 1024;
            let mut reader = BufReader::new(stderr);
            let mut relevant_lines: Vec<String> = Vec::new();
            let mut volume_lines: Vec<String> = Vec::new();
            let mut tail_lines: VecDeque<String> = VecDeque::with_capacity(25);
            let mut raw = Vec::with_capacity(256);
            loop {
                raw.clear();
                match reader.read_until(b'\n', &mut raw) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if raw.len() > MAX_LINE_BYTES {
                            raw.truncate(MAX_LINE_BYTES);
                        }
                        let line = String::from_utf8_lossy(&raw)
                            .trim_end_matches(['\r', '\n'])
                            .to_string();
                        if line.contains("mean_volume:") || line.contains("max_volume:") {
                            if volume_lines.len() < 16 {
                                volume_lines.push(line.clone());
                            }
                        } else if relevant_lines.len() < 512
                            && (line.contains("black_start:")
                                || line.contains("freeze_start:")
                                || line.contains("freeze_duration:")
                                || line.contains("freeze_end:"))
                        {
                            relevant_lines.push(line.clone());
                        }
                        if tail_lines.len() >= 24 {
                            tail_lines.pop_front();
                        }
                        tail_lines.push_back(line);
                    }
                }
            }
            (relevant_lines, volume_lines, tail_lines)
        });

        let timeout = std::time::Duration::from_secs(
            probed_duration
                .map(|d| (d * 2.0).clamp(180.0, 1800.0) as u64)
                .unwrap_or(900),
        );
        let wait_res = child.wait_with_timeout_and_cancel(timeout, cancel_flag);
        let (mut relevant_lines, volume_lines, tail_lines) =
            reader_handle.join().unwrap_or_default();

        let status = match wait_res {
            Ok(Some(st)) => st,
            Ok(None) => {
                return Err(KanalCastError::Media(format!(
                    "FFmpeg Auto-QC timed out after {}s.",
                    timeout.as_secs()
                )));
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {
                return Err(KanalCastError::Validation("Auto-QC cancelled by user.".into()));
            }
            Err(e) => {
                return Err(KanalCastError::Media(format!(
                    "Failed waiting for FFmpeg Auto-QC: {e}"
                )));
            }
        };

        if !status.success() {
            let tail_joined = tail_lines.into_iter().collect::<Vec<_>>().join("\n");
            let safe_tail = crate::http::sanitize_error_text(&tail_joined, 1200);
            return Err(KanalCastError::Media(format!(
                "FFmpeg Auto-QC failed:\n{safe_tail}"
            )));
        }

        relevant_lines.extend(volume_lines);
        let combined = relevant_lines.join("\n");
        Ok(parse_auto_qc_stderr_with_duration(
            &crate::http::redact_local_paths(&video_path.to_string_lossy()),
            &combined,
            probed_duration,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clean_video_qc_as_ready() {
        let log = "\
[Parsed_volumedetect_0 @ 0x1] mean_volume: -15.4 dB
[Parsed_volumedetect_0 @ 0x1] max_volume: -1.8 dB
";
        let rep = parse_auto_qc_stderr("clip.mp4", log);
        assert_eq!(rep.status, PreflightStatus::Ready);
        assert_eq!(rep.mean_volume_db, Some(-15.4));
        assert_eq!(rep.max_volume_db, Some(-1.8));
        assert!(!rep.clipping_risk);
        assert!(!rep.too_quiet);
        assert!(rep.issues.is_empty());
    }

    #[test]
    fn detects_black_freeze_and_clipping() {
        let log = "\
[blackdetect @ 0x1] black_start:0 black_end:1.25 black_duration:1.25
[freezedetect @ 0x2] lavfi.freezedetect.freeze_start: 12.5
[freezedetect @ 0x2] lavfi.freezedetect.freeze_duration: 2.0
[freezedetect @ 0x2] lavfi.freezedetect.freeze_end: 14.5
[Parsed_volumedetect_0 @ 0x3] mean_volume: -30.5 dB
[Parsed_volumedetect_0 @ 0x3] max_volume: -0.1 dB
";
        let rep = parse_auto_qc_stderr("broken.mp4", log);
        assert_eq!(rep.status, PreflightStatus::NeedsAttention);
        assert_eq!(rep.black_segments.len(), 1);
        assert_eq!(rep.freeze_segments.len(), 1);
        assert!((rep.freeze_segments[0].start_sec - 12.5).abs() < 0.01);
        assert!((rep.freeze_segments[0].end_sec - 14.5).abs() < 0.01);
        assert!(rep.clipping_risk);
        assert!(rep.too_quiet);
        assert_eq!(rep.issues.len(), 4);
    }

    #[test]
    fn long_black_segment_triggers_blocked_status() {
        let log = "[blackdetect @ 0x1] black_start:10.0 black_end:16.5 black_duration:6.5\n";
        let rep = parse_auto_qc_stderr("black.mp4", log);
        assert_eq!(rep.status, PreflightStatus::Blocked);
    }

    #[test]
    fn trailing_eof_freeze_without_freeze_end_uses_probed_duration() {
        let log = "\
[freezedetect @ 0x2] lavfi.freezedetect.freeze_start: 10.0
[Parsed_volumedetect_0 @ 0x3] mean_volume: -14.2 dB
[Parsed_volumedetect_0 @ 0x3] max_volume: -1.5 dB
";
        let rep = parse_auto_qc_stderr_with_duration("eof_freeze.mp4", log, Some(15.0));
        assert_eq!(rep.freeze_segments.len(), 1);
        assert!((rep.freeze_segments[0].start_sec - 10.0).abs() < 0.01);
        assert!((rep.freeze_segments[0].end_sec - 15.0).abs() < 0.01);
        assert!((rep.freeze_segments[0].duration_sec - 5.0).abs() < 0.01);
        assert_eq!(rep.status, PreflightStatus::Blocked);

        let short_rep = parse_auto_qc_stderr_with_duration("eof_freeze_short.mp4", log, Some(12.5));
        assert_eq!(short_rep.freeze_segments.len(), 1);
        assert!((short_rep.freeze_segments[0].duration_sec - 2.5).abs() < 0.01);
        assert_eq!(short_rep.status, PreflightStatus::NeedsAttention);
    }
}
