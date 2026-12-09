use std::path::{Component, Path, PathBuf};

/// Disarmable RAII guard that removes a temporary/partial file on `Drop`
/// unless `.disarm()` is called (typically right after an atomic rename succeeds).
pub struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    pub fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn disarm(&mut self) -> Option<PathBuf> {
        self.path.take()
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(p) = self.path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Strips the Windows extended-length verbatim drive prefix (`\\?\X:\...` -> `X:\...`)
/// produced by `std::fs::canonicalize`, while preserving UNC verbatim paths (`\\?\UNC\...`)
/// so downstream UNC validators continue to reject them.
pub fn strip_windows_verbatim_drive_prefix(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            let bytes = rest.as_bytes();
            let is_drive = bytes.len() >= 2
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && matches!(bytes.get(2), Some(b'\\') | Some(b'/') | None);
            if is_drive {
                return PathBuf::from(rest);
            }
        }
        path.to_path_buf()
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

/// Detects NTFS Alternate Data Stream colons (`file.mp4:stream`) while allowing a standard
/// Windows drive-letter prefix (`C:\...` or `C:/...`).
pub fn has_ntfs_ads_colon(trimmed: &str) -> bool {
    let bytes = trimmed.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b':' {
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

/// Detects Windows reserved DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`,
/// `LPT1`..`LPT9`) in any path component, including extension/trailing-dot/space variants.
pub fn is_windows_reserved_device_name(path: &Path) -> bool {
    for comp in path.components() {
        let Component::Normal(part) = comp else {
            continue;
        };
        let raw = part.to_string_lossy();
        for segment in raw.split(['/', '\\']) {
            let trimmed = segment.trim_end_matches([' ', '.']);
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
    }
    false
}

/// Returns `true` if `trimmed`/`path` represents a UNC network share (`\\`, `//`, `/\`, `\/`),
/// a Windows device namespace (`\\.\`, `\\?\`), an NTFS ADS stream, or a reserved DOS device name.
pub fn is_unc_or_device_path(trimmed: &str, path: &Path) -> bool {
    let normalized = trimmed.replace('/', "\\");
    if normalized.starts_with(r"\\") {
        return true;
    }
    if has_ntfs_ads_colon(trimmed) || is_windows_reserved_device_name(path) {
        return true;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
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

/// Validates a local filesystem path against empty strings, CLI flag injection (`-`),
/// UNC/device/ADS/reserved names, parent directory traversal (`..`), and optional symlinks.
pub fn reject_unsafe_local_path(
    path: &Path,
    label: &str,
    reject_symlink: bool,
) -> std::result::Result<(), String> {
    let s = path.to_string_lossy();
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || is_unc_or_device_path(trimmed, path) {
        return Err(format!("Invalid or network UNC path for {label}."));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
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

/// Normalizes an existing or not-yet-created path by canonicalizing its deepest existing ancestor
/// and lowercasing drive paths on Windows for safe prefix containment checks.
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
        let stripped = strip_windows_verbatim_drive_prefix(&out);
        PathBuf::from(stripped.to_string_lossy().to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        out
    }
}

/// Returns `true` when `path` resolves inside KanalCast's internal config/data directory
/// (`%APPDATA%\kanalcast` or `KANALCAST_DATA_DIR`), failing closed if `data_dir()` cannot be resolved.
pub fn is_inside_data_dir(path: &Path) -> bool {
    let Ok(dir) = crate::config::data_dir() else {
        return true;
    };
    let norm_dir = normalize_path_for_compare(&dir);
    let norm_target = normalize_path_for_compare(path);
    norm_target.starts_with(&norm_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_file_guard_removes_on_drop_and_keeps_when_disarmed() {
        let dir = std::env::temp_dir().join("kanalcast-path-safety-tests");
        let _ = std::fs::create_dir_all(&dir);
        let p1 = dir.join(format!("drop_{}.tmp", uuid::Uuid::new_v4()));
        let p2 = dir.join(format!("keep_{}.tmp", uuid::Uuid::new_v4()));
        std::fs::write(&p1, b"a").unwrap();
        std::fs::write(&p2, b"b").unwrap();

        {
            let _g1 = TempFileGuard::new(p1.clone());
            let mut g2 = TempFileGuard::new(p2.clone());
            g2.disarm();
        }
        assert!(!p1.exists());
        assert!(p2.exists());
        let _ = std::fs::remove_file(&p2);
    }

    #[test]
    fn rejects_reserved_device_names_and_ads() {
        assert!(reject_unsafe_local_path(Path::new("C:\\tmp\\CON.mp4"), "video", false).is_err());
        assert!(reject_unsafe_local_path(Path::new("/tmp/CON.mp4"), "video", false).is_err());
        assert!(reject_unsafe_local_path(Path::new("NUL"), "video", false).is_err());
        assert!(reject_unsafe_local_path(Path::new("foo.mp4:ads"), "video", false).is_err());
        assert!(reject_unsafe_local_path(Path::new(r"\\server\share\a.mp4"), "video", false).is_err());
        assert!(reject_unsafe_local_path(Path::new(r"C:\Videos\clip.mp4"), "video", false).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn strip_windows_verbatim_drive_prefix_handles_drive_and_preserves_unc() {
        let drive = strip_windows_verbatim_drive_prefix(Path::new(r"\\?\D:\Videos\sub.srt"));
        assert_eq!(drive, PathBuf::from(r"D:\Videos\sub.srt"));
        assert!(reject_unsafe_local_path(&drive, "subtitle", false).is_ok());

        let unc = strip_windows_verbatim_drive_prefix(Path::new(r"\\?\UNC\server\share\sub.srt"));
        assert_eq!(unc, PathBuf::from(r"\\?\UNC\server\share\sub.srt"));
        assert!(reject_unsafe_local_path(&unc, "subtitle", false).is_err());
    }
}
