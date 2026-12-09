use anyhow::Result;
use kanalcast_core::config::Zeroizing;
use kanalcast_core::path_safety::{is_inside_data_dir, reject_unsafe_local_path};
use std::io::Read;
use std::path::Path;

pub const MAX_STDIN_SECRET_BYTES: usize = 16 * 1024;

pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mov", "mkv", "webm", "m4v"];
pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp"];
pub const SRT_EXTENSIONS: &[&str] = &["srt"];

/// Validates a user-supplied CLI path against Windows/local path safety rules,
/// KanalCast internal `data_dir` isolation, optional symlink rejection, and optional extension allowlist.
pub fn validate_cli_path(
    path: &Path,
    label: &str,
    allowed_exts: Option<&[&str]>,
    reject_symlink: bool,
) -> Result<()> {
    reject_unsafe_local_path(path, label, reject_symlink).map_err(|e| anyhow::anyhow!(e))?;
    if is_inside_data_dir(path) {
        anyhow::bail!("Refusing to access {label} inside KanalCast internal config directory.");
    }
    if let Some(allowed) = allowed_exts {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !allowed.iter().any(|a| *a == ext) {
            anyhow::bail!(
                "Unsupported {label} file extension '.{ext}'. Allowed: {}.",
                allowed.join(", ")
            );
        }
    }
    Ok(())
}

/// Reads a bounded, zeroized secret or OAuth callback payload from any `Read` source (capped at 16 KiB).
pub fn read_secret_from_reader<R: Read>(reader: R, label: &str) -> Result<Zeroizing<String>> {
    let mut raw = Zeroizing::new(Vec::new());
    let limit = (MAX_STDIN_SECRET_BYTES + 1) as u64;
    reader.take(limit).read_to_end(&mut raw)?;
    if raw.len() > MAX_STDIN_SECRET_BYTES {
        anyhow::bail!(
            "{label} from stdin exceeded maximum allowed length ({MAX_STDIN_SECRET_BYTES} bytes)."
        );
    }
    let text = Zeroizing::new(
        String::from_utf8(std::mem::take(&mut *raw))
            .map_err(|_| anyhow::anyhow!("{label} from stdin must be valid UTF-8."))?,
    );
    Ok(Zeroizing::new(text.trim().to_string()))
}

/// Reads a bounded, zeroized secret from standard input.
pub fn read_secret_from_stdin(label: &str) -> Result<Zeroizing<String>> {
    read_secret_from_reader(std::io::stdin().lock(), label)
}
