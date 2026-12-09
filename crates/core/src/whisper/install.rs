use crate::config::{data_dir, AppConfig, SecretKey, SecretStore};
use crate::error::{KanalCastError, Result};
use crate::http::{download_client, is_localhost_url, validate_outbound_api_base_url};
use crate::models::{WhisperOfflineModelInfo, WhisperStatus};
use crate::path_safety::TempFileGuard;
use crate::process_guard::BackgroundConcurrency;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

const MAX_ZIP_ENTRY_BYTES: u64 = 150 * 1024 * 1024;
const MAX_ZIP_TOTAL_BYTES: u64 = 300 * 1024 * 1024;

/// Pinned official `ggml-org/whisper.cpp` Windows release archives with verified SHA-256 digests.
const PINNED_WIN_X64_ZIP: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip";
const PINNED_WIN_X64_SHA256: &str =
    "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b";
const PINNED_WIN_ARM64_ZIP: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cpu-arm64.zip";
const PINNED_WIN_ARM64_SHA256: &str =
    "4e522946827dcbc517d3cd7ee8d6cfe760e8143076924ac8513622694aa3ccfd";

#[derive(Debug, Clone)]
pub struct OfflineModelSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub filename: &'static str,
    pub size_mb: u32,
    pub url: &'static str,
    pub sha256: &'static str,
}

pub const OFFLINE_MODELS: &[OfflineModelSpec] = &[
    OfflineModelSpec {
        id: "large-v3-turbo-q5_0",
        label: "Large v3 Turbo Q5 (~547 MB) - Best Multilingual & Indonesian",
        filename: "ggml-large-v3-turbo-q5_0.bin",
        size_mb: 547,
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
    OfflineModelSpec {
        id: "small-q5_1",
        label: "Small Q5 (~190 MB) - Lightweight & Fast",
        filename: "ggml-small-q5_1.bin",
        size_mb: 190,
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    },
    OfflineModelSpec {
        id: "base",
        label: "Base (~142 MB) - Ultra-Light Draft",
        filename: "ggml-base.bin",
        size_mb: 142,
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
        sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
    },
];

#[derive(Debug, Clone, Serialize)]
pub struct WhisperDownloadProgress {
    pub stage: String,
    pub percent: u8,
    pub downloaded_mb: f64,
    pub total_mb: f64,
}

pub fn find_offline_model(model_id: &str) -> Option<&'static OfflineModelSpec> {
    let key = model_id.trim();
    OFFLINE_MODELS.iter().find(|m| m.id.eq_ignore_ascii_case(key))
}

pub fn whisper_root_dir() -> Result<PathBuf> {
    let dir = data_dir()?.join("whisper");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn whisper_bin_dir() -> Result<PathBuf> {
    let dir = whisper_root_dir()?.join("bin");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn whisper_models_dir() -> Result<PathBuf> {
    let dir = whisper_root_dir()?.join("models");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn detect_whisper_cli() -> Option<PathBuf> {
    let managed_names: &[&str] = if cfg!(windows) {
        &["whisper-cli.exe", "main.exe"]
    } else {
        &["whisper-cli", "whisper"]
    };

    if let Ok(bin_dir) = whisper_bin_dir() {
        for name in managed_names {
            let p = bin_dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    // On system PATH, only match explicit `whisper-cli` (never generic `main.exe`).
    let path_names: &[&str] = if cfg!(windows) {
        &["whisper-cli.exe"]
    } else {
        &["whisper-cli"]
    };

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in path_names {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub fn model_file_path(spec: &OfflineModelSpec) -> Result<PathBuf> {
    Ok(whisper_models_dir()?.join(spec.filename))
}

pub(super) fn is_valid_model_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.len() > 1_000_000)
        .unwrap_or(false)
}

/// Computes live Whisper readiness for both offline (`whisper.cpp`) and online API modes.
pub fn whisper_status(cfg: &AppConfig) -> WhisperStatus {
    let mode = if cfg.whisper_mode.eq_ignore_ascii_case("online") {
        "online".to_string()
    } else {
        "offline".to_string()
    };

    let engine = detect_whisper_cli();
    let engine_installed = engine.is_some();
    let engine_path = engine
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    let active_spec = find_offline_model(&cfg.whisper_offline_model).unwrap_or(&OFFLINE_MODELS[0]);
    let models_dir = whisper_models_dir().ok();

    let mut models = Vec::with_capacity(OFFLINE_MODELS.len());
    let mut active_model_installed = false;
    for spec in OFFLINE_MODELS {
        let installed = models_dir
            .as_ref()
            .map(|d| is_valid_model_file(&d.join(spec.filename)))
            .unwrap_or(false);
        if spec.id == active_spec.id {
            active_model_installed = installed;
        }
        models.push(WhisperOfflineModelInfo {
            id: spec.id.to_string(),
            label: spec.label.to_string(),
            filename: spec.filename.to_string(),
            size_mb: spec.size_mb,
            installed,
        });
    }

    let online_endpoint = resolve_online_whisper_url(cfg).ok();
    let online_is_local = online_endpoint
        .as_deref()
        .map(is_localhost_url)
        .unwrap_or(false);
    let online_has_key = SecretStore::whisper_api_key(cfg).is_some();
    let online_configured = online_endpoint.is_some() && (online_is_local || online_has_key);

    let ready = if mode == "online" {
        online_configured
    } else {
        engine_installed && active_model_installed
    };

    WhisperStatus {
        mode,
        ready,
        engine_installed,
        engine_path,
        active_model_id: active_spec.id.to_string(),
        active_model_installed,
        online_configured,
        models,
    }
}

/// Resolves the online OpenAI-compatible `/audio/transcriptions` URL.
/// Uses dedicated `whisper_base_url` first. Inherits `llm_base_url` ONLY when the active
/// `llm_provider` is `openai_compatible` AND no dedicated `WHISPER_API_KEY` is configured
/// (preventing a dedicated OpenAI `WHISPER_API_KEY` from being sent to an unrelated LLM proxy).
pub fn resolve_online_whisper_url(cfg: &AppConfig) -> Result<String> {
    let raw = if !cfg.whisper_base_url.trim().is_empty() {
        cfg.whisper_base_url.trim()
    } else if cfg.llm_provider.eq_ignore_ascii_case("openai_compatible")
        && !cfg.llm_base_url.trim().is_empty()
        && SecretStore::get(SecretKey::WhisperApiKey).is_none()
    {
        cfg.llm_base_url.trim()
    } else {
        ""
    };

    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok("https://api.openai.com/v1/audio/transcriptions".to_string());
    }
    let _validated = validate_outbound_api_base_url(trimmed, "Whisper Base URL")?;
    if trimmed.ends_with("/audio/transcriptions") {
        Ok(trimmed.to_string())
    } else {
        let root = trimmed
            .strip_suffix("/chat/completions")
            .unwrap_or(trimmed)
            .trim_end_matches('/');
        Ok(format!("{root}/audio/transcriptions"))
    }
}

/// Async variant of `resolve_online_whisper_url` that avoids blocking Tokio workers on `SecretStore`.
pub async fn resolve_online_whisper_url_async(cfg: &AppConfig) -> Result<String> {
    let raw = if !cfg.whisper_base_url.trim().is_empty() {
        cfg.whisper_base_url.trim().to_string()
    } else if cfg.llm_provider.eq_ignore_ascii_case("openai_compatible")
        && !cfg.llm_base_url.trim().is_empty()
        && SecretStore::get_async(SecretKey::WhisperApiKey)
            .await
            .is_none()
    {
        cfg.llm_base_url.trim().to_string()
    } else {
        String::new()
    };

    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok("https://api.openai.com/v1/audio/transcriptions".to_string());
    }
    let _validated = validate_outbound_api_base_url(trimmed, "Whisper Base URL")?;
    if trimmed.ends_with("/audio/transcriptions") {
        Ok(trimmed.to_string())
    } else {
        let root = trimmed
            .strip_suffix("/chat/completions")
            .unwrap_or(trimmed)
            .trim_end_matches('/');
        Ok(format!("{root}/audio/transcriptions"))
    }
}

fn pinned_windows_engine_zip() -> (&'static str, &'static str) {
    if cfg!(target_arch = "aarch64") {
        (PINNED_WIN_ARM64_ZIP, PINNED_WIN_ARM64_SHA256)
    } else {
        (PINNED_WIN_X64_ZIP, PINNED_WIN_X64_SHA256)
    }
}

async fn download_file_with_progress<F>(
    client: &reqwest::Client,
    url: &str,
    expected_sha256: &str,
    dest: &Path,
    stage: &str,
    mut on_progress: F,
) -> Result<()>
where
    F: FnMut(WhisperDownloadProgress),
{
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part_path = dest.with_extension(format!("{}.part", Uuid::new_v4()));
    let mut part_guard = crate::path_safety::TempFileGuard::new(part_path.clone());
    const MAX_WHISPER_DOWNLOAD_BYTES: u64 = 1024 * 1024 * 1024;
    let mut resp = client.get(url).send().await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(KanalCastError::PlatformApi {
            platform: "whisper_download".into(),
            message: format!("Download failed ({status}) for {url}"),
        });
    }

    let total_bytes = resp.content_length().unwrap_or(0);
    if total_bytes > MAX_WHISPER_DOWNLOAD_BYTES {
        return Err(KanalCastError::Media(format!(
            "Download '{stage}' exceeds 1 GiB safety limit."
        )));
    }
    let mut file = tokio::fs::File::create(&part_path).await?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_reported_pct: u8 = 255;

    while let Some(chunk) = resp.chunk().await? {
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded > MAX_WHISPER_DOWNLOAD_BYTES {
            drop(file);
            return Err(KanalCastError::Media(format!(
                "Download '{stage}' exceeded 1 GiB safety limit."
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
            on_progress(WhisperDownloadProgress {
                stage: stage.to_string(),
                percent: pct,
                downloaded_mb: (downloaded as f64) / 1_048_576.0,
                total_mb: (total_bytes as f64) / 1_048_576.0,
            });
        }
    }
    file.flush().await?;
    file.sync_all().await?;
    drop(file);

    let actual_sha256 = hex::encode(hasher.finalize());
    if !actual_sha256.eq_ignore_ascii_case(expected_sha256.trim()) {
        return Err(KanalCastError::Crypto(format!(
            "SHA-256 verification failed for '{stage}' download (expected {expected_sha256}, got {actual_sha256}). Refusing to install unverified file."
        )));
    }

    let part_clone = part_path.clone();
    let dest_clone = dest.to_path_buf();
    tokio::task::spawn_blocking(move || {
        crate::config::atomic_rename_with_retry(&part_clone, &dest_clone)
    })
    .await
    .map_err(|e| KanalCastError::Media(format!("Whisper install rename failed: {e}")))??;
    part_guard.disarm();
    Ok(())
}

fn extract_whisper_windows_zip(zip_path: &Path, dest_bin_dir: &Path) -> Result<()> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| KanalCastError::Media(format!("Failed to read whisper.cpp zip archive: {e}")))?;

    std::fs::create_dir_all(dest_bin_dir)?;
    let mut extracted_cli = false;
    let mut total_written: u64 = 0;

    if archive.len() > 256 {
        return Err(KanalCastError::Media(
            "whisper.cpp zip archive contains unexpectedly many entries.".into(),
        ));
    }

    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| KanalCastError::Media(format!("Failed to inspect zip entry: {e}")))?;
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        // Extract only safe basenames of `.exe` and `.dll` files into `whisper/bin/`.
        let raw_name = entry
            .name()
            .map_err(|e| KanalCastError::Media(format!("Failed to read zip entry name: {e}")))?
            .replace('\\', "/");
        let Some(base_name) = raw_name.rsplit('/').next() else {
            continue;
        };
        if base_name.is_empty() || base_name.contains("..") || base_name.contains(':') {
            continue;
        }
        let lower = base_name.to_ascii_lowercase();
        if !lower.ends_with(".exe") && !lower.ends_with(".dll") {
            continue;
        }
        if lower == "whisper-cli.exe" || lower == "main.exe" {
            extracted_cli = true;
        }
        let out_path = dest_bin_dir.join(base_name);
        let tmp_path = dest_bin_dir.join(format!(".{base_name}.{}.tmp", Uuid::new_v4()));
        let mut tmp_guard = crate::path_safety::TempFileGuard::new(tmp_path.clone());
        let written = {
            let mut out_file = std::fs::File::create(&tmp_path)?;
            let mut limited = entry.take(MAX_ZIP_ENTRY_BYTES + 1);
            let w = std::io::copy(&mut limited, &mut out_file)?;
            out_file.sync_all()?;
            w
        };
        if written > MAX_ZIP_ENTRY_BYTES {
            return Err(KanalCastError::Media(format!(
                "Zip entry '{base_name}' exceeded safety size limit."
            )));
        }
        total_written = total_written.saturating_add(written);
        if total_written > MAX_ZIP_TOTAL_BYTES {
            return Err(KanalCastError::Media(
                "whisper.cpp zip archive exceeded total extraction safety limit.".into(),
            ));
        }
        crate::config::atomic_rename_with_retry(&tmp_path, &out_path)?;
        tmp_guard.disarm();
    }

    if !extracted_cli {
        return Err(KanalCastError::Media(
            "whisper.cpp archive did not contain whisper-cli.exe".into(),
        ));
    }
    Ok(())
}

/// Downloads the offline `whisper.cpp` Windows runtime (if missing) and the selected GGML model.
pub async fn download_offline_bundle<F>(
    cfg: &AppConfig,
    model_id: &str,
    mut on_progress: F,
) -> Result<WhisperStatus>
where
    F: FnMut(WhisperDownloadProgress),
{
    let _permit = BackgroundConcurrency::global().acquire_network_io().await;
    let spec = find_offline_model(model_id).ok_or_else(|| {
        KanalCastError::Config(format!(
            "Unknown offline Whisper model '{model_id}'. Supported: large-v3-turbo-q5_0, small-q5_1, base."
        ))
    })?;

    let dl_http = download_client();

    if detect_whisper_cli().is_none() {
        if !cfg!(windows) {
            return Err(KanalCastError::Config(
                "Automatic binary download is built for Windows x64/ARM64. On Linux/macOS, install `whisper-cli` on PATH or use Online Whisper mode.".into(),
            ));
        }
        let (zip_url, zip_sha256) = pinned_windows_engine_zip();
        let tmp_zip = whisper_root_dir()?.join("whisper-bin.zip");
        let _zip_guard = TempFileGuard::new(tmp_zip.clone());
        download_file_with_progress(
            &dl_http,
            zip_url,
            zip_sha256,
            &tmp_zip,
            "engine",
            &mut on_progress,
        )
        .await?;
        let bin_dir = whisper_bin_dir()?;
        let zip_clone = tmp_zip.clone();
        tokio::task::spawn_blocking(move || extract_whisper_windows_zip(&zip_clone, &bin_dir))
            .await
            .map_err(|e| KanalCastError::Media(format!("Zip extract task failed: {e}")))??;
    }

    let model_dest = model_file_path(spec)?;
    if !is_valid_model_file(&model_dest) {
        download_file_with_progress(
            &dl_http,
            spec.url,
            spec.sha256,
            &model_dest,
            "model",
            &mut on_progress,
        )
        .await?;
    }

    on_progress(WhisperDownloadProgress {
        stage: "done".into(),
        percent: 100,
        downloaded_mb: spec.size_mb as f64,
        total_mb: spec.size_mb as f64,
    });

    let cfg_clone = cfg.clone();
    let status = tokio::task::spawn_blocking(move || whisper_status(&cfg_clone))
        .await
        .map_err(|e| KanalCastError::Media(format!("Whisper status worker failed: {e}")))?;
    Ok(status)
}

/// Removes a downloaded offline GGML model file to reclaim local disk space.
pub fn delete_offline_model(cfg: &AppConfig, model_id: &str) -> Result<WhisperStatus> {
    let spec = find_offline_model(model_id).ok_or_else(|| {
        KanalCastError::Config(format!("Unknown offline Whisper model '{model_id}'."))
    })?;
    let path = model_file_path(spec)?;
    if path.exists() {
        std::fs::remove_file(&path)?;
    }
    if let (Some(parent), Some(stem)) = (
        path.parent(),
        path.file_stem().and_then(|s| s.to_str()),
    ) {
        let prefix = format!("{stem}.");
        if let Ok(rd) = std::fs::read_dir(parent) {
            for ent in rd.flatten() {
                let name = ent.file_name();
                let s = name.to_string_lossy();
                if s.starts_with(&prefix) && s.ends_with(".part") {
                    let _ = std::fs::remove_file(ent.path());
                }
            }
        }
    }
    Ok(whisper_status(cfg))
}
