use kanalcast_core::http::sanitize_error_text;
use kanalcast_core::path_safety::{
    is_inside_data_dir as core_is_inside_data_dir, is_unc_or_device_path, reject_unsafe_local_path,
};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub fn map_err<E: std::fmt::Display>(e: E) -> String {
    sanitize_error_text(&e.to_string(), 600)
}

pub fn is_inside_data_dir(path: &Path) -> bool {
    core_is_inside_data_dir(path)
}

fn is_canonical_inside_data_dir(canon: &Path) -> bool {
    core_is_inside_data_dir(canon)
}

fn normalize_canonical_for_compare(canon: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = canon.to_string_lossy();
        let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
        PathBuf::from(stripped.to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        canon.to_path_buf()
    }
}

pub fn reject_unsafe_ipc_path(path: &Path, label: &str, reject_symlink: bool) -> Result<(), String> {
    reject_unsafe_local_path(path, label, reject_symlink)
}

pub fn validate_allowed_extension(
    path: &Path,
    allowed: &[&str],
    label: &str,
) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !allowed.iter().any(|a| *a == ext) {
        return Err(format!(
            "Unsupported {label} file extension '.{ext}'. Allowed: {}.",
            allowed.join(", ")
        ));
    }
    Ok(())
}

pub fn validate_binary_name(bin: &str, expected_stem: &str) -> Result<(), String> {
    let trimmed = bin.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return Err(format!("{expected_stem} binary path cannot be empty."));
    }
    let path = Path::new(trimmed);
    // Reject Windows UNC network shares (`\\`, `//`, `/\`, `\/`), device namespaces, ADS, and `..`.
    if is_unc_or_device_path(trimmed, path)
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!(
            "Network UNC or traversal paths are not allowed for '{expected_stem}'."
        ));
    }
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let expected_exe = format!("{expected_stem}.exe");
    if file_name != expected_stem && file_name != expected_exe {
        return Err(format!(
            "Binary filename must be exactly '{expected_stem}' or '{expected_exe}' (got '{file_name}')."
        ));
    }
    if trimmed.contains('\\') || trimmed.contains('/') {
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "Symlinks are not allowed for '{expected_stem}' binary path."
                ));
            }
        }
        if !path.is_file() {
            return Err(format!(
                "Configured {expected_stem} binary path does not point to an existing file."
            ));
        }
    }
    Ok(())
}

pub fn validate_local_ipc_path(
    path: &Path,
    label: &str,
    reject_symlink: bool,
) -> Result<(), String> {
    reject_unsafe_ipc_path(path, label, reject_symlink)?;
    if is_inside_data_dir(path) {
        return Err(format!(
            "Refusing to access {label} inside KanalCast config directory."
        ));
    }
    Ok(())
}

const MAX_ALLOWED_ASSET_FILES: usize = 64;

fn dynamic_asset_lru() -> &'static Mutex<VecDeque<PathBuf>> {
    static LRU: OnceLock<Mutex<VecDeque<PathBuf>>> = OnceLock::new();
    LRU.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_ALLOWED_ASSET_FILES)))
}

/// Validates and canonicalizes a local media path off the async runtime (safe for `spawn_blocking`).
pub fn resolve_allowed_media_path(path_str: &str) -> Option<PathBuf> {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    let allowed = ["mp4", "mov", "mkv", "webm", "jpg", "jpeg", "png", "webp"];
    if validate_allowed_extension(p, &allowed, "media").is_err() {
        return None;
    }
    if reject_unsafe_ipc_path(p, "media asset", true).is_err() {
        return None;
    }
    let canon = std::fs::canonicalize(p).ok()?;
    if is_canonical_inside_data_dir(&canon) {
        return None;
    }
    if validate_allowed_extension(&canon, &allowed, "media").is_ok() {
        Some(canon)
    } else {
        None
    }
}

pub fn register_allowed_asset_path(app: &tauri::AppHandle, canon: PathBuf) {
    use tauri::Manager;
    let scope = app.asset_protocol_scope();
    if scope.allow_file(&canon).is_err() {
        return;
    }
    if let Ok(mut guard) = dynamic_asset_lru().lock() {
        if let Some(pos) = guard.iter().position(|p| p == &canon) {
            guard.remove(pos);
        }
        guard.push_back(canon);
        // Note: Do NOT call `scope.forbid_file()` on eviction because Tauri v2's `forbid_file`
        // inserts an irreversible permanent deny pattern that overrides future `allow_file` calls.
        while guard.len() > MAX_ALLOWED_ASSET_FILES {
            let _ = guard.pop_front();
        }
    }
}

pub async fn allow_asset_if_media_async(app: &tauri::AppHandle, path_str: String) {
    if let Ok(Some(canon)) =
        tokio::task::spawn_blocking(move || resolve_allowed_media_path(&path_str)).await
    {
        register_allowed_asset_path(app, canon);
    }
}

pub fn revoke_asset_path(_app: &tauri::AppHandle, path_str: &str) {
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return;
    }
    let target = std::fs::canonicalize(trimmed).unwrap_or_else(|_| PathBuf::from(trimmed));
    let norm_target = normalize_canonical_for_compare(&target);
    // Remove from our bounded tracking set without calling Tauri's irreversible `forbid_file`,
    // so deleting and re-importing the same video (or re-rendering a clip) continues to preview.
    if let Ok(mut guard) = dynamic_asset_lru().lock() {
        guard.retain(|p| normalize_canonical_for_compare(p) != norm_target);
    }
}

#[derive(serde::Deserialize)]
struct WorkspaceMediaEnvelope {
    project: Option<WorkspaceProjectMedia>,
    yt_thumb_path: Option<String>,
    #[serde(default)]
    rendered_clips: Vec<WorkspaceRenderedClipMedia>,
}

#[derive(serde::Deserialize)]
struct WorkspaceProjectMedia {
    master_video_path: Option<String>,
    share_video_path: Option<String>,
}

#[derive(serde::Deserialize)]
struct WorkspaceRenderedClipMedia {
    output_path: Option<String>,
    thumbnail_path: Option<String>,
}

pub fn extract_workspace_media_paths_from_json(raw: &str) -> Vec<String> {
    let Ok(env) = serde_json::from_str::<WorkspaceMediaEnvelope>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut push_clean = |opt: Option<String>| {
        if let Some(s) = opt {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
    };
    if let Some(proj) = env.project {
        push_clean(proj.master_video_path);
        push_clean(proj.share_video_path);
    }
    push_clean(env.yt_thumb_path);
    for clip in env.rendered_clips {
        push_clean(clip.output_path);
        push_clean(clip.thumbnail_path);
    }
    out
}

pub fn sanitize_workspace_json_paths(val: &mut serde_json::Value) {
    let is_rejected = |raw: &str| -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        let p = Path::new(trimmed);
        reject_unsafe_ipc_path(p, "workspace path", false).is_err() || is_inside_data_dir(p)
    };
    let clean_nullable = |slot: &mut serde_json::Value| {
        if let Some(raw) = slot.as_str() {
            if is_rejected(raw) {
                *slot = serde_json::Value::Null;
            }
        }
    };
    let clean_string = |slot: &mut serde_json::Value| {
        if let Some(raw) = slot.as_str() {
            if is_rejected(raw) {
                *slot = serde_json::Value::String(String::new());
            }
        } else if slot.is_null() {
            *slot = serde_json::Value::String(String::new());
        }
    };

    if let Some(proj) = val.get_mut("project").and_then(|v| v.as_object_mut()) {
        if let Some(slot) = proj.get_mut("root_dir") {
            clean_string(slot);
        }
        for key in ["master_video_path", "share_video_path"] {
            if let Some(slot) = proj.get_mut(key) {
                clean_nullable(slot);
            }
        }
        if let Some(probe) = proj.get_mut("probe").and_then(|v| v.as_object_mut()) {
            if let Some(slot) = probe.get_mut("path") {
                clean_string(slot);
            }
        }
    }
    for key in [
        "project_path_input",
        "yt_thumb_path",
        "yt_srt_path",
        "bgm_path",
        "watermark_path",
    ] {
        if let Some(slot) = val.get_mut(key) {
            clean_string(slot);
        }
    }
    if let Some(slot) = val.get_mut("active_clip_path") {
        clean_nullable(slot);
    }
    if let Some(overrides) = val
        .get_mut("publish_media_overrides")
        .and_then(|v| v.as_object_mut())
    {
        for (_, slot) in overrides.iter_mut() {
            clean_nullable(slot);
        }
    }
    if let Some(clips) = val.get_mut("rendered_clips").and_then(|v| v.as_array_mut()) {
        clips.retain_mut(|clip| {
            let Some(obj) = clip.as_object_mut() else {
                return false;
            };
            if let Some(out) = obj.get("output_path").and_then(|v| v.as_str()) {
                if is_rejected(out) {
                    return false;
                }
            }
            if let Some(slot) = obj.get_mut("thumbnail_path") {
                clean_nullable(slot);
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_unsafe_ipc_path_blocks_unc_traversal_and_dash_flags() {
        assert!(reject_unsafe_ipc_path(Path::new(""), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new("-y"), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new(r"\\server\share\a.mp4"), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new("//server/share/a.mp4"), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new(r"/\server\share\a.mp4"), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new(r"\/server/share/a.mp4"), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new(r"/\?\C:\Windows\win.ini"), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new("target.exe:payload.srt"), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new("../secret.txt"), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new("clips/demo.mp4"), "test", false).is_ok());
        assert!(reject_unsafe_ipc_path(Path::new(r"C:\Videos\demo.mp4"), "test", false).is_ok());
    }

    #[test]
    fn validate_binary_name_blocks_mixed_slash_unc_and_traversal() {
        assert!(validate_binary_name(r"/\attacker\share\ffmpeg.exe", "ffmpeg").is_err());
        assert!(validate_binary_name(r"\/attacker/share/ffmpeg.exe", "ffmpeg").is_err());
        assert!(validate_binary_name(r"..\ffmpeg.exe", "ffmpeg").is_err());
        assert!(validate_binary_name("ffmpeg", "ffmpeg").is_ok());
    }

    #[test]
    fn validate_local_ipc_path_blocks_unc_traversal_dash_and_allows_local_paths() {
        assert!(validate_local_ipc_path(Path::new(r"\\fileserver\share\vid.mp4"), "video", true).is_err());
        assert!(validate_local_ipc_path(Path::new("../secret.mp4"), "video", true).is_err());
        assert!(validate_local_ipc_path(Path::new("-protocol_whitelist"), "video", true).is_err());
        assert!(validate_local_ipc_path(Path::new("clips/valid.mp4"), "video", true).is_ok());
    }

    #[test]
    fn validate_allowed_extension_enforces_whitelist() {
        assert!(validate_allowed_extension(Path::new("out.MP4"), &["mp4", "mov"], "video").is_ok());
        assert!(validate_allowed_extension(Path::new("bad.exe"), &["mp4", "mov"], "video").is_err());
        assert!(validate_allowed_extension(Path::new("noext"), &["mp4"], "video").is_err());
    }

    #[test]
    fn validate_binary_name_blocks_spoofed_or_unc_executables() {
        assert!(validate_binary_name("ffmpeg", "ffmpeg").is_ok());
        assert!(validate_binary_name("ffmpeg.exe", "ffmpeg").is_ok());
        assert!(validate_binary_name("", "ffmpeg").is_err());
        assert!(validate_binary_name(r"\\attacker\share\ffmpeg.exe", "ffmpeg").is_err());
        assert!(validate_binary_name("python.exe", "ffmpeg").is_err());
        assert!(validate_binary_name("/nonexistent/dir/ffmpeg.exe", "ffmpeg").is_err());
    }

    #[test]
    fn sanitize_workspace_json_paths_preserves_string_types_and_drops_bad_clips() {
        let mut val = serde_json::json!({
            "project": {
                "id": "p1",
                "root_dir": r"\\evil\share\proj",
                "master_video_path": r"\\evil\share\video.mp4",
                "probe": { "path": "../escape.mp4" }
            },
            "yt_srt_path": r"\\evil\share\sub.srt",
            "active_clip_path": r"\\evil\share\clip.mp4",
            "rendered_clips": [
                { "output_path": r"\\evil\share\bad.mp4", "thumbnail_path": "ok.jpg" },
                { "output_path": r"C:\Videos\good.mp4", "thumbnail_path": r"\\evil\share\thumb.jpg" }
            ]
        });
        sanitize_workspace_json_paths(&mut val);
        assert_eq!(val["project"]["root_dir"], "");
        assert_eq!(val["project"]["probe"]["path"], "");
        assert_eq!(val["yt_srt_path"], "");
        assert!(val["project"]["master_video_path"].is_null());
        assert!(val["active_clip_path"].is_null());
        let clips = val["rendered_clips"].as_array().unwrap();
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0]["output_path"], r"C:\Videos\good.mp4");
        assert!(clips[0]["thumbnail_path"].is_null());
    }
}
