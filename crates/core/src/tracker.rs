use crate::captions::TimeRemapper;
use crate::config::AppConfig;
use crate::error::{KanalCastError, Result};
use crate::models::{FaceTrackKeyframe, FaceTrackResult};
use crate::process_guard::ChildKillGuard;
use crate::vision::{self, DetectionKind, VisionDetection, VisionSession};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const SAMPLE_W: usize = 240;
const SAMPLE_H: usize = 135;
const SAMPLE_AI_W: usize = 640;
const SAMPLE_AI_H: usize = 360;
const SAMPLE_FPS: f64 = 4.0;

#[derive(Debug, Clone)]
pub struct TrackOptions {
    pub subject_mode: String,
    pub model_tier: String,
}

impl Default for TrackOptions {
    fn default() -> Self {
        Self {
            subject_mode: "auto".to_string(),
            model_tier: "light".to_string(),
        }
    }
}

#[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
fn new_command(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Analyzes a video clip `[start_sec, end_sec]` by sampling 4 fps RGB24 frames through FFmpeg
/// and combining five lightweight computer-vision cues in pure Rust:
/// 1. Border-background foreground saliency (isolates characters in flat 2D/3D & night scenes)
/// 2. Multi-illumination YCbCr skin/face cluster detection (real human & animated speakers)
/// 3. Global-motion-compensated temporal motion energy (active speaker & moving subjects)
/// 4. Spatial horizontal smoothing so cohesive faces/heads beat thin wall edges
/// 5. Horizontal edge saliency weighted toward upper-center rule-of-thirds
///
/// Produces a scene-cut-aware, deadband-stabilized, velocity-clamped trajectory suitable for
/// smooth 9:16 vertical auto-reframing with zero external Python/OpenCV dependencies.
pub fn analyze_subject_trajectory(
    ffmpeg_bin: &str,
    video_path: &Path,
    start_sec: f64,
    end_sec: f64,
) -> Result<FaceTrackResult> {
    analyze_subject_trajectory_with_options(
        ffmpeg_bin,
        video_path,
        start_sec,
        end_sec,
        &TrackOptions::default(),
    )
}

/// Analyzes `[start_sec, end_sec]` using installed ONNX detectors when available (`640x360 @ 4 fps`)
/// or falls back cleanly to pure-Rust multi-cue saliency (`240x135 @ 4 fps`).
/// Streams RGB24 frames incrementally from FFmpeg so long clips keep peak RAM near ~1.3 MB.
pub fn analyze_subject_trajectory_with_options(
    ffmpeg_bin: &str,
    video_path: &Path,
    start_sec: f64,
    end_sec: f64,
    opts: &TrackOptions,
) -> Result<FaceTrackResult> {
    analyze_subject_trajectory_with_cancel(ffmpeg_bin, video_path, start_sec, end_sec, opts, None)
}

/// Analyzes `[start_sec, end_sec]` using installed ONNX detectors when available (`640x360 @ 4 fps`)
/// or falls back cleanly to pure-Rust multi-cue saliency (`240x135 @ 4 fps`).
/// Streams RGB24 frames incrementally from FFmpeg and honors cooperative cancellation via `AtomicBool`.
pub fn analyze_subject_trajectory_with_cancel(
    ffmpeg_bin: &str,
    video_path: &Path,
    start_sec: f64,
    end_sec: f64,
    opts: &TrackOptions,
    cancel_flag: Option<&AtomicBool>,
) -> Result<FaceTrackResult> {
    if cancel_flag.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
        return Err(KanalCastError::Validation("Render cancelled by user.".into()));
    }
    crate::media::validate_local_video_path(video_path)?;
    let cfg_probe = AppConfig {
        vision_subject_mode: opts.subject_mode.clone(),
        vision_model_tier: opts.model_tier.clone(),
        ..AppConfig::default()
    };
    let status = vision::inspect_vision_status(&cfg_probe);
    let vision_session = if status.ready_for_active {
        VisionSession::load(&status.subject_mode, &status.model_tier)
            .ok()
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let use_ai = vision_session.is_some();
    let (sample_w, sample_h) = if use_ai {
        (SAMPLE_AI_W, SAMPLE_AI_H)
    } else {
        (SAMPLE_W, SAMPLE_H)
    };

    let duration = (end_sec - start_sec).clamp(0.5, 600.0);
    let mut child = ChildKillGuard::new(
        new_command(ffmpeg_bin)
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-ss",
                &format!("{:.3}", start_sec.max(0.0)),
                "-t",
                &format!("{:.3}", duration),
                "-i",
            ])
            .arg(video_path)
            .args([
                "-vf",
                &format!("fps={SAMPLE_FPS},scale={sample_w}:{sample_h}:flags=fast_bilinear"),
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| KanalCastError::Media(format!("FFmpeg face-track sampling failed: {e}")))?,
    );

    let stderr_handle = child.as_mut().and_then(|c| c.stderr.take()).map(|err| {
        std::thread::spawn(move || {
            let mut ring: VecDeque<String> = VecDeque::with_capacity(32);
            for line in BufReader::new(err).lines().map_while(std::result::Result::ok) {
                if ring.len() >= 32 {
                    ring.pop_front();
                }
                ring.push_back(line);
            }
            ring.into_iter().collect::<Vec<_>>().join("\n")
        })
    });
    let stdout = child.as_mut().and_then(|c| c.stdout.take()).ok_or_else(|| {
        child.kill_and_wait();
        KanalCastError::Media("FFmpeg face-track stdout pipe was unavailable.".into())
    })?;

    let frame_bytes = sample_w * sample_h * 3;
    let mut reader = BufReader::with_capacity(frame_bytes.min(512 * 1024), stdout);
    let mut curr_buf = vec![0u8; frame_bytes];
    let mut prev_buf = vec![0u8; frame_bytes];
    let mut has_prev = false;

    let win_w = ((sample_w as f64) * 0.3164).round().clamp(4.0, sample_w as f64) as usize;
    let half_win = win_w / 2;

    let mut raw_points = Vec::new();
    let mut frames_analyzed = 0usize;
    let mut face_frames = 0usize;
    let mut scene_cuts = 0usize;
    let mut prev_center = 0.5_f32;
    let mut hold_frames = 0usize;
    let mut active_engine = if use_ai {
        format!("ai_{}_{}", status.subject_mode, status.model_tier)
    } else {
        "heuristic_fallback".to_string()
    };

    loop {
        if cancel_flag.map(|f| f.load(Ordering::Relaxed)).unwrap_or(false) {
            drop(reader);
            child.kill_and_wait();
            if let Some(h) = stderr_handle {
                let _ = h.join();
            }
            return Err(KanalCastError::Validation("Render cancelled by user.".into()));
        }
        match reader.read_exact(&mut curr_buf) {
            Ok(()) => {
                let idx = frames_analyzed;
                let time_sec = (idx as f64) / SAMPLE_FPS.max(0.5);
                let prev_slice = if has_prev { Some(prev_buf.as_slice()) } else { None };
                let (kf, has_face, is_cut) = if let Some(ref session) = vision_session {
                    analyze_ai_frame(
                        session,
                        &curr_buf,
                        prev_slice,
                        sample_w,
                        sample_h,
                        time_sec,
                        idx,
                        win_w,
                        half_win,
                        &mut prev_center,
                        &mut hold_frames,
                        &mut active_engine,
                    )
                } else {
                    analyze_heuristic_frame(
                        &curr_buf,
                        prev_slice,
                        sample_w,
                        sample_h,
                        time_sec,
                        win_w,
                        half_win,
                    )
                };
                if has_face {
                    face_frames += 1;
                }
                if is_cut {
                    scene_cuts += 1;
                }
                raw_points.push(kf);
                frames_analyzed += 1;
                std::mem::swap(&mut prev_buf, &mut curr_buf);
                has_prev = true;
            }
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => break,
            Err(e) => {
                child.kill_and_wait();
                if let Some(h) = stderr_handle {
                    let _ = h.join();
                }
                return Err(KanalCastError::Media(format!(
                    "FFmpeg face-track stream read failed: {e}"
                )));
            }
        }
    }

    drop(reader);
    let wait_status = child
        .wait()
        .map_err(|e| KanalCastError::Media(format!("FFmpeg wait failed: {e}")))?;
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if !wait_status.success() {
        return Err(KanalCastError::Media(format!(
            "FFmpeg face-track decoding error: {}",
            stderr_text.lines().take(6).collect::<Vec<_>>().join(" ")
        )));
    }

    if frames_analyzed == 0 {
        return Ok(FaceTrackResult {
            keyframes: vec![FaceTrackKeyframe {
                time_sec: 0.0,
                center_x_norm: 0.5,
                confidence: 0.0,
                scene_cut: false,
            }],
            frames_analyzed: 0,
            face_frames: 0,
            scene_cuts: 0,
            engine_used: active_engine,
        });
    }

    let smoothed = smooth_and_simplify_trajectory(&raw_points);
    Ok(FaceTrackResult {
        keyframes: smoothed,
        frames_analyzed,
        face_frames,
        scene_cuts,
        engine_used: active_engine,
    })
}

fn compute_frame_diff_mean(frame: &[u8], prev: &[u8], w: usize, h: usize) -> f64 {
    let mut sum = 0.0_f64;
    let mut cnt = 0usize;
    for y in (4..h.saturating_sub(4)).step_by(4) {
        let row_off = y * w * 3;
        for x in (4..w.saturating_sub(4)).step_by(4) {
            let p = row_off + x * 3;
            sum += ((frame[p] as f64 - prev[p] as f64).abs()
                + (frame[p + 1] as f64 - prev[p + 1] as f64).abs()
                + (frame[p + 2] as f64 - prev[p + 2] as f64).abs())
                / 3.0;
            cnt += 1;
        }
    }
    sum / cnt.max(1) as f64
}

fn roi_motion_norm(frame: &[u8], prev: Option<&[u8]>, w: usize, h: usize, roi: [f32; 4]) -> f32 {
    let Some(pf) = prev else {
        return 0.0;
    };
    let [x1_norm, y1_norm, x2_norm, y2_norm] = roi;
    let x0 = ((x1_norm.clamp(0.0, 1.0) * w as f32).floor() as usize).min(w.saturating_sub(1));
    let x1 = ((x2_norm.clamp(0.0, 1.0) * w as f32).ceil() as usize).min(w);
    let y0 = ((y1_norm.clamp(0.0, 1.0) * h as f32).floor() as usize).min(h.saturating_sub(1));
    let y1 = ((y2_norm.clamp(0.0, 1.0) * h as f32).ceil() as usize).min(h);
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let step = if (x1 - x0) > 80 { 3 } else { 1 };
    let mut diff_sum = 0.0_f64;
    let mut cnt = 0usize;
    for y in (y0..y1).step_by(step) {
        let row_off = y * w * 3;
        for x in (x0..x1).step_by(step) {
            let p = row_off + x * 3;
            diff_sum += ((frame[p] as f64 - pf[p] as f64).abs()
                + (frame[p + 1] as f64 - pf[p + 1] as f64).abs()
                + (frame[p + 2] as f64 - pf[p + 2] as f64).abs())
                / 3.0;
            cnt += 1;
        }
    }
    ((diff_sum / cnt.max(1) as f64) / 40.0).clamp(0.0, 1.0) as f32
}

/// Scores candidate ONNX detections using subject priority, Active Speaker mouth motion, box motion,
/// and temporal continuity, returning `(center_x_norm, confidence, has_subject_face)`.
pub fn select_primary_detection_center(
    frame: &[u8],
    prev: Option<&[u8]>,
    w: usize,
    h: usize,
    detections: &[VisionDetection],
    prev_center_x: f32,
    scene_cut: bool,
) -> Option<(f32, f32, bool)> {
    if detections.is_empty() {
        return None;
    }
    let mut best_score = -1.0_f32;
    let mut best_center = 0.5_f32;
    let mut best_conf = 0.0_f32;
    let mut best_is_face = false;

    for det in detections {
        let bw = (det.x2_norm - det.x1_norm).max(0.02);
        let bh = (det.y2_norm - det.y1_norm).max(0.02);
        let area_factor = (bw * bh).sqrt().clamp(0.08, 0.55) * 2.2;
        let base_weight = match det.kind {
            DetectionKind::HumanFace => 1.38,
            DetectionKind::AnimeHead => 1.35,
            DetectionKind::Animal => 1.12,
            DetectionKind::PersonBody => 1.08,
            DetectionKind::GenericObject => 0.45,
        };
        let box_motion = roi_motion_norm(
            frame,
            prev,
            w,
            h,
            [det.x1_norm, det.y1_norm, det.x2_norm, det.y2_norm],
        );
        let mouth_motion = match (det.mouth_x_norm, det.mouth_y_norm) {
            (Some(mx), Some(my)) => {
                roi_motion_norm(frame, prev, w, h, [mx - 0.03, my - 0.025, mx + 0.03, my + 0.025])
            }
            _ => 0.0,
        };
        let continuity = if scene_cut {
            0.0
        } else {
            1.0 - (det.focus_x_norm - prev_center_x).abs().min(1.0)
        };
        let total = det.score * base_weight * area_factor
            + mouth_motion * 1.15
            + box_motion * 0.40
            + continuity * 0.25;

        if total > best_score {
            best_score = total;
            best_center = det.focus_x_norm.clamp(0.16, 0.84);
            best_conf = det.score.clamp(0.45, 0.99);
            best_is_face = matches!(
                det.kind,
                DetectionKind::HumanFace | DetectionKind::AnimeHead | DetectionKind::Animal
            );
        }
    }

    if best_score >= 0.0 {
        Some((best_center, best_conf, best_is_face))
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn analyze_ai_frame(
    session: &VisionSession,
    frame: &[u8],
    prev: Option<&[u8]>,
    w: usize,
    h: usize,
    time_sec: f64,
    idx: usize,
    win_w: usize,
    half_win: usize,
    prev_center: &mut f32,
    hold_frames: &mut usize,
    active_engine: &mut String,
) -> (FaceTrackKeyframe, bool, bool) {
    let mean_diff = prev
        .map(|pf| compute_frame_diff_mean(frame, pf, w, h))
        .unwrap_or(0.0);
    let scene_cut = prev.is_some() && mean_diff > 28.0;
    if scene_cut {
        *hold_frames = 0;
    }

    let (dets, active_ids) = session.infer_on_rgb_frame(frame, w, h);
    if active_ids.is_empty() && idx == 0 {
        *active_engine = "heuristic_fallback".into();
    }

    let mut is_subject_face = false;
    let (center_norm, confidence) = if let Some((cx, conf, is_subject)) =
        select_primary_detection_center(frame, prev, w, h, &dets, *prev_center, scene_cut)
    {
        is_subject_face = is_subject;
        *hold_frames = 0;
        *prev_center = cx;
        (cx, conf)
    } else if !scene_cut && idx > 0 && *hold_frames < 3 {
        *hold_frames += 1;
        (*prev_center, 0.45)
    } else {
        let (hkf, _, _) = analyze_heuristic_frame(frame, prev, w, h, time_sec, win_w, half_win);
        let cx = hkf.center_x_norm;
        let conf = hkf.confidence * 0.7;
        *prev_center = cx;
        (cx, conf)
    };

    (
        FaceTrackKeyframe {
            time_sec,
            center_x_norm: center_norm,
            confidence,
            scene_cut,
        },
        is_subject_face,
        scene_cut,
    )
}

#[allow(dead_code)]
fn analyze_rgb_frames_with_ai(
    frames: &[&[u8]],
    w: usize,
    h: usize,
    fps: f64,
    subject_mode: &str,
    model_tier: &str,
) -> FaceTrackResult {
    let session = VisionSession::load(subject_mode, model_tier).ok();
    let mut raw_points: Vec<FaceTrackKeyframe> = Vec::with_capacity(frames.len());
    let mut face_frames = 0usize;
    let mut scene_cuts = 0usize;
    let mut prev_center = 0.5_f32;
    let mut hold_frames = 0usize;
    let mut active_engine = format!("ai_{}_{}", subject_mode, model_tier);
    let win_w = ((w as f64) * 0.3164).round().clamp(4.0, w as f64) as usize;
    let half_win = win_w / 2;

    for (idx, frame) in frames.iter().enumerate() {
        let prev = if idx > 0 { Some(frames[idx - 1]) } else { None };
        let time_sec = (idx as f64) / fps.max(0.5);
        let (kf, has_face, is_cut) = if let Some(ref s) = session {
            analyze_ai_frame(
                s,
                frame,
                prev,
                w,
                h,
                time_sec,
                idx,
                win_w,
                half_win,
                &mut prev_center,
                &mut hold_frames,
                &mut active_engine,
            )
        } else {
            analyze_heuristic_frame(frame, prev, w, h, time_sec, win_w, half_win)
        };
        if has_face {
            face_frames += 1;
        }
        if is_cut {
            scene_cuts += 1;
        }
        raw_points.push(kf);
    }

    let smoothed = smooth_and_simplify_trajectory(&raw_points);
    FaceTrackResult {
        keyframes: smoothed,
        frames_analyzed: frames.len(),
        face_frames,
        scene_cuts,
        engine_used: active_engine,
    }
}

/// Core pure-Rust multi-cue face & moving-subject trajectory tracker operating on RGB24 frames.
pub fn analyze_rgb_frames(
    frames: &[&[u8]],
    w: usize,
    h: usize,
    fps: f64,
) -> FaceTrackResult {
    let required_rgb = w.saturating_mul(h).saturating_mul(3);
    if frames.is_empty() || w < 8 || h < 8 || required_rgb == 0 {
        return FaceTrackResult {
            keyframes: vec![FaceTrackKeyframe {
                time_sec: 0.0,
                center_x_norm: 0.5,
                confidence: 0.0,
                scene_cut: false,
            }],
            frames_analyzed: 0,
            face_frames: 0,
            scene_cuts: 0,
            engine_used: "heuristic_fallback".into(),
        };
    }

    let mut raw_points: Vec<FaceTrackKeyframe> = Vec::with_capacity(frames.len());
    let mut face_frames = 0usize;
    let mut scene_cuts = 0usize;

    // 9:16 crop window width inside a 16:9 frame is ~31.64% of frame width.
    let win_w = ((w as f64) * 0.3164).round().clamp(4.0, w as f64) as usize;
    let half_win = win_w / 2;

    for (idx, frame) in frames.iter().enumerate() {
        if frame.len() < required_rgb {
            continue;
        }
        let prev = if idx > 0 && frames[idx - 1].len() >= required_rgb {
            Some(frames[idx - 1])
        } else {
            None
        };
        let time_sec = (idx as f64) / fps.max(0.5);
        let (kf, has_face, is_cut) =
            analyze_heuristic_frame(frame, prev, w, h, time_sec, win_w, half_win);
        if has_face {
            face_frames += 1;
        }
        if is_cut {
            scene_cuts += 1;
        }
        raw_points.push(kf);
    }

    let smoothed = smooth_and_simplify_trajectory(&raw_points);
    FaceTrackResult {
        keyframes: smoothed,
        frames_analyzed: frames.len(),
        face_frames,
        scene_cuts,
        engine_used: "heuristic_fallback".into(),
    }
}

fn analyze_heuristic_frame(
    frame: &[u8],
    prev: Option<&[u8]>,
    w: usize,
    h: usize,
    time_sec: f64,
    win_w: usize,
    half_win: usize,
) -> (FaceTrackKeyframe, bool, bool) {
    let required_rgb = w.saturating_mul(h).saturating_mul(3);
    if w < 8 || h < 8 || frame.len() < required_rgb {
        return (
            FaceTrackKeyframe {
                time_sec,
                center_x_norm: 0.5,
                confidence: 0.0,
                scene_cut: false,
            },
            false,
            false,
        );
    }
    let prev = prev.filter(|p| p.len() >= required_rgb);
    // Quick strided pre-pass for scene lighting, global frame motion floor, and outer-border background colors.
        let mut pre_r = 0.0_f64;
        let mut pre_b = 0.0_f64;
        let mut pre_luma = 0.0_f64;
        let mut pre_diff = 0.0_f64;
        let mut pre_cnt = 0usize;
        for py in (2..h.saturating_sub(2)).step_by(4) {
            let row_off = py * w * 3;
            for px in (2..w.saturating_sub(2)).step_by(4) {
                let p = row_off + px * 3;
                let r = frame[p] as f64;
                let g = frame[p + 1] as f64;
                let b = frame[p + 2] as f64;
                pre_r += r;
                pre_b += b;
                pre_luma += 0.299 * r + 0.587 * g + 0.114 * b;
                if let Some(pf) = prev {
                    pre_diff += ((r - pf[p] as f64).abs()
                        + (g - pf[p + 1] as f64).abs()
                        + (b - pf[p + 2] as f64).abs())
                        / 3.0;
                }
                pre_cnt += 1;
            }
        }
        let pre_div = pre_cnt.max(1) as f64;
        let est_mean_r = pre_r / pre_div;
        let est_mean_b = pre_b / pre_div;
        let est_mean_luma = pre_luma / pre_div;
        let est_mean_diff = pre_diff / pre_div;
        let cool_lighting = est_mean_b > est_mean_r * 1.04 || est_mean_luma < 90.0;
        let motion_floor = if prev.is_some() {
            (est_mean_diff * 0.72).max(12.0)
        } else {
            12.0
        };

        let sample_rgb = |sx: usize, sy: usize| -> (f64, f64, f64) {
            let cx = sx.min(w - 1);
            let cy = sy.min(h - 1);
            let p = (cy * w + cx) * 3;
            (frame[p] as f64, frame[p + 1] as f64, frame[p + 2] as f64)
        };
        let border_x_l = 2.min(w - 1);
        let border_x_r = w.saturating_sub(3).min(w - 1);
        let border_y_t = 2.min(h - 1);
        let bg_samples = [
            sample_rgb(border_x_l, h / 5),
            sample_rgb(border_x_l, h / 2),
            sample_rgb(border_x_l, (h * 4) / 5),
            sample_rgb(border_x_r, h / 5),
            sample_rgb(border_x_r, h / 2),
            sample_rgb(border_x_r, (h * 4) / 5),
            sample_rgb(w / 3, border_y_t),
            sample_rgb((w * 2) / 3, border_y_t),
        ];

        let mut col_skin = vec![0.0_f64; w];
        let mut col_skin_rows = vec![0usize; w];
        let mut col_fg = vec![0.0_f64; w];
        let mut col_motion = vec![0.0_f64; w];
        let mut col_skin_motion = vec![0.0_f64; w];
        let mut col_edge = vec![0.0_f64; w];
        let mut total_diff = 0.0_f64;
        let mut total_skin_hits = 0usize;
        let mut total_skin_motion_hits = 0usize;

        // Inspect rows from 4% to 88% height (avoids letterbox bars & lower thirds).
        let y_start = (h * 4) / 100;
        let y_end = ((h * 88) / 100).max(y_start + 1);
        let step = if w > 320 { 2usize } else { 1usize };
        let sampled_rows = (y_end - y_start).div_ceil(step).max(1) as f64;
        let sampled_cols = w.saturating_sub(2).div_ceil(step).max(1) as f64;

        for y in (y_start..y_end).step_by(step) {
            // Faces & characters typically occupy the upper-middle 8%..68% vertical band.
            let y_norm = y as f64 / h as f64;
            let face_y_weight = if (0.08..=0.68).contains(&y_norm) {
                1.35
            } else {
                0.55
            };
            let row_off = y * w * 3;

            for x in (1..(w - 1)).step_by(step) {
                let p = row_off + x * 3;
                let r = frame[p] as f64;
                let g = frame[p + 1] as f64;
                let b = frame[p + 2] as f64;

                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                let pl = row_off + (x - 1) * 3;
                let pr = row_off + (x + 1) * 3;
                let luma_l =
                    0.299 * frame[pl] as f64 + 0.587 * frame[pl + 1] as f64 + 0.114 * frame[pl + 2] as f64;
                let luma_r =
                    0.299 * frame[pr] as f64 + 0.587 * frame[pr + 1] as f64 + 0.114 * frame[pr + 2] as f64;
                let edge = (luma_r - luma_l).abs();
                col_edge[x] += edge * face_y_weight;

                // Foreground contrast against outer-border background palette (strong for 2D/3D animation & dark sets).
                let mut min_bg_dist = f64::MAX;
                for bg in &bg_samples {
                    let d = ((r - bg.0).abs() + (g - bg.1).abs() + (b - bg.2).abs()) / 3.0;
                    if d < min_bg_dist {
                        min_bg_dist = d;
                    }
                }
                if min_bg_dist > 14.0 {
                    col_fg[x] += (min_bg_dist - 10.0) * face_y_weight;
                }

                // Multi-illumination YCbCr skin cluster (tolerates cool/night tint when scene is dim/blue).
                let cb = 128.0 - 0.168736 * r - 0.331264 * g + 0.5 * b;
                let cr = 128.0 + 0.5 * r - 0.418688 * g - 0.081312 * b;
                let is_warm_skin = luma > 38.0
                    && luma < 245.0
                    && (75.0..=130.0).contains(&cb)
                    && (132.0..=175.0).contains(&cr)
                    && r > g
                    && (r - g) > 10.0;
                let is_cool_skin = cool_lighting
                    && luma > 36.0
                    && luma < 235.0
                    && (82.0..=132.0).contains(&cb)
                    && (126.0..=165.0).contains(&cr)
                    && r >= g * 0.92
                    && (r + g) > b * 1.45;
                let is_skin = is_warm_skin || is_cool_skin;
                if is_skin {
                    let texture_boost = 0.85 + (edge / 45.0).min(0.45);
                    col_skin[x] += face_y_weight * texture_boost;
                    col_skin_rows[x] += 1;
                    total_skin_hits += 1;
                }

                if let Some(prev_f) = prev {
                    let dr = (r - prev_f[p] as f64).abs();
                    let dg = (g - prev_f[p + 1] as f64).abs();
                    let db = (b - prev_f[p + 2] as f64).abs();
                    let diff = (dr + dg + db) / 3.0;
                    total_diff += diff;
                    if diff > motion_floor {
                        col_motion[x] += (diff - motion_floor * 0.5) * face_y_weight;
                        // Active-speaker cue: talking head / mouth / gesture movement inside a face region.
                        if is_skin && (0.08..=0.72).contains(&y_norm) {
                            col_skin_motion[x] += diff * 1.8;
                            total_skin_motion_hits += 1;
                        }
                    }
                }
            }
        }

        // Down-weight full-height warm walls/curtains spanning >72% vertically.
        for x in 0..w {
            if (col_skin_rows[x] as f64) > sampled_rows * 0.72 {
                col_skin[x] *= 0.25;
            }
        }

        let sampled_pixels = (sampled_rows * sampled_cols).max(1.0);
        let mean_diff = total_diff / sampled_pixels;
        let scene_cut = prev.is_some() && mean_diff > 28.0;

        // Normalize each cue profile independently to [0, 1] so cues combine predictably.
        normalize_profile(&mut col_skin);
        normalize_profile(&mut col_motion);
        normalize_profile(&mut col_skin_motion);
        normalize_profile(&mut col_fg);
        normalize_profile(&mut col_edge);

        let skin_ratio = total_skin_hits as f64 / sampled_pixels;
        let has_face_signal = (0.008..=0.45).contains(&skin_ratio);
        let has_motion = prev.is_some() && !scene_cut && mean_diff > 2.2;
        let has_active_speaker =
            has_face_signal && has_motion && (total_skin_motion_hits as f64 / sampled_pixels) > 0.0012;

        let (w_skin, w_active, w_motion, w_fg, w_edge) =
            match (has_active_speaker, has_face_signal, has_motion) {
                // Active talking face overrides static warm backgrounds & idle co-hosts in 2-person podcasts.
                (true, _, _) => (0.25, 0.38, 0.15, 0.16, 0.06),
                (false, true, true) => (0.40, 0.0, 0.28, 0.22, 0.10),
                (false, true, false) => (0.48, 0.0, 0.0, 0.34, 0.18),
                (false, false, true) => (0.0, 0.0, 0.48, 0.38, 0.14),
                (false, false, false) => (0.0, 0.0, 0.0, 0.68, 0.32),
            };

        let mut combined = vec![0.0_f64; w];
        for x in 0..w {
            // Very mild center prior breaks ties cleanly when scenes are symmetric.
            let dist_center = ((x as f64 / w as f64) - 0.5).abs();
            let center_prior = 1.0 - dist_center * 0.14;
            combined[x] = (col_skin[x] * w_skin
                + col_skin_motion[x] * w_active
                + col_motion[x] * w_motion
                + col_fg[x] * w_fg
                + col_edge[x] * w_edge)
                * center_prior;
        }
        smooth_profile(&mut combined, 5);

        // Sliding 9:16 window search: find the horizontal crop window maximizing total saliency.
        let mut best_center_x = w as f64 * 0.5;
        let mut best_score = -1.0_f64;
        let mut total_energy = 0.0_f64;
        for &v in &combined {
            total_energy += v;
        }

        if total_energy > 1e-6 && w > win_w {
            let mut prefix = vec![0.0_f64; w + 1];
            for i in 0..w {
                prefix[i + 1] = prefix[i] + combined[i];
            }
            for left in 0..=(w - win_w) {
                let score = prefix[left + win_w] - prefix[left];
                if score > best_score {
                    best_score = score;
                    best_center_x = (left + half_win) as f64;
                }
            }
        }

        let center_norm = (best_center_x / w as f64).clamp(0.16, 0.84) as f32;
        let confidence = if total_energy > 1e-6 {
            ((best_score / total_energy).clamp(0.0, 1.0) as f32).max(if has_face_signal {
                0.7
            } else {
                0.35
            })
        } else {
            0.0
        };

    (
        FaceTrackKeyframe {
            time_sec,
            center_x_norm: center_norm,
            confidence,
            scene_cut,
        },
        has_face_signal,
        scene_cut,
    )
}

fn normalize_profile(v: &mut [f64]) {
    let max = v.iter().copied().fold(0.0_f64, f64::max);
    if max > 1e-6 {
        for x in v.iter_mut() {
            *x /= max;
        }
    }
}

fn smooth_profile(v: &mut [f64], radius: usize) {
    if v.len() < 3 || radius == 0 {
        return;
    }
    let src = v.to_vec();
    let n = src.len();
    for (i, slot) in v.iter_mut().enumerate() {
        let mut sum = 0.0_f64;
        let mut w_sum = 0.0_f64;
        let lo = i.saturating_sub(radius);
        let hi = (i + radius).min(n - 1);
        for (j, &val) in src.iter().enumerate().take(hi + 1).skip(lo) {
            let weight = (radius + 1 - i.abs_diff(j)) as f64;
            sum += val * weight;
            w_sum += weight;
        }
        if w_sum > 0.0 {
            *slot = sum / w_sum;
        }
    }
}

/// Applies shot-aware deadband stabilization + velocity-clamped EMA smoothing, then compresses
/// collinear points so the FFmpeg crop expression stays fast and concise.
fn smooth_and_simplify_trajectory(raw: &[FaceTrackKeyframe]) -> Vec<FaceTrackKeyframe> {
    if raw.is_empty() {
        return Vec::new();
    }
    let mut smooth: Vec<FaceTrackKeyframe> = Vec::with_capacity(raw.len());
    let mut cur = raw[0].center_x_norm;
    smooth.push(raw[0].clone());

    const DEADBAND: f32 = 0.022;
    const MAX_STEP_PER_SEC: f32 = 1.15;
    let mut last_speaker_snap_time = -10.0_f64;

    for i in 1..raw.len() {
        let pt = &raw[i];
        let dt = (pt.time_sec - raw[i - 1].time_sec).max(0.05) as f32;

        if pt.scene_cut {
            // Instant snap on hard cuts so we never pan across unrelated shots.
            cur = pt.center_x_norm;
            last_speaker_snap_time = pt.time_sec;
        } else {
            let delta = pt.center_x_norm - cur;
            // Multi-speaker podcast snap with 0.75s dwell hysteresis so rapid chatter never whiplashes.
            if delta.abs() > 0.26
                && pt.confidence >= 0.58
                && (pt.time_sec - last_speaker_snap_time) >= 0.75
            {
                cur = pt.center_x_norm;
                last_speaker_snap_time = pt.time_sec;
                smooth.push(FaceTrackKeyframe {
                    time_sec: pt.time_sec,
                    center_x_norm: (cur * 1000.0).round() / 1000.0,
                    confidence: pt.confidence,
                    scene_cut: true,
                });
                continue;
            }
            if delta.abs() > DEADBAND {
                let speed_boost = if delta.abs() > 0.14 { 0.72 } else { 0.52 };
                let alpha = (speed_boost * pt.confidence.clamp(0.4, 1.0)).clamp(0.32, 0.78);
                let desired_step = delta * alpha;
                let max_step = MAX_STEP_PER_SEC * dt;
                cur = (cur + desired_step.clamp(-max_step, max_step)).clamp(0.16, 0.84);
            }
        }

        smooth.push(FaceTrackKeyframe {
            time_sec: pt.time_sec,
            center_x_norm: (cur * 1000.0).round() / 1000.0,
            confidence: pt.confidence,
            scene_cut: pt.scene_cut,
        });
    }

    // Simplify trajectory while strictly preserving first, last, and scene-cut keyframes.
    if smooth.len() <= 40 {
        return smooth;
    }

    let mut out = Vec::with_capacity(64);
    out.push(smooth[0].clone());
    let mut last_kept = &smooth[0];

    for i in 1..(smooth.len() - 1) {
        let p = &smooth[i];
        let next = &smooth[i + 1];
        let changed = (p.center_x_norm - last_kept.center_x_norm).abs() >= 0.020;
        let next_is_cut = next.scene_cut;
        if p.scene_cut || next_is_cut || changed {
            out.push(p.clone());
            last_kept = p;
        }
    }
    if let Some(last) = smooth.last() {
        out.push(last.clone());
    }

    // Cap total keyframes to 64 so FFmpeg expression nesting stays compact and ultra-fast.
    if out.len() > 64 {
        let step = (out.len() as f64 / 62.0).ceil() as usize;
        let mut capped = Vec::with_capacity(64);
        for (idx, kf) in out.iter().enumerate() {
            if idx == 0 || idx + 1 == out.len() || kf.scene_cut || idx % step.max(1) == 0 {
                capped.push(kf.clone());
            }
        }
        return capped;
    }
    out
}

/// Maximum number of dynamic crop keyframes permitted in a single FFmpeg expression.
pub const MAX_DYNAMIC_CROP_KEYFRAMES: usize = 96;

/// Downsamples a sorted keyframe slice to at most `max_count` entries while preserving
/// first/last points and prioritizing scene-cut transitions.
pub fn downsample_keyframes(
    keyframes: &[FaceTrackKeyframe],
    max_count: usize,
) -> Vec<FaceTrackKeyframe> {
    if keyframes.len() <= max_count || max_count < 2 {
        return keyframes.to_vec();
    }
    let last_idx = keyframes.len() - 1;
    let mut keep = vec![false; keyframes.len()];
    keep[0] = true;
    keep[last_idx] = true;
    let mut kept_count = 2usize;

    // Prioritize scene-cut boundaries first (up to half the budget).
    let cut_budget = (max_count / 2).max(2);
    let cut_indices: Vec<usize> = keyframes
        .iter()
        .enumerate()
        .skip(1)
        .take(last_idx.saturating_sub(1))
        .filter(|(_, kf)| kf.scene_cut)
        .map(|(i, _)| i)
        .collect();
    if !cut_indices.is_empty() {
        let take_cuts = cut_indices.len().min(cut_budget.min(max_count.saturating_sub(kept_count)));
        for j in 0..take_cuts {
            let pick = cut_indices[(j * cut_indices.len()) / take_cuts];
            if !keep[pick] {
                keep[pick] = true;
                kept_count += 1;
            }
        }
    }

    // Fill remaining budget uniformly across the timeline.
    if kept_count < max_count {
        let slots = max_count - 1;
        for step in 1..slots {
            if kept_count >= max_count {
                break;
            }
            let idx = ((step * last_idx) / slots).clamp(1, last_idx - 1);
            if !keep[idx] {
                keep[idx] = true;
                kept_count += 1;
            }
        }
    }

    keyframes
        .iter()
        .enumerate()
        .filter(|(i, _)| keep[*i])
        .map(|(_, kf)| kf.clone())
        .collect()
}

/// Converts a normalized center-X trajectory into an FFmpeg `crop` `x` expression evaluated
/// per frame (`t` = seconds from clip start) using a balanced binary `if()` tree (`O(log2 N)` depth)
/// so FFmpeg's expression evaluator never hits its recursion depth limit.
pub fn build_dynamic_crop_x_expr(
    keyframes: &[FaceTrackKeyframe],
    src_w: u32,
    crop_w: u32,
) -> String {
    let max_x = src_w.saturating_sub(crop_w) as f64;
    let to_px = |center_norm: f32| -> f64 {
        let raw_x = (center_norm as f64 * src_w as f64) - (crop_w as f64 / 2.0);
        raw_x.clamp(0.0, max_x).round()
    };

    if keyframes.is_empty() {
        return format!("{:.0}", (max_x / 2.0).round());
    }
    if keyframes.len() == 1 {
        return format!("{:.0}", to_px(keyframes[0].center_x_norm));
    }

    let capped = downsample_keyframes(keyframes, MAX_DYNAMIC_CROP_KEYFRAMES);
    let mut seg_exprs: Vec<String> = Vec::with_capacity(capped.len());
    let mut thresholds: Vec<f64> = Vec::with_capacity(capped.len().saturating_sub(1));

    for pair in capped.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        let x0 = to_px(a.center_x_norm);
        let x1 = to_px(b.center_x_norm);
        let dt = (b.time_sec - a.time_sec).max(0.01);

        let seg = if b.scene_cut || (x1 - x0).abs() < 1.0 {
            format!("{x0:.0}")
        } else {
            let slope = (x1 - x0) / dt;
            if slope >= 0.0 {
                format!("{x0:.0}+{slope:.2}*(t-{:.2})", a.time_sec)
            } else {
                format!("{x0:.0}{slope:.2}*(t-{:.2})", a.time_sec)
            }
        };
        seg_exprs.push(seg);
        thresholds.push(b.time_sec);
    }
    let last_px = to_px(capped.last().expect("non-empty keyframes").center_x_norm);
    seg_exprs.push(format!("{last_px:.0}"));

    fn build_balanced(segs: &[String], thresholds: &[f64], lo: usize, hi: usize) -> String {
        if lo == hi {
            return segs[lo].clone();
        }
        let mid = lo + (hi - lo) / 2;
        let left = build_balanced(segs, thresholds, lo, mid);
        let right = build_balanced(segs, thresholds, mid + 1, hi);
        format!("if(lt(t\\,{:.2})\\,{left}\\,{right})", thresholds[mid])
    }

    let expr = build_balanced(&seg_exprs, &thresholds, 0, seg_exprs.len() - 1);
    format!("clip({expr}\\,0\\,{max_x:.0})")
}

/// Remaps tracked keyframes across jump-cut silence removal so auto-tracking stays frame-synced.
pub fn remap_keyframes(
    keyframes: &[FaceTrackKeyframe],
    remapper: &TimeRemapper,
) -> Vec<FaceTrackKeyframe> {
    if keyframes.is_empty() || remapper.is_empty() {
        return keyframes.to_vec();
    }
    let mut out: Vec<FaceTrackKeyframe> = Vec::with_capacity(keyframes.len());
    for kf in keyframes {
        let mapped_t = remapper.map_time(kf.time_sec);
        if let Some(last) = out.last_mut() {
            if (mapped_t - last.time_sec).abs() < 0.04 {
                last.center_x_norm = kf.center_x_norm;
                last.scene_cut = last.scene_cut || kf.scene_cut;
                continue;
            }
        }
        out.push(FaceTrackKeyframe {
            time_sec: mapped_t,
            center_x_norm: kf.center_x_norm,
            confidence: kf.confidence,
            scene_cut: kf.scene_cut,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_frame_with_face(w: usize, h: usize, cx: usize) -> Vec<u8> {
        // Dark studio backdrop with a warm textured face oval at horizontal center `cx`.
        let mut buf = vec![18u8; w * h * 3];
        let cy = h / 3;
        let rx = 18isize;
        let ry = 22isize;
        for y in 0..h {
            for x in 0..w {
                let dx = x as isize - cx as isize;
                let dy = y as isize - cy as isize;
                if (dx * dx * 100) / (rx * rx) + (dy * dy * 100) / (ry * ry) <= 100 {
                    let p = (y * w + x) * 3;
                    // Skin-tone RGB with subtle eye/feature variation so edge detector triggers.
                    let feat = if dy == -4 && (dx.abs() == 6) { -45i16 } else { 0 };
                    buf[p] = (210i16 + feat).clamp(0, 255) as u8;
                    buf[p + 1] = (158i16 + feat).clamp(0, 255) as u8;
                    buf[p + 2] = (128i16 + feat).clamp(0, 255) as u8;
                }
            }
        }
        buf
    }

    #[test]
    fn tracker_follows_subject_moving_left_to_right() {
        let f0 = make_frame_with_face(SAMPLE_W, SAMPLE_H, 55);
        let f1 = make_frame_with_face(SAMPLE_W, SAMPLE_H, 75);
        let f2 = make_frame_with_face(SAMPLE_W, SAMPLE_H, 110);
        let f3 = make_frame_with_face(SAMPLE_W, SAMPLE_H, 150);
        let f4 = make_frame_with_face(SAMPLE_W, SAMPLE_H, 185);
        let refs: Vec<&[u8]> = vec![&f0, &f1, &f2, &f3, &f4];
        let res = analyze_rgb_frames(&refs, SAMPLE_W, SAMPLE_H, 2.0);
        assert_eq!(res.frames_analyzed, 5);
        assert!(res.face_frames >= 4);
        let first = res.keyframes.first().unwrap().center_x_norm;
        let last = res.keyframes.last().unwrap().center_x_norm;
        assert!(first < 0.38, "expected subject on left initially, got {first}");
        assert!(last > first + 0.15, "expected subject tracking right, got {first} -> {last}");
    }

    #[test]
    fn dynamic_crop_expression_clamps_and_interpolates() {
        let kfs = vec![
            FaceTrackKeyframe {
                time_sec: 0.0,
                center_x_norm: 0.25,
                confidence: 0.9,
                scene_cut: false,
            },
            FaceTrackKeyframe {
                time_sec: 4.0,
                center_x_norm: 0.75,
                confidence: 0.9,
                scene_cut: false,
            },
        ];
        let expr = build_dynamic_crop_x_expr(&kfs, 1920, 608);
        assert!(expr.starts_with("clip("));
        assert!(expr.contains("if(lt(t\\,4.00)"));
        assert!(expr.ends_with("\\,0\\,1312)"));
    }

    #[test]
    fn dynamic_crop_balanced_tree_caps_keyframes_and_nesting_depth() {
        let kfs: Vec<FaceTrackKeyframe> = (0..200)
            .map(|i| FaceTrackKeyframe {
                time_sec: i as f64 * 0.5,
                center_x_norm: 0.2 + ((i % 10) as f32) * 0.06,
                confidence: 0.9,
                scene_cut: i % 25 == 0,
            })
            .collect();
        let capped = downsample_keyframes(&kfs, MAX_DYNAMIC_CROP_KEYFRAMES);
        assert!(capped.len() <= MAX_DYNAMIC_CROP_KEYFRAMES);
        assert_eq!(capped.first().unwrap().time_sec, 0.0);
        assert_eq!(capped.last().unwrap().time_sec, 99.5);

        let expr = build_dynamic_crop_x_expr(&kfs, 1920, 608);
        let mut depth = 0usize;
        let mut max_depth = 0usize;
        for ch in expr.chars() {
            if ch == '(' {
                depth += 1;
                max_depth = max_depth.max(depth);
            } else if ch == ')' {
                depth = depth.saturating_sub(1);
            }
        }
        assert_eq!(depth, 0);
        // Balanced binary tree over <=96 segments keeps nesting depth <= 11 (vs 200 linear).
        assert!(max_depth <= 12, "expected balanced tree depth <= 12, got {max_depth}");
    }

    #[test]
    fn tracker_follows_cool_lit_flat_animated_character_via_foreground_saliency() {
        // Dark blue night room backdrop with a wall clock near right edge and flat-shaded character moving on left->center.
        let make_night_scene = |char_cx: usize| -> Vec<u8> {
            let mut buf = vec![0u8; SAMPLE_W * SAMPLE_H * 3];
            for y in 0..SAMPLE_H {
                for x in 0..SAMPLE_W {
                    let p = (y * SAMPLE_W + x) * 3;
                    buf[p] = 24;
                    buf[p + 1] = 30;
                    buf[p + 2] = 48;
                }
            }
            // Faint circular wall clock near right edge (x = 195, y = 24)
            for y in 18..30usize {
                for x in 189..201usize {
                    if (x == 195 || y == 24) && (x.abs_diff(195) + y.abs_diff(24) <= 6) {
                        let p = (y * SAMPLE_W + x) * 3;
                        buf[p] = 90;
                        buf[p + 1] = 95;
                        buf[p + 2] = 115;
                    }
                }
            }
            // Flat-shaded 2D animated character silhouette under dim night lighting at `char_cx`
            for y in 30..95usize {
                for x in char_cx.saturating_sub(18)..(char_cx + 18).min(SAMPLE_W) {
                    let p = (y * SAMPLE_W + x) * 3;
                    if y < 60 {
                        // Cool-tinted character skin
                        buf[p] = 165;
                        buf[p + 1] = 148;
                        buf[p + 2] = 140;
                    } else {
                        // Olive hoodie
                        buf[p] = 96;
                        buf[p + 1] = 104;
                        buf[p + 2] = 86;
                    }
                }
            }
            buf
        };

        let f0 = make_night_scene(60);
        let f1 = make_night_scene(78);
        let f2 = make_night_scene(96);
        let f3 = make_night_scene(114);
        let refs: Vec<&[u8]> = vec![&f0, &f1, &f2, &f3];
        let res = analyze_rgb_frames(&refs, SAMPLE_W, SAMPLE_H, 4.0);
        assert_eq!(res.frames_analyzed, 4);
        let first = res.keyframes.first().unwrap().center_x_norm;
        let last = res.keyframes.last().unwrap().center_x_norm;
        assert!(first < 0.42, "expected night character on left initially, got {first}");
        assert!(last > first + 0.08, "expected tracker to follow animated character right: {first} -> {last}");
    }

    #[test]
    fn active_speaker_mouth_motion_wins_between_two_human_faces() {
        let w = 200usize;
        let h = 100usize;
        let prev = vec![20u8; w * h * 3];
        let mut cur = prev.clone();
        // Animate mouth movement ONLY around the right speaker at (x = 0.75, y = 0.48).
        for y in 44..52 {
            for x in 144..156 {
                let p = (y * w + x) * 3;
                cur[p] = 220;
                cur[p + 1] = 200;
                cur[p + 2] = 190;
            }
        }
        let dets = vec![
            VisionDetection {
                x1_norm: 0.15,
                y1_norm: 0.25,
                x2_norm: 0.35,
                y2_norm: 0.55,
                focus_x_norm: 0.25,
                focus_y_norm: 0.40,
                score: 0.88,
                class_id: 0,
                kind: DetectionKind::HumanFace,
                mouth_x_norm: Some(0.25),
                mouth_y_norm: Some(0.48),
            },
            VisionDetection {
                x1_norm: 0.65,
                y1_norm: 0.25,
                x2_norm: 0.85,
                y2_norm: 0.55,
                focus_x_norm: 0.75,
                focus_y_norm: 0.40,
                score: 0.85,
                class_id: 0,
                kind: DetectionKind::HumanFace,
                mouth_x_norm: Some(0.75),
                mouth_y_norm: Some(0.48),
            },
        ];
        // Even if previous center was at left speaker (0.25), right speaker talking wins cleanly.
        let picked = select_primary_detection_center(&cur, Some(&prev), w, h, &dets, 0.25, false)
            .expect("should pick speaker");
        assert!(picked.0 > 0.68, "expected active speaker at 0.75, got {}", picked.0);
        assert!(picked.2);
    }

    #[test]
    fn anime_head_beats_generic_background_object() {
        let w = 160usize;
        let h = 90usize;
        let frame = vec![30u8; w * h * 3];
        let dets = vec![
            VisionDetection {
                x1_norm: 0.45,
                y1_norm: 0.10,
                x2_norm: 0.65,
                y2_norm: 0.50,
                focus_x_norm: 0.55,
                focus_y_norm: 0.30,
                score: 0.90,
                class_id: 74,
                kind: DetectionKind::GenericObject,
                mouth_x_norm: None,
                mouth_y_norm: None,
            },
            VisionDetection {
                x1_norm: 0.08,
                y1_norm: 0.18,
                x2_norm: 0.32,
                y2_norm: 0.62,
                focus_x_norm: 0.20,
                focus_y_norm: 0.40,
                score: 0.84,
                class_id: 0,
                kind: DetectionKind::AnimeHead,
                mouth_x_norm: None,
                mouth_y_norm: None,
            },
        ];
        let picked = select_primary_detection_center(&frame, None, w, h, &dets, 0.5, false)
            .expect("should pick anime head");
        assert!(picked.0 < 0.30, "expected AnimeHead at 0.20, got {}", picked.0);
        assert!(picked.2);
    }

    #[test]
    fn speaker_snap_hysteresis_suppresses_back_to_back_whiplash_within_dwell() {
        let raw = vec![
            FaceTrackKeyframe {
                time_sec: 0.00,
                center_x_norm: 0.25,
                confidence: 0.90,
                scene_cut: false,
            },
            FaceTrackKeyframe {
                time_sec: 1.00,
                center_x_norm: 0.75,
                confidence: 0.90,
                scene_cut: false,
            },
            FaceTrackKeyframe {
                time_sec: 1.25,
                center_x_norm: 0.25,
                confidence: 0.90,
                scene_cut: false,
            },
            FaceTrackKeyframe {
                time_sec: 2.00,
                center_x_norm: 0.25,
                confidence: 0.90,
                scene_cut: false,
            },
        ];
        let smoothed = smooth_and_simplify_trajectory(&raw);
        assert!(smoothed[1].scene_cut, "first speaker switch at 1.0s snaps");
        assert!(
            !smoothed[2].scene_cut,
            "oscillation 0.25s later should be damped rather than snapping immediately"
        );
    }
}
