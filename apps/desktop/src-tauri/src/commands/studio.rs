use crate::security::{
    allow_asset_if_media, authorize_workspace_media, is_inside_data_dir, map_err,
    reject_unsafe_ipc_path, validate_allowed_extension,
};
use crate::state::{DbState, ServicesState};
use kanalcast_core::config::AppConfig;
use kanalcast_core::domain::{Draft, RenderRequest};
use kanalcast_core::media::{validate_for_platform_with_short, MediaEngine};
use kanalcast_core::models::{
    AudioPeak, ClipPreset, ClipResult, Platform, ProjectImport,
};
use std::path::{Path, PathBuf};
use tauri::Emitter;

const MAX_WORKSPACE_JSON_BYTES: usize = 20 * 1024 * 1024;

#[tauri::command]
pub async fn capture_thumbnail_cmd(
    app: tauri::AppHandle,
    video_path: String,
    output_path: String,
    timestamp_sec: f64,
) -> Result<String, String> {
    let in_p = PathBuf::from(&video_path);
    if is_inside_data_dir(&in_p) {
        return Err("Refusing to read media inside KanalCast config directory.".into());
    }
    let out_p = PathBuf::from(&output_path);
    if is_inside_data_dir(&out_p) {
        return Err("Refusing to write thumbnail inside KanalCast config directory.".into());
    }
    validate_allowed_extension(&out_p, &["jpg", "jpeg", "png", "webp"], "thumbnail")?;

    let saved = tokio::task::spawn_blocking(move || {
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
    let in_p = PathBuf::from(&path);
    if is_inside_data_dir(&in_p) {
        return Err("Refusing to import files from KanalCast config directory.".into());
    }
    let svc = services.0.clone();
    let project =
        tokio::task::spawn_blocking(move || svc.import_and_save_project(&in_p).map_err(map_err))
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
    let val: serde_json::Value = serde_json::from_str(&state_json)
        .map_err(|e| format!("Invalid studio workspace JSON: {e}"))?;
    if !val.is_object() {
        return Err("Studio workspace snapshot must be a JSON object.".into());
    }
    let db = db_state.0.clone();
    tokio::task::spawn_blocking(move || {
        if let Ok(proj) = serde_json::from_value::<ProjectImport>(val["project"].clone()) {
            let _ = db.upsert_project(&proj);
        }
        db.upsert_studio_workspace(&clean_id, &state_json)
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
    let json_opt = tokio::task::spawn_blocking(move || {
        if let Some(ref pid) = project_id {
            db.get_studio_workspace(pid.trim()).map_err(map_err)
        } else {
            db.get_latest_studio_workspace()
                .map(|opt| opt.map(|(_, j)| j))
                .map_err(map_err)
        }
    })
    .await
    .map_err(map_err)??;

    if let Some(ref raw) = json_opt {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) {
            authorize_workspace_media(&app, &val);
        }
    }
    Ok(json_opt)
}

#[tauri::command]
pub async fn save_project_file_cmd(output_path: String, state_json: String) -> Result<String, String> {
    if state_json.len() > MAX_WORKSPACE_JSON_BYTES {
        return Err("Project file exceeds 20 MB limit.".into());
    }
    let val: serde_json::Value =
        serde_json::from_str(&state_json).map_err(|e| format!("Invalid project JSON: {e}"))?;
    if !val.is_object() {
        return Err("Project snapshot must be a JSON object.".into());
    }
    let pretty = serde_json::to_string_pretty(&val).map_err(map_err)?;
    tokio::task::spawn_blocking(move || {
        let p = Path::new(&output_path);
        reject_unsafe_ipc_path(p, "project file", true)?;
        if is_inside_data_dir(p) {
            return Err("Refusing to write files inside KanalCast config directory.".into());
        }
        validate_allowed_extension(p, &["kanalcast"], "project file")?;
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(map_err)?;
        }
        std::fs::write(p, pretty).map_err(map_err)?;
        Ok(output_path)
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
        let p = Path::new(&input_path);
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
        let val: serde_json::Value =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid .kanalcast file: {e}"))?;
        if !val.is_object() || val.get("project").is_none() || val["project"].is_null() {
            return Err("Invalid .kanalcast project file (missing 'project' object).".into());
        }
        if let Ok(proj) = serde_json::from_value::<ProjectImport>(val["project"].clone()) {
            db.upsert_project(&proj).map_err(map_err)?;
            db.upsert_studio_workspace(&proj.id, &raw).map_err(map_err)?;
        }
        Ok::<(String, serde_json::Value), String>((raw, val))
    })
    .await
    .map_err(map_err)??;

    authorize_workspace_media(&app, &val);
    Ok(raw)
}

#[tauri::command]
pub async fn render_vertical_clip_cmd(
    app: tauri::AppHandle,
    input_path: String,
    output_path: String,
    preset: ClipPreset,
    srt_path: Option<String>,
) -> Result<ClipResult, String> {
    let in_p = PathBuf::from(&input_path);
    reject_unsafe_ipc_path(&in_p, "input media", true)?;
    if is_inside_data_dir(&in_p) {
        return Err("Refusing to read input media inside KanalCast config directory.".into());
    }
    if let Some(ref s) = srt_path {
        let sp = Path::new(s);
        if is_inside_data_dir(sp) {
            return Err("Refusing to read subtitle inside KanalCast config directory.".into());
        }
        validate_allowed_extension(sp, &["srt", "vtt"], "subtitle")?;
    }
    if let Some(ref bgm) = preset.bgm_path {
        if !bgm.trim().is_empty() {
            let bp = Path::new(bgm.trim());
            if is_inside_data_dir(bp) {
                return Err("Refusing to read BGM inside KanalCast config directory.".into());
            }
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
            if is_inside_data_dir(wp) {
                return Err("Refusing to read watermark inside KanalCast config directory.".into());
            }
            validate_allowed_extension(wp, &["png", "jpg", "jpeg", "webp"], "watermark image")?;
        }
    }
    let out_p = PathBuf::from(&output_path);
    reject_unsafe_ipc_path(&out_p, "clip output", true)?;
    if is_inside_data_dir(&out_p) {
        return Err("Refusing to render clip inside KanalCast config directory.".into());
    }
    validate_allowed_extension(&out_p, &["mp4", "mov", "mkv"], "video output")?;

    let validated = RenderRequest::<Draft>::from_clip_preset(in_p, preset)
        .and_then(RenderRequest::validate)
        .map_err(map_err)?;

    let app_emit = app.clone();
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
            .render_vertical_clip_with_progress(
                &validated_in,
                &out_p,
                &effective_preset,
                srt_path.as_deref().map(Path::new),
                None,
                |progress| {
                    let _ = app_emit.emit("clip-render-progress", progress);
                },
            )
            .map_err(map_err)
    })
    .await
    .map_err(map_err)??;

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
    let vp = PathBuf::from(&video_path);
    if is_inside_data_dir(&vp) {
        return Err("Refusing to inspect media inside KanalCast config directory.".into());
    }
    tokio::task::spawn_blocking(move || {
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
    let vp = PathBuf::from(&video_path);
    if is_inside_data_dir(&vp) {
        return Err("Refusing to read media inside KanalCast config directory.".into());
    }
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        media.detect_audio_peaks(&vp).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

pub(crate) async fn scan_project_audio_peaks(
    project: &ProjectImport,
    cfg: &AppConfig,
) -> Vec<AudioPeak> {
    let video_path_opt = project
        .master_video_path
        .clone()
        .or_else(|| project.share_video_path.clone());
    if let Some(vp_str) = video_path_opt {
        let vp = PathBuf::from(&vp_str);
        if !is_inside_data_dir(&vp) && vp.is_file() {
            let cfg_clone = cfg.clone();
            return tokio::task::spawn_blocking(move || {
                let media = MediaEngine::from_config(&cfg_clone);
                media.detect_audio_peaks(&vp).unwrap_or_default()
            })
            .await
            .unwrap_or_default();
        }
    }
    Vec::new()
}
