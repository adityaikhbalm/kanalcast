use super::render::resolve_output_fps;
use crate::captions::montage_output_layout;
use crate::models::{AudioPeak, ClipPreset, FaceTrackKeyframe, VerticalCropMode};
use crate::tracker::build_dynamic_crop_x_expr;
use std::path::Path;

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

/// Extracts acoustic pause intervals `(start_sec, end_sec)` from short RMS dB buckets
/// using an adaptive percentile noise-floor threshold.
pub fn extract_silence_spans_from_rms(
    frame_dbs: &[f64],
    frame_dur_sec: f64,
    min_silence_sec: f64,
) -> Vec<(f64, f64)> {
    if frame_dbs.is_empty() || frame_dur_sec <= 0.0 {
        return Vec::new();
    }
    let mut active_dbs: Vec<f64> = frame_dbs
        .iter()
        .copied()
        .filter(|db| db.is_finite() && *db > -90.0)
        .collect();
    if active_dbs.is_empty() {
        return Vec::new();
    }
    active_dbs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = active_dbs.len();
    let p15 = active_dbs[((n - 1) * 15) / 100];
    let p85 = active_dbs[((n - 1) * 85) / 100];
    let threshold = if p85 - p15 < 6.0 {
        -42.0
    } else {
        (p15 + 5.5).min(p85 - 8.0).clamp(-46.0, -24.0)
    };

    let mut spans = Vec::new();
    let mut run_start: Option<usize> = None;
    for (idx, &db) in frame_dbs.iter().enumerate() {
        let is_silent = !db.is_finite() || db <= threshold;
        match (run_start, is_silent) {
            (None, true) => run_start = Some(idx),
            (Some(s), false) => {
                let start_sec = s as f64 * frame_dur_sec;
                let end_sec = idx as f64 * frame_dur_sec;
                if end_sec - start_sec >= min_silence_sec {
                    spans.push((
                        (start_sec * 100.0).round() / 100.0,
                        (end_sec * 100.0).round() / 100.0,
                    ));
                }
                run_start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = run_start {
        let start_sec = s as f64 * frame_dur_sec;
        let end_sec = frame_dbs.len() as f64 * frame_dur_sec;
        if end_sec - start_sec >= min_silence_sec {
            spans.push((
                (start_sec * 100.0).round() / 100.0,
                (end_sec * 100.0).round() / 100.0,
            ));
        }
    }
    spans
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
                    parts.push(format!(
                        "[{i}:a]asetpts=PTS-STARTPTS,aresample=async=1:first_pts=0[ma{i}]"
                    ));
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
            for (i, seg) in montage_segments.iter().enumerate() {
                parts.push(format!(
                    "[{i}:v]setpts=PTS-STARTPTS,fps={target_fps},format=yuv420p,setsar=1[mv{i}]"
                ));
                concat_inputs.push_str(&format!("[mv{i}]"));
                if has_source_audio {
                    let seg_dur = (seg.1 - seg.0).max(0.1);
                    let fade_d = (seg_dur * 0.1).min(0.018);
                    let fade_out_st = (seg_dur - fade_d).max(0.0);
                    parts.push(format!(
                        "[{i}:a]asetpts=PTS-STARTPTS,aresample=async=1:first_pts=0,\
                         afade=t=in:st=0:d={fade_d:.3},afade=t=out:st={fade_out_st:.3}:d={fade_d:.3}[ma{i}]"
                    ));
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
                "[0:v]trim=start={s:.3}:end={e:.3},setpts=PTS-STARTPTS,fps={target_fps},format=yuv420p,setsar=1[jv{idx}]"
            ));
            concat_inputs.push_str(&format!("[jv{idx}]"));
            if has_source_audio {
                let seg_dur = (e - s).max(0.1);
                let fade_d = (seg_dur * 0.1).min(0.015);
                let fade_out_st = (seg_dur - fade_d).max(0.0);
                parts.push(format!(
                    "[0:a]atrim=start={s:.3}:end={e:.3},asetpts=PTS-STARTPTS,aresample=async=1:first_pts=0,\
                     afade=t=in:st=0:d={fade_d:.3},afade=t=out:st={fade_out_st:.3}:d={fade_d:.3}[ja{idx}]"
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
        parts.push("[0:v]setpts=PTS-STARTPTS[v_src]".to_string());
        if has_source_audio {
            parts.push("[0:a]asetpts=PTS-STARTPTS,aresample=async=1:first_pts=0[a_src]".to_string());
            ("[v_src]", Some("[a_src]"))
        } else {
            ("[v_src]", None)
        }
    };

    // 2. Vertical 9:16 Reframing -> `[vbase]`
    let offset = preset.crop_x_offset.clamp(-1.0, 1.0);
    if let Some(kfs) = tracked_keyframes.filter(|k| !k.is_empty()) {
        if u64::from(src_w) * 16 < u64::from(src_h) * 9 {
            parts.push(format!(
                "{v_in}scale=1080:1920:force_original_aspect_ratio=increase:flags=lanczos,crop=1080:1920,setsar=1[vbase]"
            ));
        } else {
            let target_crop_w = ((src_h as f64) * 9.0 / 16.0).round().max(16.0) as u32;
            let crop_w = target_crop_w.min(src_w);
            let x_expr = build_dynamic_crop_x_expr(kfs, src_w, crop_w);
            parts.push(format!(
                "{v_in}crop={crop_w}:{src_h}:'{x_expr}':0,scale=1080:1920:flags=lanczos,setsar=1[vbase]"
            ));
        }
    } else {
        match preset.crop_mode {
            VerticalCropMode::Crop => {
                if u64::from(src_w) * 16 < u64::from(src_h) * 9 {
                    parts.push(format!(
                        "{v_in}scale=1080:1920:force_original_aspect_ratio=increase:flags=lanczos,crop=1080:1920,setsar=1[vbase]"
                    ));
                } else {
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
            }
            VerticalCropMode::PadBlur => {
                parts.push(format!(
                    "{v_in}split=2[bg][fg];\
                     [bg]scale=270:480:force_original_aspect_ratio=increase,crop=270:480,boxblur=7:2,eq=brightness=-0.18:saturation=0.85,scale=1080:1920:flags=fast_bilinear[bg2];\
                     [fg]scale=1080:1920:force_original_aspect_ratio=decrease:flags=lanczos[fg2];\
                     [bg2][fg2]overlay=(W-w)/2:(H-h)/2,setsar=1[vbase]"
                ));
            }
            VerticalCropMode::PadSolid => {
                parts.push(format!(
                    "{v_in}scale=1080:1920:force_original_aspect_ratio=decrease:flags=lanczos,pad=1080:1920:(ow-iw)/2:(oh-ih)/2:color=#101318,setsar=1[vbase]"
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
            "color=c=#5CA4F6:s=1080x8:r={target_fps}:d={:.3}[pbar];\
             {cur_v}[pbar]overlay=x='-w+(t/{eff_dur:.3})*w':y=0:shortest=1[v_pb]",
            eff_dur + 2.0
        ));
        cur_v = "[v_pb]".to_string();
    }

    // 5. Optional `.ASS` (Karaoke / Word-Synced Subtitles + Hook Banner + Outro CTA) or `.SRT` -> `[vout]`
    if let Some((sub_path, is_ass)) = subtitle {
        let escaped = escape_ffmpeg_subtitle_path(sub_path);
        if is_ass {
            parts.push(format!("{cur_v}ass=filename='{escaped}'[vout]"));
        } else {
            parts.push(format!(
                "{cur_v}subtitles=filename='{escaped}':force_style='FontName=Segoe UI,FontSize=16,Bold=1,PrimaryColour=&H00F8F5F3,OutlineColour=&H00120E0C,BorderStyle=1,Outline=2,Shadow=0,Alignment=2,MarginL=80,MarginR=135,MarginV=420'[vout]"
            ));
        }
    } else {
        parts.push(format!("{cur_v}null[vout]"));
    }

    // 6. Audio DSP Chain: Voice Enhance + Optional BGM Sidechain Auto-Ducking + Loudnorm -> `[aout]`
    let lufs = preset.target_lufs.clamp(-20.0, -10.0);
    let fade_out_st = (eff_dur - 0.6).max(0.0);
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
                "[a_vox]aformat=sample_rates=48000:channel_layouts=stereo,asplit=2[vox_mix][vox_sc];\
                 [{bgm_idx}:a]aformat=sample_rates=48000:channel_layouts=stereo,atrim=0:{eff_dur:.3},asetpts=PTS-STARTPTS,volume={bgm_vol:.2},afade=t=out:st={fade_out_st:.3}:d=0.600[bg_base];\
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
            "[{bgm_idx}:a]aformat=sample_rates=48000:channel_layouts=stereo,atrim=0:{eff_dur:.3},asetpts=PTS-STARTPTS,afade=t=out:st={fade_out_st:.3}:d=0.600,loudnorm=I={lufs:.1}:TP=-1.5:LRA=11,volume={bgm_vol:.2}[aout]"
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
            '=' => out.push_str("\\="),
            _ => out.push(ch),
        }
    }
    out
}

pub(super) fn parse_fraction(raw: &str) -> f64 {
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

pub(super) fn tail_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(count);
    lines[start..].join("\n")
}
