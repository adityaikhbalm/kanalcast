use kanalcast_core::config::data_dir;
use kanalcast_core::http::sanitize_error_text;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub fn map_err<E: std::fmt::Display>(e: E) -> String {
    sanitize_error_text(&e.to_string(), 600)
}

pub fn normalize_path_for_compare(path: &Path) -> PathBuf {
    let anchored: PathBuf = if path.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };
    let mut existing: Option<PathBuf> = None;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor: &Path = anchored.as_path();
    loop {
        if cursor.exists() {
            if let Ok(canon) = std::fs::canonicalize(cursor) {
                existing = Some(canon);
                break;
            }
        }
        let Some(name) = cursor.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            break;
        };
        if parent.as_os_str().is_empty() {
            break;
        }
        cursor = parent;
    }
    let mut out = existing.unwrap_or(anchored);
    for part in tail.into_iter().rev() {
        out.push(part);
    }
    #[cfg(windows)]
    {
        let raw = out.to_string_lossy();
        let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
        PathBuf::from(stripped.to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        out
    }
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

fn cached_normalized_data_dir() -> Option<&'static Path> {
    static DATA_DIR_CACHE: OnceLock<Option<PathBuf>> = OnceLock::new();
    DATA_DIR_CACHE
        .get_or_init(|| data_dir().ok().map(|d| normalize_path_for_compare(&d)))
        .as_deref()
}

pub fn is_inside_data_dir(path: &Path) -> bool {
    let Some(norm_dir) = cached_normalized_data_dir() else {
        // Fail closed if KanalCast config directory cannot be resolved.
        return true;
    };
    let norm_target = normalize_path_for_compare(path);
    norm_target.starts_with(norm_dir)
}

fn is_canonical_inside_data_dir(canon: &Path) -> bool {
    let Some(norm_dir) = cached_normalized_data_dir() else {
        return true;
    };
    normalize_canonical_for_compare(canon).starts_with(norm_dir)
}

fn has_ntfs_ads_colon(trimmed: &str) -> bool {
    let bytes = trimmed.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b':' {
            // Allow only a standard Windows drive-letter prefix like `C:\...` or `C:/...`
            let is_drive_letter = idx == 1
                && bytes[0].is_ascii_alphabetic()
                && matches!(bytes.get(2), Some(b'\\') | Some(b'/') | None);
            if !is_drive_letter {
                return true;
            }
        }
    }
    false
}

fn is_windows_reserved_device_name(path: &Path) -> bool {
    for comp in path.components() {
        let std::path::Component::Normal(part) = comp else {
            continue;
        };
        let raw = part.to_string_lossy();
        let trimmed = raw.trim_end_matches([' ', '.']);
        let stem = trimmed.split('.').next().unwrap_or(trimmed);
        let upper = stem.to_ascii_uppercase();
        if matches!(
            upper.as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        ) {
            return true;
        }
    }
    false
}

fn is_unc_or_device_path(trimmed: &str, path: &Path) -> bool {
    let normalized = trimmed.replace('/', "\\");
    if normalized.starts_with(r"\\") {
        return true;
    }
    if has_ntfs_ads_colon(trimmed) || is_windows_reserved_device_name(path) {
        return true;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if let Some(Component::Prefix(prefix)) = path.components().next() {
            if matches!(
                prefix.kind(),
                Prefix::UNC(_, _)
                    | Prefix::VerbatimUNC(_, _)
                    | Prefix::Verbatim(_)
                    | Prefix::DeviceNS(_)
            ) {
                return true;
            }
        }
    }
    let _ = path;
    false
}

pub fn reject_unsafe_ipc_path(path: &Path, label: &str, reject_symlink: bool) -> Result<(), String> {
    let s = path.to_string_lossy();
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || is_unc_or_device_path(trimmed, path) {
        return Err(format!("Invalid or network UNC path for {label}."));
    }
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!(
            "Parent traversal ('..') is not allowed in {label} path."
        ));
    }
    if reject_symlink {
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            if meta.file_type().is_symlink() {
                return Err(format!("Symlinks are not allowed for {label}."));
            }
        }
    }
    Ok(())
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

pub fn allow_asset_if_media(app: &tauri::AppHandle, path_str: &str) {
    use tauri::Manager;
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return;
    }
    let p = Path::new(trimmed);
    let allowed = ["mp4", "mov", "mkv", "webm", "jpg", "jpeg", "png", "webp"];
    if validate_allowed_extension(p, &allowed, "media").is_err() {
        return;
    }
    if reject_unsafe_ipc_path(p, "media asset", true).is_err() {
        return;
    }
    let Ok(canon) = std::fs::canonicalize(p) else {
        return;
    };
    if is_canonical_inside_data_dir(&canon) {
        return;
    }
    if validate_allowed_extension(&canon, &allowed, "media").is_ok() {
        let _ = app.asset_protocol_scope().allow_file(&canon);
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
    let clean_opt = |slot: &mut serde_json::Value| {
        if let Some(raw) = slot.as_str() {
            let trimmed = raw.trim();
            if !trimmed.is_empty()
                && reject_unsafe_ipc_path(Path::new(trimmed), "workspace path", false).is_err()
            {
                *slot = serde_json::Value::Null;
            }
        }
    };

    if let Some(proj) = val.get_mut("project").and_then(|v| v.as_object_mut()) {
        for key in ["root_dir", "master_video_path", "share_video_path"] {
            if let Some(slot) = proj.get_mut(key) {
                clean_opt(slot);
            }
        }
    }
    for key in [
        "project_path_input",
        "yt_thumb_path",
        "yt_srt_path",
        "bgm_path",
        "watermark_path",
        "active_clip_path",
    ] {
        if let Some(slot) = val.get_mut(key) {
            clean_opt(slot);
        }
    }
    if let Some(clips) = val.get_mut("rendered_clips").and_then(|v| v.as_array_mut()) {
        for clip in clips {
            if let Some(obj) = clip.as_object_mut() {
                for key in ["output_path", "thumbnail_path"] {
                    if let Some(slot) = obj.get_mut(key) {
                        clean_opt(slot);
                    }
                }
            }
        }
    }
}

pub fn authorize_workspace_media(app: &tauri::AppHandle, val: &serde_json::Value) {
    let try_allow = |opt_path: Option<&str>| {
        if let Some(raw) = opt_path {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let p = Path::new(trimmed);
                if reject_unsafe_ipc_path(p, "workspace media", true).is_ok() && p.is_file() {
                    allow_asset_if_media(app, trimmed);
                }
            }
        }
    };

    try_allow(val["project"]["master_video_path"].as_str());
    try_allow(val["project"]["share_video_path"].as_str());
    try_allow(val["yt_thumb_path"].as_str());
    if let Some(clips) = val["rendered_clips"].as_array() {
        for clip in clips {
            try_allow(clip["output_path"].as_str());
            try_allow(clip["thumbnail_path"].as_str());
        }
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
}
