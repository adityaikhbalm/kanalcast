use kanalcast_core::config::data_dir;
use std::path::{Path, PathBuf};

pub fn map_err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub fn normalize_path_for_compare(path: &Path) -> PathBuf {
    let mut existing: Option<PathBuf> = None;
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = path;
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
    let mut out = existing.unwrap_or_else(|| path.to_path_buf());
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

pub fn is_inside_data_dir(path: &Path) -> bool {
    let Ok(cfg_dir) = data_dir() else {
        return false;
    };
    let norm_dir = normalize_path_for_compare(&cfg_dir);
    let norm_target = normalize_path_for_compare(path);
    norm_target.starts_with(&norm_dir)
}

pub fn reject_unsafe_ipc_path(path: &Path, label: &str, reject_symlink: bool) -> Result<(), String> {
    let s = path.to_string_lossy();
    let trimmed = s.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.starts_with(r"\\")
        || trimmed.starts_with("//")
    {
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
    if trimmed.is_empty() {
        return Err(format!("{expected_stem} binary path cannot be empty."));
    }
    // Reject Windows UNC network shares (`\\host\share\...`) to prevent NTLM leaks & remote execution.
    if trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
        return Err(format!(
            "Network UNC paths are not allowed for '{expected_stem}'."
        ));
    }
    let path = Path::new(trimmed);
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
    if (trimmed.contains('\\') || trimmed.contains('/')) && !path.is_file() {
        return Err(format!(
            "Configured {expected_stem} binary path does not point to an existing file."
        ));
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
    if validate_local_ipc_path(p, "media asset", true).is_err() {
        return;
    }
    let Ok(canon) = std::fs::canonicalize(p) else {
        return;
    };
    if is_inside_data_dir(&canon) {
        return;
    }
    let allowed = ["mp4", "mov", "mkv", "webm", "jpg", "jpeg", "png", "webp"];
    if validate_allowed_extension(&canon, &allowed, "media").is_ok() {
        let _ = app.asset_protocol_scope().allow_file(&canon);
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
        assert!(reject_unsafe_ipc_path(Path::new("../secret.txt"), "test", false).is_err());
        assert!(reject_unsafe_ipc_path(Path::new("clips/demo.mp4"), "test", false).is_ok());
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
