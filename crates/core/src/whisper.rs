use crate::captions::{format_cues_to_srt, parse_srt, SubtitleCue};
use crate::config::{data_dir, AppConfig, SecretKey, SecretStore};
use crate::error::{KanalCastError, Result};
use crate::http::{
    download_client, error_snippet, kanalcast_temp_dir, upload_client,
    validate_outbound_api_base_url,
};
use crate::media::MediaEngine;
use crate::models::{TranscriptResult, WhisperOfflineModelInfo, WhisperStatus, WordTimestamp};
use crate::process_guard::BackgroundConcurrency;
use crate::seo::is_localhost_url;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MAX_ZIP_ENTRY_BYTES: u64 = 150 * 1024 * 1024;
const MAX_ZIP_TOTAL_BYTES: u64 = 300 * 1024 * 1024;
const MAX_ONLINE_WHISPER_BYTES: usize = 25 * 1024 * 1024;

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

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

fn is_valid_model_file(path: &Path) -> bool {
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
        let _zip_guard = TempFileGuard(tmp_zip.clone());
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

/// Returns the sidecar `.words.json` path adjacent to an `.srt` file for word-level karaoke sync.
pub fn words_sidecar_path(srt_path: &Path) -> PathBuf {
    let mut os = srt_path.as_os_str().to_os_string();
    os.push(".words.json");
    PathBuf::from(os)
}

pub fn save_words_sidecar(srt_path: &Path, words: &[WordTimestamp]) -> Result<()> {
    if words.is_empty() {
        return Ok(());
    }
    let sidecar = words_sidecar_path(srt_path);
    crate::media::reject_unsafe_media_path(&sidecar, "subtitle sidecar")?;
    if std::fs::symlink_metadata(&sidecar)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(KanalCastError::Validation(
            "Refusing to write subtitle sidecar through a symlink.".into(),
        ));
    }
    if let Some(parent) = sidecar.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string(words)?;
    crate::config::atomic_write_file(&sidecar, json.as_bytes(), false)?;
    Ok(())
}

pub fn load_words_sidecar(srt_path: &Path) -> Option<Vec<WordTimestamp>> {
    let sidecar = words_sidecar_path(srt_path);
    let sym = std::fs::symlink_metadata(&sidecar).ok()?;
    if sym.file_type().is_symlink() {
        return None;
    }
    let meta = std::fs::metadata(&sidecar).ok()?;
    if !meta.is_file() || meta.len() > 5 * 1024 * 1024 {
        return None;
    }
    if let (Ok(srt_mtime), Ok(sidecar_mtime)) = (
        std::fs::metadata(srt_path).and_then(|m| m.modified()),
        meta.modified(),
    ) {
        if srt_mtime
            .duration_since(sidecar_mtime)
            .map(|d| d > std::time::Duration::from_secs(2))
            .unwrap_or(false)
        {
            return None;
        }
    }
    let raw = std::fs::read_to_string(&sidecar).ok()?;
    let words: Vec<WordTimestamp> = serde_json::from_str(&raw).ok()?;
    if words.is_empty() {
        None
    } else {
        Some(words)
    }
}

/// Transcribes video audio to timed `.srt` subtitles using either local offline `whisper.cpp`
/// or an online OpenAI-compatible Whisper API (Groq / OpenAI / custom), based on `cfg.whisper_mode`.
pub async fn transcribe_video_to_srt(video_path: &Path, cfg: &AppConfig) -> Result<String> {
    Ok(transcribe_video_detailed(video_path, cfg).await?.srt)
}

/// Transcribes video audio and extracts exact word-level timestamps whenever supported by
/// offline `whisper.cpp` (`-oj -ojf`) or online Groq/OpenAI (`verbose_json` + `word`).
pub async fn transcribe_video_detailed(
    video_path: &Path,
    cfg: &AppConfig,
) -> Result<TranscriptResult> {
    if cfg.whisper_mode.eq_ignore_ascii_case("online") {
        transcribe_video_online_detailed(video_path, cfg).await
    } else {
        transcribe_video_offline_detailed(video_path, cfg).await
    }
}

#[derive(serde::Deserialize)]
struct WhisperCppOutput {
    #[serde(default)]
    transcription: Vec<WhisperCppSegment>,
}

#[derive(serde::Deserialize)]
struct WhisperCppSegment {
    #[serde(default)]
    tokens: Vec<WhisperCppToken>,
}

#[derive(serde::Deserialize)]
struct WhisperCppToken {
    #[serde(default)]
    text: String,
    #[serde(default)]
    offsets: WhisperCppOffsets,
}

#[derive(Default, serde::Deserialize)]
struct WhisperCppOffsets {
    #[serde(default)]
    from: f64,
    #[serde(default)]
    to: f64,
}

fn extract_whisper_cpp_words(parsed: WhisperCppOutput) -> Vec<WordTimestamp> {
    let mut words = Vec::new();
    for seg in parsed.transcription {
        let mut cur_word = String::new();
        let mut cur_start: Option<f64> = None;
        let mut cur_end: f64 = 0.0;

        let flush = |words: &mut Vec<WordTimestamp>,
                     cur_word: &mut String,
                     cur_start: &mut Option<f64>,
                     cur_end: &mut f64| {
            let trimmed = cur_word.trim();
            if let Some(s) = cur_start.take() {
                if !trimmed.is_empty() {
                    words.push(WordTimestamp {
                        word: trimmed.to_string(),
                        start_sec: s.max(0.0),
                        end_sec: (*cur_end).max(s + 0.05),
                    });
                }
            }
            cur_word.clear();
            *cur_end = 0.0;
        };

        for tok in seg.tokens {
            let text = tok.text.as_str();
            if text.is_empty() {
                continue;
            }
            let trimmed = text.trim();
            // Skip whisper.cpp special control markers such as [_BEG_], [_TT_123], [BLANK_AUDIO], <|endoftext|>.
            if (trimmed.starts_with('[') && trimmed.ends_with(']'))
                || (trimmed.starts_with("<|") && trimmed.ends_with("|>"))
            {
                flush(&mut words, &mut cur_word, &mut cur_start, &mut cur_end);
                continue;
            }
            let from_ms = tok.offsets.from;
            let to_ms = if tok.offsets.to >= from_ms {
                tok.offsets.to
            } else {
                from_ms
            };
            let s = from_ms / 1000.0;
            let e = to_ms / 1000.0;

            let starts_new = text.starts_with(' ') || text.starts_with('\n');
            if starts_new && !cur_word.is_empty() {
                flush(&mut words, &mut cur_word, &mut cur_start, &mut cur_end);
            }
            if !trimmed.is_empty() {
                if cur_start.is_none() {
                    cur_start = Some(s);
                }
                cur_word.push_str(trimmed);
                cur_end = cur_end.max(e);
            }
        }
        flush(&mut words, &mut cur_word, &mut cur_start, &mut cur_end);
    }

    words
}

/// Parses `whisper.cpp` full JSON (`-oj -ojf`) into clean word-level timestamps by merging
/// subword BPE tokens and skipping control tokens like `[_BEG_]`, `[_TT_...]`.
pub fn parse_whisper_cpp_json_words(raw_json: &str) -> Vec<WordTimestamp> {
    let Ok(parsed) = serde_json::from_str::<WhisperCppOutput>(raw_json) else {
        return Vec::new();
    };
    extract_whisper_cpp_words(parsed)
}

fn parse_whisper_cpp_json_file(path: &Path) -> Vec<WordTimestamp> {
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let reader = std::io::BufReader::new(file);
    let Ok(parsed) = serde_json::from_reader::<_, WhisperCppOutput>(reader) else {
        return Vec::new();
    };
    extract_whisper_cpp_words(parsed)
}

/// Parses OpenAI / Groq `verbose_json` responses containing `words[]` and `segments[]`
/// into a clean `.SRT` transcript plus exact word-level timestamps.
pub fn parse_openai_verbose_json(raw_json: &str) -> Option<(String, Vec<WordTimestamp>)> {
    let val: serde_json::Value = serde_json::from_str(raw_json).ok()?;
    let mut words = Vec::new();
    if let Some(arr) = val["words"].as_array() {
        for item in arr {
            let word = item["word"].as_str().unwrap_or("").trim();
            let start = item["start"].as_f64().unwrap_or(-1.0);
            let end = item["end"].as_f64().unwrap_or(-1.0);
            if !word.is_empty() && start.is_finite() && end.is_finite() && start >= 0.0 {
                words.push(WordTimestamp {
                    word: word.to_string(),
                    start_sec: start,
                    end_sec: end.max(start + 0.05),
                });
            }
        }
    }

    let mut cues = Vec::new();
    if let Some(segs) = val["segments"].as_array() {
        for seg in segs {
            let text = seg["text"].as_str().unwrap_or("").trim();
            let start = seg["start"].as_f64().unwrap_or(-1.0);
            let end = seg["end"].as_f64().unwrap_or(-1.0);
            if !text.is_empty() && start.is_finite() && end.is_finite() && end > start {
                cues.push(SubtitleCue {
                    start_sec: start.max(0.0),
                    end_sec: end,
                    text: text.split_whitespace().collect::<Vec<_>>().join(" "),
                });
            }
        }
    }

    // If provider returned `words[]` without `segments[]`, group every 7 words into a clean cue.
    if cues.is_empty() && !words.is_empty() {
        for chunk in words.chunks(7) {
            let start_sec = chunk.first().map(|w| w.start_sec).unwrap_or(0.0);
            let end_sec = chunk.last().map(|w| w.end_sec).unwrap_or(start_sec + 0.5);
            let text = chunk
                .iter()
                .map(|w| w.word.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            cues.push(SubtitleCue {
                start_sec,
                end_sec: end_sec.max(start_sec + 0.1),
                text,
            });
        }
    }

    if cues.is_empty() {
        return None;
    }

    Some((format_cues_to_srt(&cues), words))
}

async fn transcribe_video_offline_detailed(
    video_path: &Path,
    cfg: &AppConfig,
) -> Result<TranscriptResult> {
    let cli_path = detect_whisper_cli().ok_or_else(|| {
        KanalCastError::Config(
            "Offline Whisper engine is not downloaded yet. Open Settings -> AI & Whisper to download it in 1 click, or attach a .TXT script.".into(),
        )
    })?;
    let spec = find_offline_model(&cfg.whisper_offline_model).unwrap_or(&OFFLINE_MODELS[0]);
    let model_path = model_file_path(spec)?;
    if !is_valid_model_file(&model_path) {
        return Err(KanalCastError::Config(format!(
            "Offline Whisper model '{}' is not downloaded yet (~{} MB). Download it in Settings -> AI & Whisper or switch to Online Whisper / .TXT script.",
            spec.id, spec.size_mb
        )));
    }

    let id = Uuid::new_v4();
    let tmp_dir = kanalcast_temp_dir();
    let tmp_wav = tmp_dir.join(format!("kanalcast_whisper_{id}.wav"));
    let out_prefix = tmp_dir.join(format!("kanalcast_whisper_out_{id}"));
    let out_srt = PathBuf::from(format!("{}.srt", out_prefix.display()));
    let out_json = PathBuf::from(format!("{}.json", out_prefix.display()));
    let _wav_guard = TempFileGuard(tmp_wav.clone());
    let _srt_guard = TempFileGuard(out_srt.clone());
    let _json_guard = TempFileGuard(out_json.clone());

    let media = MediaEngine::from_config(cfg);
    let wav_video = video_path.to_path_buf();
    let wav_dest = tmp_wav.clone();
    tokio::task::spawn_blocking(move || media.extract_audio_wav_16k(&wav_video, &wav_dest))
        .await
        .map_err(|e| KanalCastError::Media(format!("Audio extract task failed: {e}")))??;

    let lang = if cfg.default_language.trim().is_empty() {
        "auto".to_string()
    } else {
        cfg.default_language.trim().to_string()
    };

    let cli_clone = cli_path.clone();
    let model_clone = model_path.clone();
    let wav_run = tmp_wav.clone();
    let prefix_run = out_prefix.clone();

    let threads = std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 8))
        .unwrap_or(4);

    let (success, stderr_tail) = tokio::task::spawn_blocking(move || -> Result<(bool, String)> {
        let mut cmd = Command::new(&cli_clone);
        cmd.arg("-m")
            .arg(&model_clone)
            .arg("-f")
            .arg(&wav_run)
            .arg("-t")
            .arg(threads.to_string())
            .arg("-l")
            .arg(&lang)
            .arg("-osrt")
            .arg("-oj")
            .arg("-ojf")
            .arg("-of")
            .arg(&prefix_run)
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Some(parent) = cli_clone.parent() {
            cmd.current_dir(parent);
        }
        #[cfg(target_os = "windows")]
        {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = crate::process_guard::run_command_bounded_output(
            &mut cmd,
            std::time::Duration::from_secs(1800),
            64 * 1024,
            256 * 1024,
            None,
        )
        .map_err(|e| KanalCastError::Media(format!("Offline whisper-cli failed: {e}")))?;
        let stderr_tail = String::from_utf8_lossy(&out.stderr)
            .lines()
            .rev()
            .take(24)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        Ok((out.status.success(), stderr_tail))
    })
    .await
    .map_err(|e| KanalCastError::Media(format!("Offline Whisper task failed: {e}")))??;

    if !success {
        return Err(KanalCastError::Media(format!(
            "Offline Whisper failed: {}",
            stderr_tail.chars().take(400).collect::<String>()
        )));
    }

    let srt = tokio::fs::read_to_string(&out_srt).await.map_err(|e| {
        KanalCastError::Media(format!(
            "Offline Whisper finished but no .srt file was produced: {e}"
        ))
    })?;

    if srt.trim().is_empty() {
        return Err(KanalCastError::Media(
            "Offline Whisper produced an empty subtitle transcript.".into(),
        ));
    }

    let json_path = out_json.clone();
    let words = tokio::task::spawn_blocking(move || parse_whisper_cpp_json_file(&json_path))
        .await
        .unwrap_or_default();

    Ok(TranscriptResult {
        srt,
        words,
        engine: format!("offline:{}", spec.id),
    })
}

async fn transcribe_mp3_chunk_online(
    client: &reqwest::Client,
    endpoint: &str,
    api_key: Option<&str>,
    model: &str,
    lang: &str,
    audio_path: &Path,
    file_size: u64,
) -> Result<(Vec<SubtitleCue>, Vec<WordTimestamp>)> {
    let build_form = |file: tokio::fs::File, want_verbose: bool| -> Result<reqwest::multipart::Form> {
        let part = reqwest::multipart::Part::stream_with_length(reqwest::Body::from(file), file_size)
            .file_name("audio.mp3")
            .mime_str("audio/mpeg")
            .map_err(|e| KanalCastError::Media(format!("Failed to build multipart audio: {e}")))?;
        let mut form = reqwest::multipart::Form::new()
            .part("file", part)
            .text("model", model.to_string())
            .text(
                "response_format",
                if want_verbose { "verbose_json" } else { "srt" },
            );
        if want_verbose {
            form = form
                .text("timestamp_granularities[]", "word")
                .text("timestamp_granularities[]", "segment");
        }
        if !lang.is_empty() && !lang.eq_ignore_ascii_case("auto") {
            form = form.text("language", lang.to_string());
        }
        Ok(form)
    };

    let send_req = |form: reqwest::multipart::Form| {
        let mut req = client.post(endpoint).multipart(form);
        if !is_localhost_url(endpoint) {
            if let Some(key) = api_key.filter(|k| !k.is_empty()) {
                req = req.bearer_auth(key);
            }
        }
        req.send()
    };

    // First try `verbose_json` with word + segment timestamps (supported by Groq & OpenAI).
    const MAX_WHISPER_RESP_BYTES: usize = 32 * 1024 * 1024;
    let file_verbose = tokio::fs::File::open(audio_path).await?;
    let resp = send_req(build_form(file_verbose, true)?).await?;
    let status = resp.status();
    let body = crate::http::read_response_text_capped(resp, MAX_WHISPER_RESP_BYTES, "whisper").await?;
    if status.is_success() {
        if let Some((srt, words)) = parse_openai_verbose_json(&body) {
            return Ok((parse_srt(&srt), words));
        }
    } else if !matches!(status.as_u16(), 400 | 404 | 415 | 422) {
        return Err(KanalCastError::PlatformApi {
            platform: "whisper".into(),
            message: format!(
                "Whisper transcription failed ({status}): {}",
                error_snippet(&body, 400)
            ),
        });
    }

    // Fallback to plain `response_format=srt` only when verbose_json is unsupported or unparseable.
    let file_srt = tokio::fs::File::open(audio_path).await?;
    let resp_srt = send_req(build_form(file_srt, false)?).await?;
    let srt_status = resp_srt.status();
    let srt_text =
        crate::http::read_response_text_capped(resp_srt, MAX_WHISPER_RESP_BYTES, "whisper").await?;
    if !srt_status.is_success() {
        return Err(KanalCastError::PlatformApi {
            platform: "whisper".into(),
            message: format!(
                "Whisper transcription failed ({srt_status}): {}",
                error_snippet(&srt_text, 400)
            ),
        });
    }
    if srt_text.trim().is_empty() {
        return Err(KanalCastError::PlatformApi {
            platform: "whisper".into(),
            message: "Whisper returned an empty subtitle transcript.".into(),
        });
    }
    let cues = parse_srt(&srt_text);
    if cues.is_empty() {
        return Err(KanalCastError::PlatformApi {
            platform: "whisper".into(),
            message: "Whisper returned unparseable subtitle cues.".into(),
        });
    }
    Ok((cues, Vec::new()))
}

async fn transcribe_video_online_detailed(
    video_path: &Path,
    cfg: &AppConfig,
) -> Result<TranscriptResult> {
    let endpoint = resolve_online_whisper_url(cfg)?;
    let api_key = SecretStore::whisper_api_key_for_endpoint(cfg, &endpoint);
    if let Some(ref k) = api_key {
        SecretStore::validate_secret_value(SecretKey::WhisperApiKey, k)?;
    }
    if api_key.is_none() && !is_localhost_url(&endpoint) {
        return Err(KanalCastError::Config(
            "WHISPER_API_KEY is not configured. Save your Groq or OpenAI key in Settings -> AI & Whisper.".into(),
        ));
    }

    let model = if !cfg.whisper_model.trim().is_empty() {
        cfg.whisper_model.trim().to_string()
    } else if endpoint.to_ascii_lowercase().contains("groq.com") {
        "whisper-large-v3-turbo".to_string()
    } else {
        "whisper-1".to_string()
    };

    let tmp_dir = kanalcast_temp_dir();
    let tmp_mp3 = tmp_dir.join(format!("kanalcast_whisper_{}.mp3", Uuid::new_v4()));
    let _mp3_guard = TempFileGuard(tmp_mp3.clone());
    let media = MediaEngine::from_config(cfg);
    let video_clone = video_path.to_path_buf();
    let mp3_clone = tmp_mp3.clone();
    tokio::task::spawn_blocking(move || media.extract_audio_for_whisper(&video_clone, &mp3_clone))
        .await
        .map_err(|e| KanalCastError::Media(format!("Audio extract task failed: {e}")))??;

    let audio_meta = tokio::fs::metadata(&tmp_mp3).await?;
    let lang = cfg.default_language.trim().to_string();
    let client = upload_client();

    if audio_meta.len() <= MAX_ONLINE_WHISPER_BYTES as u64 || is_localhost_url(&endpoint) {
        let (cues, words) = transcribe_mp3_chunk_online(
            &client,
            &endpoint,
            api_key.as_deref(),
            &model,
            &lang,
            &tmp_mp3,
            audio_meta.len(),
        )
        .await?;
        let srt = format_cues_to_srt(&cues);
        return Ok(TranscriptResult {
            srt,
            words,
            engine: format!("online:{model}"),
        });
    }

    // Automatically segment oversized remote audio into 40-min (~14.4 MB) MP3 chunks and stitch
    // subtitle + word timestamps seamlessly.
    let seg_prefix = format!("kanalcast_wchunk_{}", Uuid::new_v4());
    let media_split = MediaEngine::from_config(cfg);
    let split_src = tmp_mp3.clone();
    let split_dir = tmp_dir.clone();
    let chunk_paths = tokio::task::spawn_blocking(move || {
        media_split.split_audio_segments(&split_src, 2400, &split_dir, &seg_prefix)
    })
    .await
    .map_err(|e| KanalCastError::Media(format!("Audio chunk split task failed: {e}")))??;
    let _chunk_guards: Vec<TempFileGuard> =
        chunk_paths.iter().cloned().map(TempFileGuard).collect();

    let mut all_cues: Vec<SubtitleCue> = Vec::new();
    let mut all_words: Vec<WordTimestamp> = Vec::new();
    let mut offset_sec = 0.0_f64;

    for chunk_path in &chunk_paths {
        let chunk_len = tokio::fs::metadata(chunk_path).await?.len();
        if chunk_len > MAX_ONLINE_WHISPER_BYTES as u64 {
            return Err(KanalCastError::Validation(format!(
                "Audio segment {} is {:.1} MB, exceeding 25 MB online Whisper limit.",
                chunk_path.display(),
                chunk_len as f64 / 1_048_576.0
            )));
        }
        let media_probe = MediaEngine::from_config(cfg);
        let probe_path = chunk_path.clone();
        let probed_dur = tokio::task::spawn_blocking(move || media_probe.probe_audio_duration(&probe_path))
            .await
            .ok()
            .and_then(|r| r.ok());

        let (cues, words) = transcribe_mp3_chunk_online(
            &client,
            &endpoint,
            api_key.as_deref(),
            &model,
            &lang,
            chunk_path,
            chunk_len,
        )
        .await?;

        let mut max_local_end = 0.0_f64;
        for mut cue in cues {
            max_local_end = max_local_end.max(cue.end_sec);
            cue.start_sec += offset_sec;
            cue.end_sec += offset_sec;
            all_cues.push(cue);
        }
        for mut w in words {
            max_local_end = max_local_end.max(w.end_sec);
            w.start_sec += offset_sec;
            w.end_sec += offset_sec;
            all_words.push(w);
        }
        let fallback_dur = if max_local_end > 0.0 {
            max_local_end
        } else {
            2400.0
        };
        offset_sec += probed_dur.unwrap_or(fallback_dur);
    }

    Ok(TranscriptResult {
        srt: format_cues_to_srt(&all_cues),
        words: all_words,
        engine: format!("online:{model}"),
    })
}

/// Strips `.srt` index numbers and timestamp lines into clean spoken text for LLM SEO context.
pub fn srt_to_plain_text(srt: &str) -> String {
    let mut lines = Vec::new();
    for raw in srt.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if trimmed.contains("-->") {
            continue;
        }
        lines.push(trimmed);
    }
    lines.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srt_to_plain_text_strips_timestamps_and_indices() {
        let srt = "1\n00:00:00,200 --> 00:00:03,100\nBayangkan kamu bangun pagi.\n\n2\n00:00:03,200 --> 00:00:06,000\nLalu tidak tidur semalaman.\n";
        assert_eq!(
            srt_to_plain_text(srt),
            "Bayangkan kamu bangun pagi. Lalu tidak tidur semalaman."
        );
    }

    #[test]
    fn online_whisper_url_prefers_dedicated_base_url() {
        let mut cfg = AppConfig {
            llm_provider: "gemini".into(),
            whisper_base_url: "https://api.groq.com/openai/v1/".into(),
            ..AppConfig::default()
        };
        assert_eq!(
            resolve_online_whisper_url(&cfg).unwrap(),
            "https://api.groq.com/openai/v1/audio/transcriptions"
        );

        cfg.whisper_base_url = String::new();
        assert_eq!(
            resolve_online_whisper_url(&cfg).unwrap(),
            "https://api.openai.com/v1/audio/transcriptions"
        );
    }

    #[test]
    fn offline_model_catalog_finds_supported_ids() {
        assert!(find_offline_model("large-v3-turbo-q5_0").is_some());
        assert!(find_offline_model("small-q5_1").is_some());
        assert!(find_offline_model("base").is_some());
        assert!(find_offline_model("nonexistent").is_none());
    }

    #[test]
    fn parses_whisper_cpp_and_openai_word_timestamps() {
        let cpp_json = r#"{
          "transcription": [{
            "tokens": [
              {"text": "[_BEG_]", "offsets": {"from": 0, "to": 0}},
              {"text": " Halo", "offsets": {"from": 200, "to": 550}},
              {"text": " kre", "offsets": {"from": 600, "to": 800}},
              {"text": "ator", "offsets": {"from": 800, "to": 1100}}
            ]
          }]
        }"#;
        let cpp_words = parse_whisper_cpp_json_words(cpp_json);
        assert_eq!(cpp_words.len(), 2);
        assert_eq!(cpp_words[0].word, "Halo");
        assert_eq!(cpp_words[1].word, "kreator");
        assert!((cpp_words[1].start_sec - 0.6).abs() < 0.01);
        assert!((cpp_words[1].end_sec - 1.1).abs() < 0.01);

        let groq_json = r#"{
          "words": [
            {"word": "Tips", "start": 0.1, "end": 0.4},
            {"word": "editing", "start": 0.5, "end": 1.0}
          ],
          "segments": [
            {"start": 0.1, "end": 1.0, "text": "Tips editing"}
          ]
        }"#;
        let (srt, words) = parse_openai_verbose_json(groq_json).unwrap();
        assert!(srt.contains("Tips editing"));
        assert_eq!(words.len(), 2);
        assert_eq!(words[1].word, "editing");
    }

    #[test]
    fn whisper_cpp_json_resets_cur_end_and_skips_angle_control_tokens() {
        let json = r#"{
          "transcription": [{
            "tokens": [
              {"text": "<|startoftranscript|>", "offsets": {"from": 0, "to": 5000}},
              {"text": " Awal", "offsets": {"from": 500, "to": 2500}},
              {"text": "<|endoftext|>", "offsets": {"from": 0, "to": 9000}},
              {"text": " Dua", "offsets": {"from": 2600, "to": 2800}}
            ]
          }]
        }"#;
        let words = parse_whisper_cpp_json_words(json);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].word, "Awal");
        assert_eq!(words[1].word, "Dua");
        assert!((words[1].end_sec - 2.8).abs() < 0.01);
    }

    #[test]
    fn load_words_sidecar_rejects_stale_sidecar_when_srt_is_newer() {
        let dir = kanalcast_temp_dir();
        let srt = dir.join(format!("test_sidecar_{}.srt", Uuid::new_v4()));
        let sidecar = words_sidecar_path(&srt);
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nHalo\n").unwrap();
        save_words_sidecar(
            &srt,
            &[WordTimestamp {
                word: "Halo".into(),
                start_sec: 0.0,
                end_sec: 0.9,
            }],
        )
        .unwrap();
        assert!(load_words_sidecar(&srt).is_some());

        // Set .srt modified time 5 seconds in the future -> sidecar is stale -> None
        let future = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        let f = std::fs::OpenOptions::new().write(true).open(&srt).unwrap();
        f.set_modified(future).unwrap();
        drop(f);

        assert!(load_words_sidecar(&srt).is_none());
        let _ = std::fs::remove_file(&srt);
        let _ = std::fs::remove_file(&sidecar);
    }
}
