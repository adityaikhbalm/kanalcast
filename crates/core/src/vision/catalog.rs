use crate::config::{atomic_rename_with_retry, data_dir, AppConfig};
use crate::error::{KanalCastError, Result};
use crate::http::download_client;
use crate::models::{VisionDownloadProgress, VisionModelInfo, VisionStatus};
use crate::path_safety::TempFileGuard;
use crate::process_guard::BackgroundConcurrency;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;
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

pub(super) fn is_valid_onnx_file(path: &Path) -> bool {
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
    super::inference::evict_model_from_cache(spec.id);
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


pub fn delete_vision_model(model_id: &str) -> Result<bool> {
    let spec = find_vision_model(model_id).ok_or_else(|| {
        KanalCastError::Config(format!("Unknown vision ONNX model '{model_id}'."))
    })?;
    let dir = vision_models_dir()?;
    let dest = dir.join(spec.filename);
    super::inference::evict_model_from_cache(spec.id);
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

