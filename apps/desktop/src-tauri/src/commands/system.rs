use crate::security::{
    is_inside_data_dir, map_err, register_allowed_asset_path, reject_unsafe_ipc_path,
    validate_allowed_extension, validate_binary_name, validate_local_ipc_path,
};
use crate::state::{DbState, ServicesState, SystemStatus};
use kanalcast_core::config::{
    atomic_write_file, export_workspace_backup, import_workspace_backup_with_db, url_origin_key,
    validate_app_config_security, AppConfig, SecretKey, SecretStore,
};
use kanalcast_core::ffmpeg_setup::download_and_install_ffmpeg;
use kanalcast_core::media::MediaEngine;
use kanalcast_core::models::{
    ContentTemplate, EncoderCapabilities, FfmpegDownloadProgress, PlatformCredentialStatus,
    StorageBreakdown, VisionDownloadProgress, VisionStatus, WhisperStatus,
};
use kanalcast_core::path_safety::strip_windows_verbatim_drive_prefix;
use kanalcast_core::storage_stats::{clear_storage_category, inspect_storage_breakdown};
use kanalcast_core::vision::{
    delete_vision_model, download_vision_pack, inspect_vision_status, normalize_model_tier,
    normalize_subject_mode,
};
use kanalcast_core::whisper::{
    delete_offline_model, download_offline_bundle, find_offline_model, load_words_sidecar,
    whisper_status, WhisperDownloadProgress,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::ipc::Channel;
use tauri_plugin_opener::OpenerExt;

const MAX_SECRET_VALUE_BYTES: usize = 16 * 1024;
const MAX_TEMPLATE_JSON_BYTES: usize = 256 * 1024;

#[derive(Debug, Serialize)]
pub struct LocalSrtLookup {
    pub path: String,
    pub srt: String,
    pub word_count: usize,
}

#[tauri::command]
pub async fn allow_media_preview_cmd(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let p = PathBuf::from(path.trim());
    let canon = tokio::task::spawn_blocking(move || {
        reject_unsafe_ipc_path(&p, "media preview", true)?;
        if is_inside_data_dir(&p) {
            return Err("Refusing to expose internal KanalCast config directory.".into());
        }
        let canon = std::fs::canonicalize(&p)
            .map_err(|_| "Media preview file does not exist.".to_string())?;
        if is_inside_data_dir(&canon) {
            return Err("Refusing to expose internal KanalCast config directory.".into());
        }
        validate_allowed_extension(
            &canon,
            &["mp4", "mov", "mkv", "webm", "jpg", "jpeg", "png", "webp"],
            "media preview",
        )?;
        Ok::<PathBuf, String>(canon)
    })
    .await
    .map_err(map_err)??;
    register_allowed_asset_path(&app, canon);
    Ok(())
}

#[tauri::command]
pub async fn get_system_status(
    services: tauri::State<'_, ServicesState>,
) -> Result<SystemStatus, String> {
    let svc = services.0.clone();
    tokio::task::spawn_blocking(move || {
        svc.load_system_telemetry(env!("CARGO_PKG_VERSION"))
            .map(SystemStatus::from)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn save_app_config(
    services: tauri::State<'_, ServicesState>,
    config: AppConfig,
) -> Result<AppConfig, String> {
    let svc = services.0.clone();
    tokio::task::spawn_blocking(move || {
        validate_binary_name(&config.ffmpeg_bin, "ffmpeg")?;
        validate_binary_name(&config.ffprobe_bin, "ffprobe")?;
        validate_app_config_security(&config, false).map_err(map_err)?;
        if let Ok(prev) = AppConfig::load() {
            // Migrate any stored legacy `LLM_API_KEY` into the previous provider's isolated slot
            // before switching providers so it can never be sent to a new provider/host.
            SecretStore::migrate_legacy_llm_key_on_provider_change(
                &prev.llm_provider,
                &config.llm_provider,
            );
            // Invalidate custom OpenAI-Compatible key if the saved custom host origin changed
            // (SettingsView writes the new key immediately after `save_app_config` when replacing).
            if prev.llm_provider.eq_ignore_ascii_case("openai_compatible")
                && config.llm_provider.eq_ignore_ascii_case("openai_compatible")
                && !prev.llm_base_url.trim().is_empty()
                && url_origin_key(&prev.llm_base_url) != url_origin_key(&config.llm_base_url)
            {
                let _ = SecretStore::delete(SecretKey::LlmApiKeyCompatible);
            }
            // Invalidate dedicated Whisper key if the Whisper host origin changed.
            let prev_w_origin = if prev.whisper_base_url.trim().is_empty() {
                Some("https://api.openai.com".to_string())
            } else {
                url_origin_key(&prev.whisper_base_url)
            };
            let next_w_origin = if config.whisper_base_url.trim().is_empty() {
                Some("https://api.openai.com".to_string())
            } else {
                url_origin_key(&config.whisper_base_url)
            };
            if prev_w_origin != next_w_origin {
                let _ = SecretStore::delete(SecretKey::WhisperApiKey);
            }
        }
        svc.save_validated_config(config).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn save_secret_cmd(
    key: String,
    value: String,
) -> Result<Vec<PlatformCredentialStatus>, String> {
    if value.len() > MAX_SECRET_VALUE_BYTES {
        return Err("Secret value exceeds 16 KB safety limit.".into());
    }
    let sk = SecretKey::from_name(&key).ok_or_else(|| format!("Unknown secret key '{key}'"))?;
    tokio::task::spawn_blocking(move || {
        SecretStore::set(sk, &value).map_err(map_err)?;
        let cfg = if matches!(
            sk,
            SecretKey::YoutubeRefreshToken
                | SecretKey::MetaAccessToken
                | SecretKey::ThreadsAccessToken
                | SecretKey::TiktokRefreshToken
        ) {
            AppConfig::update(|c| match sk {
                SecretKey::YoutubeRefreshToken => {
                    c.youtube_token_expires_at = None;
                    c.youtube_token_mode.clear();
                }
                SecretKey::MetaAccessToken => {
                    c.meta_token_expires_at = None;
                }
                SecretKey::ThreadsAccessToken => {
                    c.threads_token_expires_at = None;
                }
                SecretKey::TiktokRefreshToken => {
                    c.tiktok_token_expires_at = None;
                }
                _ => {}
            })
            .map_err(map_err)?
        } else {
            AppConfig::load().map_err(map_err)?
        };
        Ok(SecretStore::status_report(&cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn reveal_secret_cmd(key: String) -> Result<Option<String>, String> {
    let sk = SecretKey::from_name(&key).ok_or_else(|| format!("Unknown secret key '{key}'"))?;
    if !sk.is_revealable_in_ui() {
        return Err(format!(
            "Secret '{key}' is write-only and cannot be revealed via the UI."
        ));
    }
    tokio::task::spawn_blocking(move || Ok(SecretStore::get_stored_only(sk)))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn detect_encoders_cmd() -> Result<EncoderCapabilities, String> {
    tokio::task::spawn_blocking(|| {
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        Ok(media.detect_encoders())
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn reveal_in_folder_cmd(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let p = PathBuf::from(path.trim());
    let validated = tokio::task::spawn_blocking(move || {
        validate_local_ipc_path(&p, "reveal target", true)?;
        if !p.exists() {
            return Err("Target file or folder does not exist.".into());
        }
        Ok::<PathBuf, String>(p)
    })
    .await
    .map_err(map_err)??;
    app.opener().reveal_item_in_dir(&validated).map_err(map_err)
}

#[tauri::command]
pub async fn get_whisper_status_cmd() -> Result<WhisperStatus, String> {
    tokio::task::spawn_blocking(|| {
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok(whisper_status(&cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn download_whisper_offline_cmd(
    model_id: String,
    on_progress: Channel<WhisperDownloadProgress>,
) -> Result<WhisperStatus, String> {
    let clean_model = model_id.trim().to_string();
    if find_offline_model(&clean_model).is_none() {
        return Err(format!("Unsupported offline Whisper model '{clean_model}'."));
    }
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;

    let _ = download_offline_bundle(&cfg, &clean_model, |progress| {
        let _ = on_progress.send(progress);
    })
    .await
    .map_err(map_err)?;

    let model_for_cfg = clean_model;
    tokio::task::spawn_blocking(move || {
        let updated_cfg = AppConfig::update(|c| {
            c.whisper_mode = "offline".to_string();
            c.whisper_offline_model = model_for_cfg;
        })
        .map_err(map_err)?;
        Ok(whisper_status(&updated_cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn delete_whisper_model_cmd(model_id: String) -> Result<WhisperStatus, String> {
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        delete_offline_model(&cfg, &model_id).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_vision_status_cmd() -> Result<VisionStatus, String> {
    tokio::task::spawn_blocking(|| {
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok(inspect_vision_status(&cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn download_vision_pack_cmd(
    subject_mode: Option<String>,
    model_tier: Option<String>,
    on_progress: Channel<VisionDownloadProgress>,
) -> Result<VisionStatus, String> {
    let cfg = tokio::task::spawn_blocking(move || {
        AppConfig::update(|cfg| {
            if let Some(m) = subject_mode {
                cfg.vision_subject_mode = normalize_subject_mode(&m).to_string();
            }
            if let Some(t) = model_tier {
                cfg.vision_model_tier = normalize_model_tier(&t).to_string();
            }
        })
        .map_err(map_err)
    })
    .await
    .map_err(map_err)??;

    download_vision_pack(&cfg.vision_subject_mode, &cfg.vision_model_tier, |progress| {
        let _ = on_progress.send(progress);
    })
    .await
    .map_err(map_err)?;

    tokio::task::spawn_blocking(move || inspect_vision_status(&cfg))
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn delete_vision_model_cmd(model_id: String) -> Result<VisionStatus, String> {
    tokio::task::spawn_blocking(move || {
        delete_vision_model(&model_id).map_err(map_err)?;
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok(inspect_vision_status(&cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn read_local_srt_if_exists_cmd(
    root_dir: String,
    video_path: Option<String>,
) -> Result<Option<LocalSrtLookup>, String> {
    tokio::task::spawn_blocking(move || {
        let mut candidates: Vec<PathBuf> = Vec::new();
        let root_trim = root_dir.trim();
        if !root_trim.is_empty() {
            let rp = Path::new(root_trim);
            if reject_unsafe_ipc_path(rp, "project root", false).is_ok() && !is_inside_data_dir(rp)
            {
                candidates.push(rp.join("kanalcast_exports").join("subtitles_whisper.srt"));
            }
        }
        if let Some(ref vp_str) = video_path {
            let vp = Path::new(vp_str.trim());
            if reject_unsafe_ipc_path(vp, "video", false).is_ok() && !is_inside_data_dir(vp) {
                if let Some(parent) = vp.parent() {
                    candidates.push(parent.join("kanalcast_exports").join("subtitles_whisper.srt"));
                    if let Some(stem) = vp.file_stem().and_then(|s| s.to_str()) {
                        candidates.push(parent.join(format!("{stem}.srt")));
                    }
                }
            }
        }
        for cand in candidates {
            let Ok(meta) = std::fs::symlink_metadata(&cand) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                continue;
            }
            if meta.len() > 2 * 1024 * 1024 {
                continue;
            }
            let Ok(canon) = std::fs::canonicalize(&cand) else {
                continue;
            };
            if is_inside_data_dir(&canon) {
                continue;
            }
            if let Ok(srt) = std::fs::read_to_string(&canon) {
                if srt.contains("-->") {
                    let word_count = load_words_sidecar(&canon).map(|w| w.len()).unwrap_or(0);
                    let display_path = strip_windows_verbatim_drive_prefix(&canon);
                    return Ok(Some(LocalSrtLookup {
                        path: display_path.to_string_lossy().into_owned(),
                        srt,
                        word_count,
                    }));
                }
            }
        }
        Ok(None)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn read_text_file_cmd(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let p = Path::new(path.trim());
        validate_local_ipc_path(p, "script", true)?;
        let sym = std::fs::symlink_metadata(p).map_err(map_err)?;
        if sym.file_type().is_symlink() || !sym.file_type().is_file() {
            return Err("Refusing to read symlinks or non-files.".into());
        }
        let canon = std::fs::canonicalize(p).map_err(map_err)?;
        if is_inside_data_dir(&canon) {
            return Err("Refusing to read files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(&canon, &["txt", "srt", "md", "vtt"], "script")?;
        let meta = std::fs::metadata(&canon).map_err(map_err)?;
        if meta.len() > 512 * 1024 {
            return Err("Script file is too large (max 512 KB).".into());
        }
        std::fs::read_to_string(&canon).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn write_srt_file_cmd(output_path: String, srt_content: String) -> Result<String, String> {
    if srt_content.len() > 5 * 1024 * 1024 {
        return Err("SRT subtitle content exceeds 5 MB limit.".into());
    }
    tokio::task::spawn_blocking(move || {
        let trimmed = output_path.trim().to_string();
        let p = Path::new(&trimmed);
        reject_unsafe_ipc_path(p, "subtitle output", true)?;
        if is_inside_data_dir(p) {
            return Err("Refusing to write files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(p, &["srt", "vtt"], "subtitle")?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(map_err)?;
        }
        atomic_write_file(p, srt_content.as_bytes(), false).map_err(map_err)?;
        Ok(trimmed)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn list_templates_cmd(
    db_state: tauri::State<'_, DbState>,
) -> Result<Vec<ContentTemplate>, String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || db.list_templates().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn save_template_cmd(
    db_state: tauri::State<'_, DbState>,
    template: ContentTemplate,
) -> Result<ContentTemplate, String> {
    let encoded_len = serde_json::to_vec(&template)
        .map(|v| v.len())
        .map_err(map_err)?;
    if encoded_len > MAX_TEMPLATE_JSON_BYTES {
        return Err("Content template exceeds 256 KB safety limit.".into());
    }
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || {
        db.upsert_template(&template).map_err(map_err)?;
        Ok(template)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn delete_template_cmd(
    db_state: tauri::State<'_, DbState>,
    template_id: String,
) -> Result<(), String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || db.delete_template(&template_id).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn download_ffmpeg_cmd(
    services: tauri::State<'_, ServicesState>,
    on_progress: Channel<FfmpegDownloadProgress>,
) -> Result<SystemStatus, String> {
    download_and_install_ffmpeg(|progress| {
        let _ = on_progress.send(progress);
    })
    .await
    .map_err(map_err)?;

    let svc = services.0.clone();
    tokio::task::spawn_blocking(move || {
        svc.load_system_telemetry(env!("CARGO_PKG_VERSION"))
            .map(SystemStatus::from)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn get_storage_breakdown_cmd() -> Result<StorageBreakdown, String> {
    tokio::task::spawn_blocking(|| inspect_storage_breakdown().map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn clear_storage_category_cmd(category_id: String) -> Result<StorageBreakdown, String> {
    tokio::task::spawn_blocking(move || clear_storage_category(&category_id).map_err(map_err))
        .await
        .map_err(map_err)?
}

#[tauri::command]
pub async fn export_workspace_backup_cmd(
    db_state: tauri::State<'_, DbState>,
    output_path: String,
    passphrase: Option<String>,
) -> Result<Vec<String>, String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || {
        let p = Path::new(output_path.trim());
        reject_unsafe_ipc_path(p, "workspace backup", true)?;
        if is_inside_data_dir(p) {
            return Err("Refusing to write backup inside KanalCast config directory.".into());
        }
        validate_allowed_extension(p, &["zip", "kcbkp"], "workspace backup")?;
        export_workspace_backup(&db, p, passphrase.as_deref()).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn import_workspace_backup_cmd(
    db_state: tauri::State<'_, DbState>,
    input_path: String,
    passphrase: Option<String>,
) -> Result<Vec<String>, String> {
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || {
        let p = Path::new(input_path.trim());
        validate_local_ipc_path(p, "workspace backup", true)?;
        validate_allowed_extension(p, &["zip", "kcbkp"], "workspace backup")?;
        import_workspace_backup_with_db(&db, p, passphrase.as_deref()).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}
