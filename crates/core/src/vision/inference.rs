use crate::error::Result;
use std::time::Duration;
#[cfg(feature = "vision-onnx")]
use super::catalog::{
    find_vision_model, is_valid_onnx_file, normalize_subject_mode, required_model_ids,
    vision_models_dir, VisionModelKind, VisionModelSpec,
};
#[cfg(feature = "vision-onnx")]
use crate::error::KanalCastError;
#[cfg(feature = "vision-onnx")]
use std::borrow::Cow;
#[cfg(feature = "vision-onnx")]
use std::collections::{HashSet, VecDeque};
#[cfg(feature = "vision-onnx")]
use std::path::Path;
#[cfg(feature = "vision-onnx")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "vision-onnx")]
use std::sync::{Arc, Mutex, OnceLock};
#[cfg(feature = "vision-onnx")]
use std::time::{Instant, SystemTime};
#[cfg(feature = "vision-onnx")]
use tract_onnx::prelude::*;

pub fn clear_vision_cache() {
    #[cfg(feature = "vision-onnx")]
    {
        if let Ok(mut cache) = model_cache().lock() {
            cache.clear();
        }
        if let Ok(mut failed) = failed_model_cache().lock() {
            failed.clear();
        }
    }
}

pub(super) fn evict_model_from_cache(model_id: &str) {
    #[cfg(feature = "vision-onnx")]
    {
        if let Ok(mut cache) = model_cache().lock() {
            cache.retain(|entry| entry.key.id != model_id);
        }
        if let Ok(mut failed) = failed_model_cache().lock() {
            failed.remove(model_id);
        }
    }
    #[cfg(not(feature = "vision-onnx"))]
    let _ = model_id;
}

/// Evicts compiled ONNX plans that have not been used within `max_idle` so idle sessions
/// release 100-480 MB of native RSS when the user switches away or minimizes the window.
pub fn evict_idle_vision_models(max_idle: Duration) -> usize {
    #[cfg(feature = "vision-onnx")]
    {
        let now = Instant::now();
        if let Ok(mut cache) = model_cache().lock() {
            let before = cache.len();
            cache.retain(|entry| now.saturating_duration_since(entry.last_used) < max_idle);
            return before.saturating_sub(cache.len());
        }
    }
    #[cfg(not(feature = "vision-onnx"))]
    let _ = max_idle;
    0
}


#[cfg(feature = "vision-onnx")]
pub type RunnablePlan = Arc<TypedRunnableModel>;

#[cfg(feature = "vision-onnx")]
#[derive(Clone, PartialEq, Eq)]
struct VisionCacheKey {
    id: String,
    size_bytes: u64,
    modified: Option<SystemTime>,
}

#[cfg(feature = "vision-onnx")]
struct CachedVisionEntry {
    key: VisionCacheKey,
    plan: RunnablePlan,
    last_used: Instant,
}

#[cfg(feature = "vision-onnx")]
const MAX_CACHED_VISION_MODELS: usize = 2;

#[cfg(feature = "vision-onnx")]
fn model_cache() -> &'static Mutex<VecDeque<CachedVisionEntry>> {
    static CACHE: OnceLock<Mutex<VecDeque<CachedVisionEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_CACHED_VISION_MODELS)))
}

#[cfg(feature = "vision-onnx")]
fn failed_model_cache() -> &'static Mutex<HashSet<String>> {
    static FAILED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    FAILED.get_or_init(|| Mutex::new(HashSet::new()))
}

#[cfg(feature = "vision-onnx")]
pub fn load_onnx_plan(path: &Path, input_w: usize, input_h: usize) -> Result<RunnablePlan> {
    let mut model = onnx()
        .with_ignore_value_info(true)
        .with_ignore_output_shapes(true)
        .model_for_path(path)
        .map_err(|e| KanalCastError::Media(format!("Failed to parse ONNX {:?}: {e}", path)))?;
    model
        .set_input_fact(
            0,
            InferenceFact::dt_shape(f32::datum_type(), tvec!(1, 3, input_h, input_w)),
        )
        .map_err(|e| KanalCastError::Media(format!("ONNX input fact error: {e}")))?;
    let typed = model
        .into_optimized()
        .map_err(|e| KanalCastError::Media(format!("ONNX optimization error: {e}")))?;
    typed
        .into_runnable()
        .map_err(|e| KanalCastError::Media(format!("ONNX runnable compile error: {e}")))
}

#[cfg(feature = "vision-onnx")]
fn get_cached_plan(spec: &VisionModelSpec, path: &Path) -> Result<RunnablePlan> {
    let meta = std::fs::metadata(path).ok();
    let cache_key = VisionCacheKey {
        id: spec.id.to_string(),
        size_bytes: meta.as_ref().map(|m| m.len()).unwrap_or(0),
        modified: meta.and_then(|m| m.modified().ok()),
    };
    let now = Instant::now();
    if let Ok(mut guard) = model_cache().lock() {
        if let Some(pos) = guard.iter().position(|e| e.key == cache_key) {
            if let Some(mut entry) = guard.remove(pos) {
                entry.last_used = now;
                let plan = Arc::clone(&entry.plan);
                guard.push_back(entry);
                return Ok(plan);
            }
        }
    }
    let compiled = load_onnx_plan(path, spec.input_w, spec.input_h)?;
    if let Ok(mut guard) = model_cache().lock() {
        guard.retain(|e| e.key.id != spec.id);
        while guard.len() >= MAX_CACHED_VISION_MODELS {
            guard.pop_front();
        }
        guard.push_back(CachedVisionEntry {
            key: cache_key,
            plan: Arc::clone(&compiled),
            last_used: now,
        });
    }
    Ok(compiled)
}

#[cfg(feature = "vision-onnx")]
fn tvalue_borrow_f32(tv: &TValue) -> Result<Cow<'_, [f32]>> {
    let view = tv
        .to_plain_array_view::<f32>()
        .map_err(|e| KanalCastError::Media(format!("ONNX output view err: {e}")))?;
    if let Some(sl) = view.to_slice() {
        Ok(Cow::Borrowed(sl))
    } else {
        Ok(Cow::Owned(view.iter().copied().collect()))
    }
}

fn build_yolox_grid(input_w: usize, input_h: usize) -> Vec<(f32, f32, f32)> {
    let strides = [8usize, 16, 32];
    let cap: usize = strides
        .iter()
        .map(|&st| (input_h / st) * (input_w / st))
        .sum();
    let mut grid = Vec::with_capacity(cap);
    for &st in &strides {
        let gh = input_h / st;
        let gw = input_w / st;
        for gy in 0..gh {
            for gx in 0..gw {
                grid.push((gx as f32, gy as f32, st as f32));
            }
        }
    }
    grid
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectionKind {
    HumanFace,
    PersonBody,
    Animal,
    AnimeHead,
    GenericObject,
}

#[derive(Debug, Clone)]
pub struct VisionDetection {
    pub x1_norm: f32,
    pub y1_norm: f32,
    pub x2_norm: f32,
    pub y2_norm: f32,
    pub focus_x_norm: f32,
    pub focus_y_norm: f32,
    pub score: f32,
    pub class_id: usize,
    pub kind: DetectionKind,
    pub mouth_x_norm: Option<f32>,
    pub mouth_y_norm: Option<f32>,
}

/// Bilinear resize of source RGB24 image into a pre-allocated NCHW float32 buffer with top-left
/// letterbox padding (zero per-frame heap allocations).
pub fn preprocess_letterbox_nchw_into(
    rgb: &[u8],
    src_dims: (usize, usize),
    dst_dims: (usize, usize),
    swap_rb: bool,
    normalize_0_1: bool,
    pad_value: f32,
    out: &mut [f32],
) -> (f32, usize, usize) {
    let (src_w, src_h) = src_dims;
    let (dst_w, dst_h) = dst_dims;
    out.fill(pad_value);
    let required_rgb = src_w.saturating_mul(src_h).saturating_mul(3);
    let required_out = dst_w.saturating_mul(dst_h).saturating_mul(3);
    if src_w == 0
        || src_h == 0
        || dst_w == 0
        || dst_h == 0
        || rgb.len() < required_rgb
        || out.len() < required_out
    {
        return (1.0, dst_w, dst_h);
    }

    let r_w = (dst_w as f32) / (src_w as f32);
    let r_h = (dst_h as f32) / (src_h as f32);
    let scale = r_w.min(r_h);
    let new_w = ((src_w as f32) * scale).round().clamp(1.0, dst_w as f32) as usize;
    let new_h = ((src_h as f32) * scale).round().clamp(1.0, dst_h as f32) as usize;
    let inv_scale = if normalize_0_1 { 1.0 / 255.0 } else { 1.0 };

    fill_bilinear_nchw(
        rgb,
        src_w,
        src_h,
        dst_w,
        new_w,
        new_h,
        swap_rb,
        inv_scale,
        &mut out[..required_out],
    );
    (scale, new_w, new_h)
}

/// Bilinear resize of source RGB24 image into NCHW float32 tensor with top-left letterbox padding.
pub fn preprocess_letterbox_nchw(
    rgb: &[u8],
    src_dims: (usize, usize),
    dst_dims: (usize, usize),
    swap_rb: bool,
    normalize_0_1: bool,
    pad_value: f32,
) -> (Vec<f32>, f32, usize, usize) {
    let (dst_w, dst_h) = dst_dims;
    let plane = dst_w.saturating_mul(dst_h);
    let mut out = vec![pad_value; plane.saturating_mul(3)];
    let (scale, new_w, new_h) = preprocess_letterbox_nchw_into(
        rgb,
        src_dims,
        dst_dims,
        swap_rb,
        normalize_0_1,
        pad_value,
        &mut out,
    );
    (out, scale, new_w, new_h)
}

/// Direct bilinear stretch of source RGB24 image into NCHW float32 tensor.
pub fn preprocess_stretch_nchw(
    rgb: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
    swap_rb: bool,
    normalize_0_1: bool,
) -> Vec<f32> {
    let required_rgb = src_w.saturating_mul(src_h).saturating_mul(3);
    let mut out = vec![0.0_f32; 3 * dst_w.saturating_mul(dst_h)];
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 || rgb.len() < required_rgb {
        return out;
    }
    let inv_scale = if normalize_0_1 { 1.0 / 255.0 } else { 1.0 };
    fill_bilinear_nchw(
        rgb,
        src_w,
        src_h,
        dst_w,
        dst_w,
        dst_h,
        swap_rb,
        inv_scale,
        &mut out,
    );
    out
}

#[allow(clippy::too_many_arguments)]
fn fill_bilinear_nchw(
    rgb: &[u8],
    src_w: usize,
    src_h: usize,
    dst_stride_w: usize,
    fill_w: usize,
    fill_h: usize,
    swap_rb: bool,
    gain: f32,
    out: &mut [f32],
) {
    let plane = out.len() / 3;
    if src_w == fill_w && src_h == fill_h {
        for y in 0..fill_h {
            let src_row = y * src_w * 3;
            let dst_row = y * dst_stride_w;
            for x in 0..fill_w {
                let p = src_row + x * 3;
                let r = (rgb[p] as f32) * gain;
                let g = (rgb[p + 1] as f32) * gain;
                let b = (rgb[p + 2] as f32) * gain;
                let idx = dst_row + x;
                if swap_rb {
                    out[idx] = b;
                    out[plane + idx] = g;
                    out[2 * plane + idx] = r;
                } else {
                    out[idx] = r;
                    out[plane + idx] = g;
                    out[2 * plane + idx] = b;
                }
            }
        }
        return;
    }

    let max_sx = src_w.saturating_sub(1);
    let max_sy = src_h.saturating_sub(1);

    for dy in 0..fill_h {
        let sy_f = if fill_h > 1 {
            (dy as f32) * ((src_h - 1) as f32) / ((fill_h - 1) as f32)
        } else {
            0.0
        };
        let sy0 = (sy_f.floor() as usize).min(max_sy);
        let sy1 = (sy0 + 1).min(max_sy);
        let wy = sy_f - (sy0 as f32);

        for dx in 0..fill_w {
            let sx_f = if fill_w > 1 {
                (dx as f32) * ((src_w - 1) as f32) / ((fill_w - 1) as f32)
            } else {
                0.0
            };
            let sx0 = (sx_f.floor() as usize).min(max_sx);
            let sx1 = (sx0 + 1).min(max_sx);
            let wx = sx_f - (sx0 as f32);

            let p00 = (sy0 * src_w + sx0) * 3;
            let p10 = (sy0 * src_w + sx1) * 3;
            let p01 = (sy1 * src_w + sx0) * 3;
            let p11 = (sy1 * src_w + sx1) * 3;

            let w00 = (1.0 - wx) * (1.0 - wy);
            let w10 = wx * (1.0 - wy);
            let w01 = (1.0 - wx) * wy;
            let w11 = wx * wy;

            let r = (rgb[p00] as f32) * w00
                + (rgb[p10] as f32) * w10
                + (rgb[p01] as f32) * w01
                + (rgb[p11] as f32) * w11;
            let g = (rgb[p00 + 1] as f32) * w00
                + (rgb[p10 + 1] as f32) * w10
                + (rgb[p01 + 1] as f32) * w01
                + (rgb[p11 + 1] as f32) * w11;
            let b = (rgb[p00 + 2] as f32) * w00
                + (rgb[p10 + 2] as f32) * w10
                + (rgb[p01 + 2] as f32) * w01
                + (rgb[p11 + 2] as f32) * w11;

            let idx = dy * dst_stride_w + dx;
            if swap_rb {
                out[idx] = b * gain;
                out[plane + idx] = g * gain;
                out[2 * plane + idx] = r * gain;
            } else {
                out[idx] = r * gain;
                out[plane + idx] = g * gain;
                out[2 * plane + idx] = b * gain;
            }
        }
    }
}

pub fn nms_detections(mut dets: Vec<VisionDetection>, iou_thresh: f32) -> Vec<VisionDetection> {
    dets.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut kept: Vec<VisionDetection> = Vec::with_capacity(dets.len());
    for cand in dets {
        let suppressed = kept
            .iter()
            .any(|k| k.kind == cand.kind && iou_norm(k, &cand) > iou_thresh);
        if !suppressed {
            kept.push(cand);
        }
    }
    kept
}

fn iou_norm(a: &VisionDetection, b: &VisionDetection) -> f32 {
    let ix1 = a.x1_norm.max(b.x1_norm);
    let iy1 = a.y1_norm.max(b.y1_norm);
    let ix2 = a.x2_norm.min(b.x2_norm);
    let iy2 = a.y2_norm.min(b.y2_norm);
    let iw = (ix2 - ix1).max(0.0);
    let ih = (iy2 - iy1).max(0.0);
    let inter = iw * ih;
    if inter <= 0.0 {
        return 0.0;
    }
    let area_a = (a.x2_norm - a.x1_norm).max(0.0) * (a.y2_norm - a.y1_norm).max(0.0);
    let area_b = (b.x2_norm - b.x1_norm).max(0.0) * (b.y2_norm - b.y1_norm).max(0.0);
    let union = area_a + area_b - inter;
    if union > 1e-6 {
        inter / union
    } else {
        0.0
    }
}

/// Decodes OpenCV YuNet 12-tensor outputs (`cls_{8,16,32}`, `obj_{8,16,32}`, `bbox_{8,16,32}`, `kps_{8,16,32}`)
/// using letterbox scale back to original `[0.0..1.0]` normalized frame coordinates.
pub fn decode_yunet_outputs(
    blobs: &[(&[f32], &[usize])],
    input_w: usize,
    input_h: usize,
    scale: f32,
    src_w: usize,
    src_h: usize,
    conf_thresh: f32,
) -> Vec<VisionDetection> {
    if blobs.len() < 12 || input_w == 0 || input_h == 0 || src_w == 0 || src_h == 0 || scale <= 0.0 {
        return Vec::new();
    }
    let norm_w = scale * (src_w as f32);
    let norm_h = scale * (src_h as f32);
    let strides = [8usize, 16, 32];
    let mut out = Vec::new();
    for (s_idx, &stride) in strides.iter().enumerate() {
        let cols = input_w / stride;
        let rows = input_h / stride;
        let cls = blobs[s_idx].0;
        let obj = blobs[s_idx + 3].0;
        let bbox = blobs[s_idx + 6].0;
        let kps = blobs[s_idx + 9].0;
        let grid_len = cols * rows;
        if cls.len() < grid_len
            || obj.len() < grid_len
            || bbox.len() < grid_len * 4
            || kps.len() < grid_len * 10
        {
            continue;
        }
        for r in 0..rows {
            for c in 0..cols {
                let idx = r * cols + c;
                let cls_s = cls[idx].clamp(0.0, 1.0);
                let obj_s = obj[idx].clamp(0.0, 1.0);
                let score = (cls_s * obj_s).sqrt();
                if score < conf_thresh {
                    continue;
                }
                let cx = ((c as f32) + bbox[idx * 4]) * (stride as f32);
                let cy = ((r as f32) + bbox[idx * 4 + 1]) * (stride as f32);
                let bw = bbox[idx * 4 + 2].clamp(-6.0, 6.0).exp() * (stride as f32);
                let bh = bbox[idx * 4 + 3].clamp(-6.0, 6.0).exp() * (stride as f32);

                let x1 = ((cx - bw * 0.5) / norm_w).clamp(0.0, 1.0);
                let y1 = ((cy - bh * 0.5) / norm_h).clamp(0.0, 1.0);
                let x2 = ((cx + bw * 0.5) / norm_w).clamp(0.0, 1.0);
                let y2 = ((cy + bh * 0.5) / norm_h).clamp(0.0, 1.0);
                if x2 <= x1 || y2 <= y1 {
                    continue;
                }

                // Landmarks 3 and 4 are right & left corners of mouth in YuNet 5-point format.
                let rcm_x = ((c as f32) + kps[idx * 10 + 6]) * (stride as f32) / norm_w;
                let rcm_y = ((r as f32) + kps[idx * 10 + 7]) * (stride as f32) / norm_h;
                let lcm_x = ((c as f32) + kps[idx * 10 + 8]) * (stride as f32) / norm_w;
                let lcm_y = ((r as f32) + kps[idx * 10 + 9]) * (stride as f32) / norm_h;

                out.push(VisionDetection {
                    x1_norm: x1,
                    y1_norm: y1,
                    x2_norm: x2,
                    y2_norm: y2,
                    focus_x_norm: ((x1 + x2) * 0.5).clamp(0.0, 1.0),
                    focus_y_norm: ((y1 + y2) * 0.5).clamp(0.0, 1.0),
                    score,
                    class_id: 0,
                    kind: DetectionKind::HumanFace,
                    mouth_x_norm: Some(((rcm_x + lcm_x) * 0.5).clamp(0.0, 1.0)),
                    mouth_y_norm: Some(((rcm_y + lcm_y) * 0.5).clamp(0.0, 1.0)),
                });
            }
        }
    }
    nms_detections(out, 0.35)
}

/// Decodes YOLOX single output `[1, num_anchors, 85]` (`cx, cy, w, h, obj, 80 classes`).
pub fn decode_yolox_output(
    data: &[f32],
    shape: &[usize],
    input_dims: (usize, usize),
    src_dims: (usize, usize),
    scale: f32,
    conf_thresh: f32,
) -> Vec<VisionDetection> {
    let grid = build_yolox_grid(input_dims.0, input_dims.1);
    decode_yolox_output_with_grid(data, shape, &grid, src_dims, scale, conf_thresh)
}

fn decode_yolox_output_with_grid(
    data: &[f32],
    shape: &[usize],
    grid_xy_stride: &[(f32, f32, f32)],
    src_dims: (usize, usize),
    scale: f32,
    conf_thresh: f32,
) -> Vec<VisionDetection> {
    let (src_w, src_h) = src_dims;
    if shape.len() < 3 || src_w == 0 || src_h == 0 || scale <= 0.0 {
        return Vec::new();
    }
    let anchors = shape[1];
    let stride_cols = shape[2];
    if stride_cols < 85 || data.len() < anchors * stride_cols {
        return Vec::new();
    }
    let has_matching_grid = grid_xy_stride.len() == anchors;

    let mut out = Vec::new();
    for i in 0..anchors {
        let row = &data[i * stride_cols..(i + 1) * stride_cols];
        let obj = row[4];
        if obj < conf_thresh * 0.5 {
            continue;
        }
        let mut best_cls = 0usize;
        let mut best_prob = 0.0_f32;
        for (c, &p) in row[5..stride_cols].iter().enumerate() {
            if p > best_prob {
                best_prob = p;
                best_cls = c;
            }
        }
        let score = obj * best_prob;
        if score < conf_thresh {
            continue;
        }

        // Prioritize COCO `person` (0) and animals (`bird..giraffe` 14..=23).
        let kind = if best_cls == 0 {
            DetectionKind::PersonBody
        } else if (14..=23).contains(&best_cls) {
            DetectionKind::Animal
        } else {
            DetectionKind::GenericObject
        };
        if matches!(kind, DetectionKind::GenericObject) && score < 0.55 {
            continue;
        }

        let (cx_in, cy_in, bw_in, bh_in) = if has_matching_grid {
            let (gx, gy, st) = grid_xy_stride[i];
            (
                (row[0] + gx) * st,
                (row[1] + gy) * st,
                row[2].clamp(-8.0, 8.0).exp() * st,
                row[3].clamp(-8.0, 8.0).exp() * st,
            )
        } else {
            (row[0], row[1], row[2], row[3])
        };

        let x1 = ((cx_in - bw_in * 0.5) / scale / src_w as f32).clamp(0.0, 1.0);
        let y1 = ((cy_in - bh_in * 0.5) / scale / src_h as f32).clamp(0.0, 1.0);
        let x2 = ((cx_in + bw_in * 0.5) / scale / src_w as f32).clamp(0.0, 1.0);
        let y2 = ((cy_in + bh_in * 0.5) / scale / src_h as f32).clamp(0.0, 1.0);

        let focus_y = match kind {
            DetectionKind::PersonBody => (y1 + (y2 - y1) * 0.25).clamp(0.0, 1.0),
            _ => ((y1 + y2) * 0.5).clamp(0.0, 1.0),
        };
        out.push(VisionDetection {
            x1_norm: x1,
            y1_norm: y1,
            x2_norm: x2,
            y2_norm: y2,
            focus_x_norm: ((x1 + x2) * 0.5).clamp(0.0, 1.0),
            focus_y_norm: focus_y,
            score,
            class_id: best_cls,
            kind,
            mouth_x_norm: None,
            mouth_y_norm: None,
        });
    }
    nms_detections(out, 0.45)
}

/// Decodes DeepGHS YOLOv8 Anime Head v2.0 output `[1, 5, 8400]` (`cx, cy, w, h, conf`)
/// with top-left letterbox coordinate unmapping into source normalized bounds `[0, 1]`.
pub fn decode_anime_head_yolo_letterbox(
    data: &[f32],
    shape: &[usize],
    src_dims: (usize, usize),
    scale: f32,
    conf_thresh: f32,
) -> Vec<VisionDetection> {
    let (src_w, src_h) = src_dims;
    if shape.len() < 3 || src_w == 0 || src_h == 0 || scale <= 0.0 {
        return Vec::new();
    }
    let ch = shape[1];
    let n = shape[2];
    if ch < 5 || data.len() < ch * n {
        return Vec::new();
    }
    let norm_w = (src_w as f32) * scale;
    let norm_h = (src_h as f32) * scale;
    let mut out = Vec::new();
    for i in 0..n {
        let score = data[4 * n + i];
        if score < conf_thresh {
            continue;
        }
        let cx = data[i];
        let cy = data[n + i];
        let bw = data[2 * n + i];
        let bh = data[3 * n + i];
        let x1 = ((cx - bw * 0.5) / norm_w).clamp(0.0, 1.0);
        let y1 = ((cy - bh * 0.5) / norm_h).clamp(0.0, 1.0);
        let x2 = ((cx + bw * 0.5) / norm_w).clamp(0.0, 1.0);
        let y2 = ((cy + bh * 0.5) / norm_h).clamp(0.0, 1.0);
        if x2 <= x1 || y2 <= y1 {
            continue;
        }
        out.push(VisionDetection {
            x1_norm: x1,
            y1_norm: y1,
            x2_norm: x2,
            y2_norm: y2,
            focus_x_norm: ((x1 + x2) * 0.5).clamp(0.0, 1.0),
            focus_y_norm: ((y1 + y2) * 0.5).clamp(0.0, 1.0),
            score,
            class_id: 0,
            kind: DetectionKind::AnimeHead,
            mouth_x_norm: None,
            mouth_y_norm: None,
        });
    }
    nms_detections(out, 0.45)
}

/// Decodes DeepGHS YOLOv8 Anime Head v2.0 output `[1, 5, 8400]` (`cx, cy, w, h, conf`).
pub fn decode_anime_head_yolo_output(
    data: &[f32],
    shape: &[usize],
    input_w: usize,
    input_h: usize,
    conf_thresh: f32,
) -> Vec<VisionDetection> {
    decode_anime_head_yolo_letterbox(data, shape, (input_w, input_h), 1.0, conf_thresh)
}

#[cfg(feature = "vision-onnx")]
struct ModelScratch {
    state: Box<dyn tract_onnx::tract_core::runtime::State>,
    input_tensor: Arc<Tensor>,
}

#[cfg(feature = "vision-onnx")]
struct ResolvedVisionModel {
    spec: &'static VisionModelSpec,
    yolox_grid: Option<Vec<(f32, f32, f32)>>,
    scratch: Mutex<ModelScratch>,
    failed: AtomicBool,
}

/// Pre-resolved ONNX detector session constructed once per clip analysis so per-frame inference
/// never repeats directory lookups, filesystem stats, `SimpleState` allocation, or input buffer churn.
pub struct VisionSession {
    #[cfg(feature = "vision-onnx")]
    models: Vec<ResolvedVisionModel>,
    #[cfg(feature = "vision-onnx")]
    is_auto_mode: bool,
}

impl VisionSession {
    #[cfg(feature = "vision-onnx")]
    pub fn load(subject_mode: &str, model_tier: &str) -> Result<Self> {
        let dir = vision_models_dir()?;
        let ids = required_model_ids(subject_mode, model_tier);
        let mut models = Vec::with_capacity(ids.len());

        for id in ids {
            let Some(spec) = find_vision_model(id) else {
                continue;
            };
            if let Ok(failed) = failed_model_cache().lock() {
                if failed.contains(spec.id) {
                    continue;
                }
            }
            let path = dir.join(spec.filename);
            if !is_valid_onnx_file(&path) {
                continue;
            }
            match get_cached_plan(spec, &path) {
                Ok(plan) => {
                    let state = match tract_onnx::tract_core::runtime::Runnable::spawn(&plan) {
                        Ok(s) => s,
                        Err(e) => {
                            eprintln!("Vision model '{}' state init skipped: {e}", spec.id);
                            if let Ok(mut failed) = failed_model_cache().lock() {
                                failed.insert(spec.id.to_string());
                            }
                            continue;
                        }
                    };
                    let input_tensor = match Tensor::zero::<f32>(&[1, 3, spec.input_h, spec.input_w]) {
                        Ok(t) => Arc::new(t),
                        Err(e) => {
                            eprintln!("Vision model '{}' scratch tensor skipped: {e}", spec.id);
                            continue;
                        }
                    };
                    let yolox_grid = if spec.kind == VisionModelKind::YoloX {
                        Some(build_yolox_grid(spec.input_w, spec.input_h))
                    } else {
                        None
                    };
                    models.push(ResolvedVisionModel {
                        spec,
                        yolox_grid,
                        scratch: Mutex::new(ModelScratch {
                            state,
                            input_tensor,
                        }),
                        failed: AtomicBool::new(false),
                    });
                }
                Err(e) => {
                    eprintln!("Vision model '{}' skipped: {e}", spec.id);
                    if let Ok(mut failed) = failed_model_cache().lock() {
                        failed.insert(spec.id.to_string());
                    }
                }
            }
        }

        Ok(Self {
            models,
            is_auto_mode: normalize_subject_mode(subject_mode) == "auto",
        })
    }

    #[cfg(not(feature = "vision-onnx"))]
    pub fn load(_subject_mode: &str, _model_tier: &str) -> Result<Self> {
        Ok(Self {})
    }

    pub fn is_empty(&self) -> bool {
        #[cfg(feature = "vision-onnx")]
        {
            self.models.is_empty()
        }
        #[cfg(not(feature = "vision-onnx"))]
        {
            true
        }
    }

    #[cfg(feature = "vision-onnx")]
    pub fn infer_on_rgb_frame(
        &self,
        rgb: &[u8],
        src_w: usize,
        src_h: usize,
    ) -> (Vec<VisionDetection>, Vec<&'static str>) {
        let mut all_dets = Vec::new();
        let mut active_ids = Vec::with_capacity(self.models.len());

        for model in &self.models {
            if model.failed.load(Ordering::Relaxed) {
                continue;
            }
            match run_resolved_model_on_rgb(model, rgb, src_w, src_h) {
                Ok(dets) => {
                    active_ids.push(model.spec.id);
                    let high_conf_human_face = self.is_auto_mode
                        && model.spec.kind == VisionModelKind::YuNet
                        && dets.iter().any(|d| d.score >= 0.75);
                    all_dets.extend(dets);
                    if high_conf_human_face {
                        break;
                    }
                }
                Err(e) => {
                    model.failed.store(true, Ordering::Relaxed);
                    eprintln!("Vision model '{}' skipped: {e}", model.spec.id);
                    if let Ok(mut failed) = failed_model_cache().lock() {
                        failed.insert(model.spec.id.to_string());
                    }
                }
            }
        }

        (all_dets, active_ids)
    }

    #[cfg(not(feature = "vision-onnx"))]
    pub fn infer_on_rgb_frame(
        &self,
        _rgb: &[u8],
        _src_w: usize,
        _src_h: usize,
    ) -> (Vec<VisionDetection>, Vec<&'static str>) {
        (Vec::new(), Vec::new())
    }
}

#[cfg(feature = "vision-onnx")]
fn run_resolved_model_on_rgb(
    model: &ResolvedVisionModel,
    rgb: &[u8],
    src_w: usize,
    src_h: usize,
) -> Result<Vec<VisionDetection>> {
    let spec = model.spec;
    let mut dets = Vec::new();
    let mut scratch = model
        .scratch
        .lock()
        .map_err(|_| KanalCastError::Media("Vision model scratch lock poisoned.".into()))?;

    let (swap_rb, normalize_0_1, pad_value, label) = match spec.kind {
        VisionModelKind::YuNet => (true, false, 0.0, "YuNet"),
        VisionModelKind::YoloX => (true, false, 114.0, "YOLOX"),
        VisionModelKind::AnimeHeadYolo => (false, true, 114.0 / 255.0, "AnimeHead"),
    };

    // Mutate the pre-allocated `[1, 3, H, W]` input tensor in place so per-frame preprocessing
    // performs zero heap allocations.
    let scale = {
        let tensor_mut = Arc::make_mut(&mut scratch.input_tensor);
        let mut plain = tensor_mut
            .try_as_plain_ram_mut()
            .map_err(|e| KanalCastError::Media(format!("{label} scratch plain err: {e}")))?;
        let slice = plain
            .as_slice_mut::<f32>()
            .map_err(|e| KanalCastError::Media(format!("{label} scratch slice err: {e}")))?;
        let (sc, _, _) = preprocess_letterbox_nchw_into(
            rgb,
            (src_w, src_h),
            (spec.input_w, spec.input_h),
            swap_rb,
            normalize_0_1,
            pad_value,
            slice,
        );
        sc
    };

    let input_val: TValue = TValue::from_const(Arc::clone(&scratch.input_tensor));
    let outputs = scratch
        .state
        .run(tvec!(input_val))
        .map_err(|e| KanalCastError::Media(format!("{label} run err: {e}")))?;

    match spec.kind {
        VisionModelKind::YuNet => {
            let mut borrowed_blobs: Vec<Cow<'_, [f32]>> = Vec::with_capacity(outputs.len());
            for tv in &outputs {
                borrowed_blobs.push(tvalue_borrow_f32(tv)?);
            }
            let mut refs: Vec<(&[f32], &[usize])> = Vec::with_capacity(outputs.len());
            for (i, tv) in outputs.iter().enumerate() {
                refs.push((borrowed_blobs[i].as_ref(), tv.shape()));
            }
            dets.extend(decode_yunet_outputs(
                &refs,
                spec.input_w,
                spec.input_h,
                scale,
                src_w,
                src_h,
                0.50,
            ));
        }
        VisionModelKind::YoloX => {
            if let Some(first) = outputs.first() {
                let sl = tvalue_borrow_f32(first)?;
                if let Some(ref grid) = model.yolox_grid {
                    dets.extend(decode_yolox_output_with_grid(
                        sl.as_ref(),
                        first.shape(),
                        grid,
                        (src_w, src_h),
                        scale,
                        0.34,
                    ));
                } else {
                    dets.extend(decode_yolox_output(
                        sl.as_ref(),
                        first.shape(),
                        (spec.input_w, spec.input_h),
                        (src_w, src_h),
                        scale,
                        0.34,
                    ));
                }
            }
        }
        VisionModelKind::AnimeHeadYolo => {
            if let Some(first) = outputs.first() {
                let sl = tvalue_borrow_f32(first)?;
                dets.extend(decode_anime_head_yolo_letterbox(
                    sl.as_ref(),
                    first.shape(),
                    (src_w, src_h),
                    scale,
                    0.32,
                ));
            }
        }
    }
    Ok(dets)
}

pub fn infer_on_rgb_frame(
    rgb: &[u8],
    src_w: usize,
    src_h: usize,
    subject_mode: &str,
    model_tier: &str,
) -> Result<(Vec<VisionDetection>, Vec<&'static str>)> {
    let session = VisionSession::load(subject_mode, model_tier)?;
    Ok(session.infer_on_rgb_frame(rgb, src_w, src_h))
}

