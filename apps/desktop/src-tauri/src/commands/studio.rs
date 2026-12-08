use crate::security::{
    allow_asset_if_media, authorize_workspace_media, extract_workspace_media_paths_from_json,
    is_inside_data_dir, map_err, reject_unsafe_ipc_path, sanitize_workspace_json_paths,
    validate_allowed_extension, validate_local_ipc_path,
};
use crate::state::{AutoQcCancelState, DbState, RenderCancelState, ServicesState};
use kanalcast_core::config::AppConfig;
use kanalcast_core::domain::{Draft, RenderRequest};
use kanalcast_core::media::{validate_for_platform_with_short, AudioEnvelope, MediaEngine};
use kanalcast_core::models::{
    AudioPeak, AutoQcReport, ClipPreset, ClipResult, Platform, ProjectImport,
};
use kanalcast_core::process_guard::BackgroundConcurrency;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::Emitter;

const MAX_WORKSPACE_JSON_BYTES: usize = 20 * 1024 * 1024;

#[tauri::command]
pub async fn capture_thumbnail_cmd(
    app: tauri::AppHandle,
    video_path: String,
    output_path: String,
    timestamp_sec: f64,
) -> Result<String, String> {
    let in_p = PathBuf::from(video_path.trim());
    let out_p = PathBuf::from(output_path.trim());

    let saved = tokio::task::spawn_blocking(move || {
        validate_local_ipc_path(&in_p, "thumbnail input media", true)?;
        validate_local_ipc_path(&out_p, "thumbnail output", true)?;
        validate_allowed_extension(&out_p, &["jpg", "jpeg", "png", "webp"], "thumbnail")?;
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        media
            .extract_thumbnail(&in_p, &out_p, timestamp_sec)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)??;

    allow_asset_if_media(&app, &saved);
    Ok(saved)
}

#[tauri::command]
pub async fn delete_project_cmd(
    services: tauri::State<'_, ServicesState>,
    project_id: String,
) -> Result<(), String> {
    let svc = services.0.clone();
    tokio::task::spawn_blocking(move || {
        svc.delete_project(&project_id).map(|_| ()).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn import_project_cmd(
    app: tauri::AppHandle,
    services: tauri::State<'_, ServicesState>,
    path: String,
) -> Result<ProjectImport, String> {
    let in_p = PathBuf::from(path.trim());
    let svc = services.0.clone();
    let project = tokio::task::spawn_blocking(move || {
        validate_local_ipc_path(&in_p, "project import", true)?;
        svc.import_and_save_project(&in_p).map_err(map_err)
    })
    .await
    .map_err(map_err)??;

    if let Some(ref p) = project.master_video_path {
        allow_asset_if_media(&app, p);
    }
    if let Some(ref p) = project.share_video_path {
        allow_asset_if_media(&app, p);
    }
    Ok(project)
}

#[tauri::command]
pub async fn list_projects_cmd(
    app: tauri::AppHandle,
    services: tauri::State<'_, ServicesState>,
) -> Result<Vec<ProjectImport>, String> {
    let svc = services.0.clone();
    let list = tokio::task::spawn_blocking(move || svc.list_projects().map_err(map_err))
        .await
        .map_err(map_err)??;
    for proj in &list {
        if let Some(ref p) = proj.master_video_path {
            allow_asset_if_media(&app, p);
        }
        if let Some(ref p) = proj.share_video_path {
            allow_asset_if_media(&app, p);
        }
    }
    Ok(list)
}

#[derive(serde::Deserialize)]
struct WorkspaceSaveEnvelope {
    project: Option<ProjectImport>,
}

#[tauri::command]
pub async fn save_studio_workspace_cmd(
    db_state: tauri::State<'_, DbState>,
    project_id: String,
    state_json: String,
) -> Result<(), String> {
    let clean_id = project_id.trim().to_string();
    if clean_id.is_empty() {
        return Err("Project ID cannot be empty.".into());
    }
    if state_json.len() > MAX_WORKSPACE_JSON_BYTES {
        return Err("Studio workspace snapshot exceeds 20 MB limit.".into());
    }
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || {
        let mut val: serde_json::Value = serde_json::from_str(&state_json)
            .map_err(|e| format!("Invalid studio workspace JSON: {e}"))?;
        if !val.is_object() {
            return Err("Studio workspace snapshot must be a JSON object.".into());
        }
        sanitize_workspace_json_paths(&mut val);
        let sanitized_json = serde_json::to_string(&val).map_err(map_err)?;
        if let Ok(env) = serde_json::from_value::<WorkspaceSaveEnvelope>(val) {
            if let Some(proj) = env.project {
                let _ = db.upsert_project(&proj);
            }
        }
        db.upsert_studio_workspace(&clean_id, &sanitized_json)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn load_studio_workspace_cmd(
    app: tauri::AppHandle,
    db_state: tauri::State<'_, DbState>,
    project_id: Option<String>,
) -> Result<Option<String>, String> {
    let db = db_state.0.clone();
    let (json_opt, media_paths) = tokio::task::spawn_blocking(move || {
        let json_opt = if let Some(ref pid) = project_id {
            db.get_studio_workspace(pid.trim()).map_err(map_err)?
        } else {
            db.get_latest_studio_workspace()
                .map(|opt| opt.map(|(_, j)| j))
                .map_err(map_err)?
        };
        let paths = json_opt
            .as_deref()
            .map(extract_workspace_media_paths_from_json)
            .unwrap_or_default();
        Ok::<(Option<String>, Vec<String>), String>((json_opt, paths))
    })
    .await
    .map_err(map_err)??;

    for p in media_paths {
        allow_asset_if_media(&app, &p);
    }
    Ok(json_opt)
}

#[tauri::command]
pub async fn save_project_file_cmd(output_path: String, state_json: String) -> Result<String, String> {
    if state_json.len() > MAX_WORKSPACE_JSON_BYTES {
        return Err("Project file exceeds 20 MB limit.".into());
    }
    tokio::task::spawn_blocking(move || {
        let trimmed_out = output_path.trim().to_string();
        let p = Path::new(&trimmed_out);
        reject_unsafe_ipc_path(p, "project file", true)?;
        if is_inside_data_dir(p) {
            return Err("Refusing to write files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(p, &["kanalcast"], "project file")?;
        let mut val: serde_json::Value =
            serde_json::from_str(&state_json).map_err(|e| format!("Invalid project JSON: {e}"))?;
        if !val.is_object() {
            return Err("Project snapshot must be a JSON object.".into());
        }
        sanitize_workspace_json_paths(&mut val);
        let pretty = serde_json::to_string_pretty(&val).map_err(map_err)?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(map_err)?;
        }
        std::fs::write(p, pretty).map_err(map_err)?;
        Ok(trimmed_out)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn load_project_file_cmd(
    app: tauri::AppHandle,
    db_state: tauri::State<'_, DbState>,
    input_path: String,
) -> Result<String, String> {
    let db = db_state.0.clone();
    let (raw, val) = tokio::task::spawn_blocking(move || {
        let p = Path::new(input_path.trim());
        reject_unsafe_ipc_path(p, "project file", true)?;
        let sym = std::fs::symlink_metadata(p).map_err(map_err)?;
        if sym.file_type().is_symlink() || !sym.file_type().is_file() {
            return Err("Refusing to read symlinks or non-files.".into());
        }
        let canon = std::fs::canonicalize(p).map_err(map_err)?;
        if is_inside_data_dir(&canon) {
            return Err("Refusing to read files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(&canon, &["kanalcast"], "project file")?;
        let meta = std::fs::metadata(&canon).map_err(map_err)?;
        if meta.len() > MAX_WORKSPACE_JSON_BYTES as u64 {
            return Err("Project file exceeds 20 MB limit.".into());
        }
        let raw = std::fs::read_to_string(&canon).map_err(map_err)?;
        let mut val: serde_json::Value =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid .kanalcast file: {e}"))?;
        if !val.is_object() || val.get("project").is_none() || val["project"].is_null() {
            return Err("Invalid .kanalcast project file (missing 'project' object).".into());
        }
        crate::security::sanitize_workspace_json_paths(&mut val);
        let sanitized_raw = serde_json::to_string(&val).map_err(map_err)?;
        if let Ok(proj) = serde_json::from_value::<ProjectImport>(val["project"].clone()) {
            db.upsert_project(&proj).map_err(map_err)?;
            db.upsert_studio_workspace(&proj.id, &sanitized_raw).map_err(map_err)?;
        }
        Ok::<(String, serde_json::Value), String>((sanitized_raw, val))
    })
    .await
    .map_err(map_err)??;

    authorize_workspace_media(&app, &val);
    Ok(raw)
}

#[tauri::command]
pub fn cancel_render_cmd(cancel_state: tauri::State<'_, RenderCancelState>) -> Result<(), String> {
    if let Ok(guard) = cancel_state.0.lock() {
        if let Some(flag) = guard.as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn render_vertical_clip_cmd(
    app: tauri::AppHandle,
    cancel_state: tauri::State<'_, RenderCancelState>,
    input_path: String,
    output_path: String,
    preset: ClipPreset,
    srt_path: Option<String>,
) -> Result<ClipResult, String> {
    let in_p = PathBuf::from(input_path.trim());
    let out_p = PathBuf::from(output_path.trim());
    let srt_clean = srt_path.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

    let (validated, out_p, srt_clean) = tokio::task::spawn_blocking(move || {
        reject_unsafe_ipc_path(&in_p, "input media", true)?;
        if is_inside_data_dir(&in_p) {
            return Err("Refusing to read input media inside KanalCast config directory.".into());
        }
        if let Some(ref s) = srt_clean {
            let sp = Path::new(s.as_str());
            validate_local_ipc_path(sp, "subtitle", true)?;
            validate_allowed_extension(sp, &["srt", "vtt"], "subtitle")?;
        }
        if let Some(ref bgm) = preset.bgm_path {
            if !bgm.trim().is_empty() {
                let bp = Path::new(bgm.trim());
                validate_local_ipc_path(bp, "BGM audio", true)?;
                validate_allowed_extension(
                    bp,
                    &["mp3", "wav", "m4a", "aac", "ogg", "flac"],
                    "BGM audio",
                )?;
            }
        }
        if let Some(ref wm) = preset.watermark_path {
            if !wm.trim().is_empty() {
                let wp = Path::new(wm.trim());
                validate_local_ipc_path(wp, "watermark image", true)?;
                validate_allowed_extension(
                    wp,
                    &["png", "jpg", "jpeg", "webp"],
                    "watermark image",
                )?;
            }
        }
        reject_unsafe_ipc_path(&out_p, "clip output", true)?;
        if is_inside_data_dir(&out_p) {
            return Err("Refusing to render clip inside KanalCast config directory.".into());
        }
        validate_allowed_extension(&out_p, &["mp4", "mov", "mkv"], "video output")?;

        let validated = RenderRequest::<Draft>::from_clip_preset(in_p, preset)
            .and_then(RenderRequest::validate)
            .map_err(map_err)?;
        Ok::<_, String>((validated, out_p, srt_clean))
    })
    .await
    .map_err(map_err)??;

    let _permit = BackgroundConcurrency::global().acquire_heavy_media().await;
    let cancel_flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = cancel_state.0.lock() {
        *guard = Some(Arc::clone(&cancel_flag));
    }

    let app_emit = app.clone();
    let cancel_flag_run = Arc::clone(&cancel_flag);
    let result = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let (validated_in, mut effective_preset) = validated.into_preset_and_path();
        if effective_preset.vision_subject_mode.is_none() {
            effective_preset.vision_subject_mode = Some(cfg.vision_subject_mode.clone());
        }
        if effective_preset.vision_model_tier.is_none() {
            effective_preset.vision_model_tier = Some(cfg.vision_model_tier.clone());
        }
        let media = MediaEngine::from_config(&cfg);
        media
            .render_vertical_clip_with_cancel(
                &validated_in,
                &out_p,
                &effective_preset,
                srt_clean.as_deref().map(Path::new),
                None,
                Some(cancel_flag_run.as_ref()),
                |progress| {
                    let _ = app_emit.emit("clip-render-progress", progress);
                },
            )
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?;

    if let Ok(mut guard) = cancel_state.0.lock() {
        if guard
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &cancel_flag))
        {
            *guard = None;
        }
    }

    let result = result?;
    allow_asset_if_media(&app, &result.output_path);
    if let Some(ref t) = result.thumbnail_path {
        allow_asset_if_media(&app, t);
    }
    Ok(result)
}

#[tauri::command]
pub async fn validate_video_cmd(
    video_path: String,
    platform: Platform,
    is_short: Option<bool>,
) -> Result<Vec<String>, String> {
    let vp = PathBuf::from(video_path.trim());
    tokio::task::spawn_blocking(move || {
        validate_local_ipc_path(&vp, "video", true)?;
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        let probe = media.probe(&vp).map_err(map_err)?;
        Ok(validate_for_platform_with_short(
            &probe,
            platform,
            is_short.unwrap_or(false),
        ))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn detect_audio_peaks_cmd(video_path: String) -> Result<Vec<AudioPeak>, String> {
    let _permit = BackgroundConcurrency::global().acquire_heavy_media().await;
    let vp = PathBuf::from(video_path.trim());
    tokio::task::spawn_blocking(move || {
        validate_local_ipc_path(&vp, "audio media", true)?;
        let cfg = AppConfig::load().map_err(map_err)?;
        let env = scan_or_load_audio_envelope_blocking(&vp, &cfg)?;
        Ok(env.0)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn run_video_auto_qc_cmd(
    cancel_state: tauri::State<'_, AutoQcCancelState>,
    video_path: String,
) -> Result<AutoQcReport, String> {
    let vp = PathBuf::from(video_path.trim());
    let _permit = BackgroundConcurrency::global().acquire_heavy_media().await;
    let cancel_flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = cancel_state.0.lock() {
        *guard = Some(Arc::clone(&cancel_flag));
    }
    let cancel_flag_run = Arc::clone(&cancel_flag);
    let res = tokio::task::spawn_blocking(move || {
        validate_local_ipc_path(&vp, "auto-qc media", true)?;
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        media
            .run_video_auto_qc(&vp, Some(cancel_flag_run.as_ref()))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?;

    if let Ok(mut guard) = cancel_state.0.lock() {
        if guard
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &cancel_flag))
        {
            *guard = None;
        }
    }
    res
}

#[derive(Clone, PartialEq, Eq)]
struct EnvelopeCacheKey {
    path: PathBuf,
    len_bytes: u64,
    modified: Option<std::time::SystemTime>,
}

const MAX_ENVELOPE_CACHE_ENTRIES: usize = 8;

fn audio_envelope_cache() -> &'static std::sync::Mutex<Vec<(EnvelopeCacheKey, AudioEnvelope)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<(EnvelopeCacheKey, AudioEnvelope)>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn scan_or_load_audio_envelope_blocking(
    vp: &Path,
    cfg: &AppConfig,
) -> Result<AudioEnvelope, String> {
    validate_local_ipc_path(vp, "audio envelope media", true)?;
    let meta = std::fs::metadata(vp).map_err(map_err)?;
    if !meta.is_file() {
        return Err("Audio media path is not a regular file.".into());
    }
    let key = EnvelopeCacheKey {
        path: std::fs::canonicalize(vp).unwrap_or_else(|_| vp.to_path_buf()),
        len_bytes: meta.len(),
        modified: meta.modified().ok(),
    };
    if let Ok(mut guard) = audio_envelope_cache().lock() {
        if let Some(pos) = guard.iter().position(|(k, _)| k == &key) {
            let entry = guard.remove(pos);
            let cached = entry.1.clone();
            guard.push(entry);
            return Ok(cached);
        }
    }
    let media = MediaEngine::from_config(cfg);
    let env = media.analyze_audio_envelope(vp).map_err(map_err)?;
    if !env.0.is_empty() || !env.1.is_empty() {
        if let Ok(mut guard) = audio_envelope_cache().lock() {
            if let Some(pos) = guard.iter().position(|(k, _)| k == &key) {
                guard.remove(pos);
            } else if guard.len() >= MAX_ENVELOPE_CACHE_ENTRIES {
                guard.remove(0);
            }
            guard.push((key, env.clone()));
        }
    }
    Ok(env)
}

pub(crate) async fn scan_project_audio_envelope(
    project: &ProjectImport,
    cfg: &AppConfig,
) -> AudioEnvelope {
    let Some(vp_str) = project
        .master_video_path
        .as_ref()
        .or(project.share_video_path.as_ref())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return (Vec::new(), Vec::new());
    };
    let _permit = BackgroundConcurrency::global().acquire_heavy_media().await;
    let vp = PathBuf::from(&vp_str);
    let cfg_clone = cfg.clone();
    tokio::task::spawn_blocking(move || {
        scan_or_load_audio_envelope_blocking(&vp, &cfg_clone).unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}
