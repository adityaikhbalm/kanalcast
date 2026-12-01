use crate::captions::TimeRemapper;
use crate::error::{KanalCastError, Result};
use crate::models::{FaceTrackKeyframe, FaceTrackResult};
use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const SAMPLE_W: usize = 240;
const SAMPLE_H: usize = 135;
const SAMPLE_FPS: f64 = 4.0;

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
    crate::media::validate_local_video_path(video_path)?;
    let duration = (end_sec - start_sec).clamp(0.5, 180.0);
    let out = new_command(ffmpeg_bin)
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
            &format!("fps={SAMPLE_FPS},scale={SAMPLE_W}:{SAMPLE_H}:flags=fast_bilinear"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()
        .map_err(|e| KanalCastError::Media(format!("FFmpeg face-track sampling failed: {e}")))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(KanalCastError::Media(format!(
            "FFmpeg face-track decoding error: {}",
            stderr.lines().take(6).collect::<Vec<_>>().join(" ")
        )));
    }

    let frame_bytes = SAMPLE_W * SAMPLE_H * 3;
    if out.stdout.len() < frame_bytes {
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
        });
    }

    let frames: Vec<&[u8]> = out
        .stdout
        .chunks_exact(frame_bytes)
        .collect();
    Ok(analyze_rgb_frames(&frames, SAMPLE_W, SAMPLE_H, SAMPLE_FPS))
}

/// Core pure-Rust multi-cue face & moving-subject trajectory tracker operating on RGB24 frames.
pub fn analyze_rgb_frames(
    frames: &[&[u8]],
    w: usize,
    h: usize,
    fps: f64,
) -> FaceTrackResult {
    if frames.is_empty() || w < 8 || h < 8 {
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
        };
    }

    let mut raw_points: Vec<FaceTrackKeyframe> = Vec::with_capacity(frames.len());
    let mut face_frames = 0usize;
    let mut scene_cuts = 0usize;

    // 9:16 crop window width inside a 16:9 frame is ~31.64% of frame width.
    let win_w = ((w as f64) * 0.3164).round().clamp(4.0, w as f64) as usize;
    let half_win = win_w / 2;

    for (idx, frame) in frames.iter().enumerate() {
        let prev = if idx > 0 { Some(frames[idx - 1]) } else { None };
        let time_sec = (idx as f64) / fps.max(0.5);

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
        let band_h = (y_end - y_start).max(1) as f64;

        for y in y_start..y_end {
            // Faces & characters typically occupy the upper-middle 8%..68% vertical band.
            let y_norm = y as f64 / h as f64;
            let face_y_weight = if (0.08..=0.68).contains(&y_norm) {
                1.35
            } else {
                0.55
            };
            let row_off = y * w * 3;

            for x in 1..(w - 1) {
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
            if (col_skin_rows[x] as f64) > band_h * 0.72 {
                col_skin[x] *= 0.25;
            }
        }

        let sampled_pixels = ((y_end - y_start) * (w.saturating_sub(2))).max(1) as f64;
        let mean_diff = total_diff / sampled_pixels;
        let scene_cut = prev.is_some() && mean_diff > 28.0;
        if scene_cut {
            scene_cuts += 1;
        }

        // Normalize each cue profile independently to [0, 1] so cues combine predictably.
        normalize_profile(&mut col_skin);
        normalize_profile(&mut col_motion);
        normalize_profile(&mut col_skin_motion);
        normalize_profile(&mut col_fg);
        normalize_profile(&mut col_edge);

        let skin_ratio = total_skin_hits as f64 / sampled_pixels;
        let has_face_signal = (0.008..=0.45).contains(&skin_ratio);
        if has_face_signal {
            face_frames += 1;
        }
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

        raw_points.push(FaceTrackKeyframe {
            time_sec,
            center_x_norm: center_norm,
            confidence,
            scene_cut,
        });
    }

    let smoothed = smooth_and_simplify_trajectory(&raw_points);
    FaceTrackResult {
        keyframes: smoothed,
        frames_analyzed: frames.len(),
        face_frames,
        scene_cuts,
    }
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

    const DEADBAND: f32 = 0.035;
    const MAX_STEP_PER_SEC: f32 = 0.42;

    for i in 1..raw.len() {
        let pt = &raw[i];
        let dt = (pt.time_sec - raw[i - 1].time_sec).max(0.05) as f32;

        if pt.scene_cut {
            // Instant snap on hard cuts so we never pan across unrelated shots.
            cur = pt.center_x_norm;
        } else {
            let delta = pt.center_x_norm - cur;
            // Multi-speaker podcast snap: if confident subject jumps across frame (>0.34),
            // treat as active speaker switch rather than drifting across the middle background.
            if delta.abs() > 0.34 && pt.confidence >= 0.62 {
                cur = pt.center_x_norm;
                smooth.push(FaceTrackKeyframe {
                    time_sec: pt.time_sec,
                    center_x_norm: (cur * 1000.0).round() / 1000.0,
                    confidence: pt.confidence,
                    scene_cut: true,
                });
                continue;
            }
            if delta.abs() > DEADBAND {
                let alpha = (0.38 * pt.confidence.clamp(0.3, 1.0)).clamp(0.15, 0.45);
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
    if smooth.len() <= 32 {
        return smooth;
    }

    let mut out = Vec::with_capacity(48);
    out.push(smooth[0].clone());
    let mut last_kept = &smooth[0];

    for i in 1..(smooth.len() - 1) {
        let p = &smooth[i];
        let next = &smooth[i + 1];
        let changed = (p.center_x_norm - last_kept.center_x_norm).abs() >= 0.025;
        let next_is_cut = next.scene_cut;
        if p.scene_cut || next_is_cut || changed {
            out.push(p.clone());
            last_kept = p;
        }
    }
    if let Some(last) = smooth.last() {
        out.push(last.clone());
    }

    // Cap total keyframes to 48 so FFmpeg expression nesting stays compact and ultra-fast.
    if out.len() > 48 {
        let step = (out.len() as f64 / 46.0).ceil() as usize;
        let mut capped = Vec::with_capacity(48);
        for (idx, kf) in out.iter().enumerate() {
            if idx == 0 || idx + 1 == out.len() || kf.scene_cut || idx % step.max(1) == 0 {
                capped.push(kf.clone());
            }
        }
        return capped;
    }
    out
}

/// Converts a normalized center-X trajectory into an FFmpeg `crop` `x` expression evaluated
/// per frame (`t` = seconds from clip start).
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

    // Build nested right-folded `if(lt(t,t1), seg0, if(lt(t,t2), seg1, ... last_x))`.
    let last_px = to_px(keyframes.last().unwrap().center_x_norm);
    let mut expr = format!("{last_px:.0}");

    for pair in keyframes.windows(2).rev() {
        let a = &pair[0];
        let b = &pair[1];
        let x0 = to_px(a.center_x_norm);
        let x1 = to_px(b.center_x_norm);
        let dt = (b.time_sec - a.time_sec).max(0.01);

        let seg = if b.scene_cut || (x1 - x0).abs() < 1.0 {
            // Hold steady before a cut or stationary segment.
            format!("{x0:.0}")
        } else {
            let slope = (x1 - x0) / dt;
            if slope >= 0.0 {
                format!("{x0:.0}+{slope:.2}*(t-{:.2})", a.time_sec)
            } else {
                format!("{x0:.0}{slope:.2}*(t-{:.2})", a.time_sec)
            }
        };

        expr = format!("if(lt(t\\,{:.2})\\,{seg}\\,{expr})", b.time_sec);
    }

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
}
