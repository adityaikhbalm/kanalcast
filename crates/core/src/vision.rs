use crate::config::{atomic_rename_with_retry, data_dir, AppConfig};
use crate::error::{KanalCastError, Result};
use crate::http::download_client;
use crate::models::{VisionDownloadProgress, VisionModelInfo, VisionStatus};
use crate::path_safety::TempFileGuard;
use crate::process_guard::BackgroundConcurrency;
use sha2::{Digest, Sha256};
#[cfg(feature = "vision-onnx")]
use std::borrow::Cow;
#[cfg(feature = "vision-onnx")]
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
#[cfg(feature = "vision-onnx")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "vision-onnx")]
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
#[cfg(feature = "vision-onnx")]
use std::time::{Instant, SystemTime};
use tokio::io::AsyncWriteExt;
#[cfg(feature = "vision-onnx")]
use tract_onnx::prelude::*;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisionModelKind {
    YuNet,
    YoloX,
    AnimeHeadYolo,
}

#[derive(Debug, Clone)]
pub struct VisionModelSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub tier: &'static str,
    pub size_mb: u32,
    pub license: &'static str,
    pub filename: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub input_w: usize,
    pub input_h: usize,
    pub kind: VisionModelKind,
}

pub const VISION_MODELS: &[VisionModelSpec] = &[
    VisionModelSpec {
        id: "yunet_face",
        label: "YuNet Face + Landmarks (~0.2 MB)",
        category: "human_animal",
        tier: "all",
        size_mb: 1,
        license: "MIT",
        filename: "face_detection_yunet_2023mar.onnx",
        url: "https://huggingface.co/opencv/face_detection_yunet/resolve/main/face_detection_yunet_2023mar.onnx",
        sha256: "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4",
        input_w: 640,
        input_h: 640,
        kind: VisionModelKind::YuNet,
    },
    VisionModelSpec {
        id: "yolox_nano",
        label: "YOLOX Nano - Human & Animals (~3.5 MB)",
        category: "human_animal",
        tier: "light",
        size_mb: 4,
        license: "Apache-2.0",
        filename: "yolox_nano.onnx",
        url: "https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_nano.onnx",
        sha256: "c789161ed43c8269fcd4e67c67eeeb4e80c622da2eb296a20bc6007bd18a0b7d",
        input_w: 416,
        input_h: 416,
        kind: VisionModelKind::YoloX,
    },
    VisionModelSpec {
        id: "yolox_s",
        label: "YOLOX S - Human & Animals (~34 MB)",
        category: "human_animal",
        tier: "medium",
        size_mb: 34,
        license: "Apache-2.0",
        filename: "object_detection_yolox_2022nov.onnx",
        url: "https://huggingface.co/opencv/object_detection_yolox/resolve/main/object_detection_yolox_2022nov.onnx",
        sha256: "c5c2d13e59ae883e6af3b45daea64af4833a4951c92d116ec270d9ddbe998063",
        input_w: 640,
        input_h: 640,
        kind: VisionModelKind::YoloX,
    },
    VisionModelSpec {
        id: "yolox_m",
        label: "YOLOX M - Human & Animals (~97 MB)",
        category: "human_animal",
        tier: "heavy",
        size_mb: 97,
        license: "Apache-2.0",
        filename: "yolox_m.onnx",
        url: "https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_m.onnx",
        sha256: "21ff6cfdeb53b013bac2249599e55f00bff3cfdfdab37ed7a4620818c1d15b3f",
        input_w: 640,
        input_h: 640,
        kind: VisionModelKind::YoloX,
    },
    VisionModelSpec {
        id: "anime_head_n",
        label: "Anime Head v2.0 Nano - 2D/3D Light (~12 MB)",
        category: "anime_character",
        tier: "light",
        size_mb: 12,
        license: "MIT",
        filename: "head_detect_v2.0_n.onnx",
        url: "https://huggingface.co/deepghs/anime_head_detection/resolve/main/head_detect_v2.0_n/model.onnx",
        sha256: "69b069d15c9b97e0d7e6db33ac1c3fd480b1be67b078922c29beacfac81ad9ac",
        input_w: 640,
        input_h: 640,
        kind: VisionModelKind::AnimeHeadYolo,
    },
    VisionModelSpec {
        id: "anime_head_s",
        label: "Anime Head v2.0 Small - 2D/3D Medium (~43 MB)",
        category: "anime_character",
        tier: "medium",
        size_mb: 43,
        license: "MIT",
        filename: "head_detect_v2.0_s.onnx",
        url: "https://huggingface.co/deepghs/anime_head_detection/resolve/main/head_detect_v2.0_s/model.onnx",
        sha256: "6679f9b71192298bbf174d82e9e5581c3237b0c3dc67deace7cdbf686b070a00",
        input_w: 640,
        input_h: 640,
        kind: VisionModelKind::AnimeHeadYolo,
    },
    VisionModelSpec {
        id: "anime_head_m",
        label: "Anime Head v2.0 Medium - 2D/3D Heavy (~99 MB)",
        category: "anime_character",
        tier: "heavy",
        size_mb: 99,
        license: "MIT",
        filename: "head_detect_v2.0_m.onnx",
        url: "https://huggingface.co/deepghs/anime_head_detection/resolve/main/head_detect_v2.0_m/model.onnx",
        sha256: "2cecb8d89d38d8902b27d232ff3b69b30ce83d8621fa3f80940b89f5c412e3dd",
        input_w: 640,
        input_h: 640,
        kind: VisionModelKind::AnimeHeadYolo,
    },
];

pub fn find_vision_model(id: &str) -> Option<&'static VisionModelSpec> {
    let key = id.trim();
    VISION_MODELS
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(key))
}

pub fn normalize_subject_mode(mode: &str) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "human_animal" | "human" | "animal" => "human_animal",
        "anime_character" | "anime" | "2d" | "3d" | "2d_3d" => "anime_character",
        _ => "auto",
    }
}

pub fn normalize_model_tier(tier: &str) -> &'static str {
    match tier.trim().to_ascii_lowercase().as_str() {
        "medium" | "sedang" | "small" => "medium",
        "heavy" | "berat" | "large" => "heavy",
        _ => "light",
    }
}

pub fn required_model_ids(subject_mode: &str, tier: &str) -> Vec<&'static str> {
    let mode = normalize_subject_mode(subject_mode);
    let tier = normalize_model_tier(tier);
    let yolox_id = match tier {
        "medium" => "yolox_s",
        "heavy" => "yolox_m",
        _ => "yolox_nano",
    };
    let anime_id = match tier {
        "medium" => "anime_head_s",
        "heavy" => "anime_head_m",
        _ => "anime_head_n",
    };
    match mode {
        "human_animal" => vec!["yunet_face", yolox_id],
        "anime_character" => vec![anime_id],
        _ => vec!["yunet_face", yolox_id, anime_id],
    }
}

pub fn vision_models_dir() -> Result<PathBuf> {
    let dir = data_dir()?.join("vision").join("models");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn is_valid_onnx_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.len() >= 100 * 1024)
        .unwrap_or(false)
}

pub fn inspect_vision_status(cfg: &AppConfig) -> VisionStatus {
    let subject_mode = normalize_subject_mode(&cfg.vision_subject_mode).to_string();
    let model_tier = normalize_model_tier(&cfg.vision_model_tier).to_string();
    let models_dir_pb = vision_models_dir().ok();
    let models_dir = models_dir_pb
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    let mut installed_ids = Vec::new();
    let mut models = Vec::with_capacity(VISION_MODELS.len());
    for spec in VISION_MODELS {
        let full_path = models_dir_pb.as_ref().map(|d| d.join(spec.filename));
        let installed = full_path
            .as_ref()
            .map(|p| is_valid_onnx_file(p))
            .unwrap_or(false);
        if installed {
            installed_ids.push(spec.id);
        }
        models.push(VisionModelInfo {
            id: spec.id.to_string(),
            label: spec.label.to_string(),
            category: spec.category.to_string(),
            tier: spec.tier.to_string(),
            size_mb: spec.size_mb,
            license: spec.license.to_string(),
            installed,
            path: if installed {
                full_path
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
            } else {
                String::new()
            },
        });
    }

    let req = required_model_ids(&subject_mode, &model_tier);
    let ready_for_active = req.iter().any(|id| installed_ids.contains(id));

    VisionStatus {
        subject_mode,
        model_tier,
        ready_for_active,
        models_dir,
        models,
    }
}

async fn download_onnx_with_progress<F>(
    client: &reqwest::Client,
    spec: &VisionModelSpec,
    dest: &Path,
    mut on_progress: F,
) -> Result<()>
where
    F: FnMut(VisionDownloadProgress),
{
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part_path = dest.with_extension(format!("onnx.{}.part", Uuid::new_v4()));
    let mut part_guard = TempFileGuard::new(part_path.clone());
    let max_bytes: u64 = ((spec.size_mb as u64).max(16) * 2).max(256) * 1_048_576;
    let mut resp = client.get(spec.url).send().await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(KanalCastError::PlatformApi {
            platform: "vision_download".into(),
            message: format!("Download failed ({status}) for {}", spec.id),
        });
    }

    let total_bytes = resp
        .content_length()
        .unwrap_or((spec.size_mb as u64) * 1_048_576);
    if total_bytes > max_bytes {
        return Err(KanalCastError::Media(format!(
            "Vision model '{}' exceeds safety download limit.",
            spec.id
        )));
    }
    let mut file = tokio::fs::File::create(&part_path).await?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_reported_pct: u8 = 255;

    while let Some(chunk) = resp.chunk().await? {
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > max_bytes {
            drop(file);
            return Err(KanalCastError::Media(format!(
                "Vision model '{}' download exceeded safety limit.",
                spec.id
            )));
        }
        file.write_all(&chunk).await?;
        hasher.update(&chunk);
        let pct = downloaded
            .saturating_mul(100)
            .checked_div(total_bytes)
            .unwrap_or(0)
            .min(100) as u8;
        if pct != last_reported_pct {
            last_reported_pct = pct;
            on_progress(VisionDownloadProgress {
                model_id: spec.id.to_string(),
                stage: spec.label.to_string(),
                percent: pct,
                downloaded_mb: (downloaded as f64) / 1_048_576.0,
                total_mb: (total_bytes as f64) / 1_048_576.0,
            });
        }
    }
    file.flush().await?;
    file.sync_all().await?;
    drop(file);

    let actual_hex = hex::encode(hasher.finalize());
    if !actual_hex.eq_ignore_ascii_case(spec.sha256) {
        return Err(KanalCastError::Media(format!(
            "SHA-256 verification failed for {}: expected {}, got {actual_hex}",
            spec.id, spec.sha256
        )));
    }
    let part_clone = part_path.clone();
    let dest_clone = dest.to_path_buf();
    tokio::task::spawn_blocking(move || atomic_rename_with_retry(&part_clone, &dest_clone))
        .await
        .map_err(|e| KanalCastError::Media(format!("Vision model rename worker failed: {e}")))??;
    part_guard.disarm();
    Ok(())
}

pub async fn download_vision_model<F>(model_id: &str, mut on_progress: F) -> Result<PathBuf>
where
    F: FnMut(VisionDownloadProgress),
{
    let spec = find_vision_model(model_id).ok_or_else(|| {
        KanalCastError::Config(format!("Unknown vision ONNX model '{model_id}'."))
    })?;
    let dest = vision_models_dir()?.join(spec.filename);
    if is_valid_onnx_file(&dest) {
        on_progress(VisionDownloadProgress {
            model_id: spec.id.to_string(),
            stage: spec.label.to_string(),
            percent: 100,
            downloaded_mb: spec.size_mb as f64,
            total_mb: spec.size_mb as f64,
        });
        return Ok(dest);
    }
    let client = download_client();
    download_onnx_with_progress(&client, spec, &dest, on_progress).await?;
    #[cfg(feature = "vision-onnx")]
    {
        if let Ok(mut cache) = model_cache().lock() {
            cache.retain(|entry| entry.key.id != spec.id);
        }
        if let Ok(mut failed) = failed_model_cache().lock() {
            failed.remove(spec.id);
        }
    }
    Ok(dest)
}

pub async fn download_vision_pack<F>(
    subject_mode: &str,
    tier: &str,
    mut on_progress: F,
) -> Result<Vec<String>>
where
    F: FnMut(VisionDownloadProgress),
{
    let _permit = BackgroundConcurrency::global().acquire_network_io().await;
    let ids = required_model_ids(subject_mode, tier);
    let mut installed_paths = Vec::with_capacity(ids.len());
    for id in ids {
        let path = download_vision_model(id, &mut on_progress).await?;
        installed_paths.push(path.to_string_lossy().into_owned());
    }
    Ok(installed_paths)
}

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

pub fn delete_vision_model(model_id: &str) -> Result<bool> {
    let spec = find_vision_model(model_id).ok_or_else(|| {
        KanalCastError::Config(format!("Unknown vision ONNX model '{model_id}'."))
    })?;
    let dir = vision_models_dir()?;
    let dest = dir.join(spec.filename);
    #[cfg(feature = "vision-onnx")]
    {
        if let Ok(mut cache) = model_cache().lock() {
            cache.retain(|entry| entry.key.id != spec.id);
        }
        if let Ok(mut failed) = failed_model_cache().lock() {
            failed.remove(spec.id);
        }
    }
    let stem = spec.filename.strip_suffix(".onnx").unwrap_or(spec.filename);
    let part_prefix = format!("{stem}.onnx.");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let fname = ent.file_name();
            let s = fname.to_string_lossy();
            if s.starts_with(&part_prefix) && s.ends_with(".part") {
                let _ = std::fs::remove_file(ent.path());
            }
        }
    }
    if dest.exists() {
        std::fs::remove_file(&dest)?;
        return Ok(true);
    }
    Ok(false)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_models_match_subject_mode_and_tiers() {
        assert_eq!(
            required_model_ids("auto", "light"),
            vec!["yunet_face", "yolox_nano", "anime_head_n"]
        );
        assert_eq!(
            required_model_ids("human_animal", "medium"),
            vec!["yunet_face", "yolox_s"]
        );
        assert_eq!(
            required_model_ids("anime_character", "heavy"),
            vec!["anime_head_m"]
        );
    }

    #[test]
    fn nms_keeps_highest_scoring_overlapping_box_and_distinct_kinds() {
        let dets = vec![
            VisionDetection {
                x1_norm: 0.1,
                y1_norm: 0.1,
                x2_norm: 0.4,
                y2_norm: 0.5,
                focus_x_norm: 0.25,
                focus_y_norm: 0.3,
                score: 0.65,
                class_id: 0,
                kind: DetectionKind::AnimeHead,
                mouth_x_norm: None,
                mouth_y_norm: None,
            },
            VisionDetection {
                x1_norm: 0.12,
                y1_norm: 0.11,
                x2_norm: 0.39,
                y2_norm: 0.49,
                focus_x_norm: 0.255,
                focus_y_norm: 0.3,
                score: 0.91,
                class_id: 0,
                kind: DetectionKind::AnimeHead,
                mouth_x_norm: None,
                mouth_y_norm: None,
            },
            VisionDetection {
                x1_norm: 0.12,
                y1_norm: 0.11,
                x2_norm: 0.39,
                y2_norm: 0.49,
                focus_x_norm: 0.255,
                focus_y_norm: 0.3,
                score: 0.78,
                class_id: 0,
                kind: DetectionKind::HumanFace,
                mouth_x_norm: Some(0.25),
                mouth_y_norm: Some(0.42),
            },
        ];
        let kept = nms_detections(dets, 0.45);
        assert_eq!(kept.len(), 2);
        assert!((kept[0].score - 0.91).abs() < 1e-4);
    }

    #[test]
    fn decode_anime_head_yolo_parses_channel_first_tensor() {
        // Shape [1, 5, 2]: two anchor columns.
        let data = vec![
            160.0, 500.0, // cx
            200.0, 300.0, // cy
            120.0, 100.0, // w
            120.0, 100.0, // h
            0.88, 0.12, // score
        ];
        let dets = decode_anime_head_yolo_output(&data, &[1, 5, 2], 640, 640, 0.3);
        assert_eq!(dets.len(), 1);
        assert!((dets[0].focus_x_norm - 0.25).abs() < 1e-3);
        assert!(matches!(dets[0].kind, DetectionKind::AnimeHead));
    }

    #[test]
    fn decode_yunet_outputs_maps_letterboxed_face_and_mouth_to_normalized_coords() {
        let iw = 640usize;
        let ih = 640usize;
        let g8 = (iw / 8) * (ih / 8); // 6400
        let g16 = (iw / 16) * (ih / 16); // 1600
        let g32 = (iw / 32) * (ih / 32); // 400

        let mut cls8 = vec![0.0_f32; g8];
        let mut obj8 = vec![0.0_f32; g8];
        let mut bbox8 = vec![0.0_f32; g8 * 4];
        let mut kps8 = vec![0.0_f32; g8 * 10];
        let cls16 = vec![0.0_f32; g16];
        let obj16 = vec![0.0_f32; g16];
        let bbox16 = vec![0.0_f32; g16 * 4];
        let kps16 = vec![0.0_f32; g16 * 10];
        let cls32 = vec![0.0_f32; g32];
        let obj32 = vec![0.0_f32; g32];
        let bbox32 = vec![0.0_f32; g32 * 4];
        let kps32 = vec![0.0_f32; g32 * 10];

        // Put a confident face at stride-8 cell (row=20, col=16) -> pixel center (128, 160)
        // inside a letterboxed 640x360 frame (scale = 1.0, norm_w = 640, norm_h = 360).
        let idx = 20 * 80 + 16;
        cls8[idx] = 0.90;
        obj8[idx] = 0.90;
        bbox8[idx * 4] = 0.0;
        bbox8[idx * 4 + 1] = 0.0;
        bbox8[idx * 4 + 2] = (64.0_f32 / 8.0).ln();
        bbox8[idx * 4 + 3] = (80.0_f32 / 8.0).ln();
        kps8[idx * 10 + 6] = -1.0;
        kps8[idx * 10 + 7] = 2.5;
        kps8[idx * 10 + 8] = 1.0;
        kps8[idx * 10 + 9] = 2.5;

        let s8_1 = [1, g8, 1];
        let s16_1 = [1, g16, 1];
        let s32_1 = [1, g32, 1];
        let s8_4 = [1, g8, 4];
        let s16_4 = [1, g16, 4];
        let s32_4 = [1, g32, 4];
        let s8_10 = [1, g8, 10];
        let s16_10 = [1, g16, 10];
        let s32_10 = [1, g32, 10];
        let blobs: Vec<(&[f32], &[usize])> = vec![
            (&cls8, &s8_1),
            (&cls16, &s16_1),
            (&cls32, &s32_1),
            (&obj8, &s8_1),
            (&obj16, &s16_1),
            (&obj32, &s32_1),
            (&bbox8, &s8_4),
            (&bbox16, &s16_4),
            (&bbox32, &s32_4),
            (&kps8, &s8_10),
            (&kps16, &s16_10),
            (&kps32, &s32_10),
        ];
        let dets = decode_yunet_outputs(&blobs, iw, ih, 1.0, 640, 360, 0.5);
        assert_eq!(dets.len(), 1);
        assert!((dets[0].focus_x_norm - 0.20).abs() < 1e-2);
        assert!((dets[0].mouth_x_norm.unwrap() - 0.20).abs() < 1e-2);
        assert!((dets[0].mouth_y_norm.unwrap() - (180.0 / 360.0)).abs() < 1e-2);
    }

    #[test]
    fn decode_yolox_prioritizes_animal_and_person_boxes() {
        // Shape [1, 3549, 85] for 416x416 strides 8, 16, 32 (2704 + 676 + 169).
        let anchors = 3549usize;
        let mut data = vec![0.0_f32; anchors * 85];
        // Put a cat (COCO class 15) near grid cell (gx=26, gy=15) at stride 8 (pixel x=208, y=120).
        let i = 15 * 52 + 26;
        data[i * 85 + 2] = (80.0_f32 / 8.0).ln();
        data[i * 85 + 3] = (80.0_f32 / 8.0).ln();
        data[i * 85 + 4] = 0.90;
        data[i * 85 + 5 + 15] = 0.92;

        let scale = 416.0_f32 / 640.0_f32;
        let dets = decode_yolox_output(&data, &[1, anchors, 85], (416, 416), (640, 360), scale, 0.35);
        assert_eq!(dets.len(), 1);
        assert!(matches!(dets[0].kind, DetectionKind::Animal));
        assert!((dets[0].focus_x_norm - 0.5).abs() < 0.03);
    }

    #[test]
    fn decode_anime_head_yolo_letterbox_unmaps_16x9_without_vertical_squash() {
        // 640x360 letterboxed top-left into 640x640 -> scale = 1.0, active region y in [0, 360].
        let data = vec![
            320.0, // cx -> 0.5 of 640
            180.0, // cy -> 0.5 of 360 (must NOT divide by 640!)
            64.0,  // w
            72.0,  // h
            0.91,  // score
        ];
        let dets = decode_anime_head_yolo_letterbox(&data, &[1, 5, 1], (640, 360), 1.0, 0.3);
        assert_eq!(dets.len(), 1);
        assert!((dets[0].focus_x_norm - 0.5).abs() < 1e-3);
        assert!((dets[0].focus_y_norm - 0.5).abs() < 1e-3);
    }
}
