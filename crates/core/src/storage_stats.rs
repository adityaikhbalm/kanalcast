use crate::config::data_dir;
use crate::error::{KanalCastError, Result};
use crate::http::kanalcast_temp_dir;
use crate::models::{StorageBreakdown, StorageCategoryStat};
use std::path::Path;

fn dir_usage_no_symlinks(root: &Path) -> (u64, usize) {
    let Ok(root_meta) = std::fs::symlink_metadata(root) else {
        return (0, 0);
    };
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return (0, 0);
    }
    let mut bytes: u64 = 0;
    let mut files: usize = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.file_type().is_dir() {
                stack.push(path);
            } else if meta.file_type().is_file() {
                bytes = bytes.saturating_add(meta.len());
                files = files.saturating_add(1);
            }
        }
    }
    (bytes, files)
}

fn clear_dir_contents_safe(root: &Path) -> Result<()> {
    let Ok(root_meta) = std::fs::symlink_metadata(root) else {
        return Ok(());
    };
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(root)?.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.file_type().is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
    Ok(())
}

/// Computes local disk usage across KanalCast's managed storage categories:
/// Whisper models, Vision ONNX models, Temporary render/preview cache, and Core App Data (DB/config/FFmpeg).
pub fn inspect_storage_breakdown() -> Result<StorageBreakdown> {
    let base = data_dir()?;
    let whisper_dir = base.join("whisper");
    let vision_dir = crate::vision::vision_models_dir()
        .unwrap_or_else(|_| base.join("vision").join("models"));
    let temp_dir = kanalcast_temp_dir();

    let (whisper_bytes, whisper_files) = dir_usage_no_symlinks(&whisper_dir);
    let (vision_bytes, vision_files) = dir_usage_no_symlinks(&vision_dir);
    let (temp_bytes, temp_files) = dir_usage_no_symlinks(&temp_dir);

    let mut app_bytes: u64 = 0;
    let mut app_files: usize = 0;
    if let Ok(entries) = std::fs::read_dir(&base) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name == "whisper" || name == "vision" || name == "vision_models" {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.file_type().is_dir() {
                let (b, f) = dir_usage_no_symlinks(&path);
                app_bytes = app_bytes.saturating_add(b);
                app_files = app_files.saturating_add(f);
            } else if meta.file_type().is_file() {
                app_bytes = app_bytes.saturating_add(meta.len());
                app_files = app_files.saturating_add(1);
            }
        }
    }

    let categories = vec![
        StorageCategoryStat {
            id: "whisper".into(),
            label: "Whisper Offline Models".into(),
            path: whisper_dir.to_string_lossy().into_owned(),
            bytes: whisper_bytes,
            file_count: whisper_files,
            clearable: true,
        },
        StorageCategoryStat {
            id: "vision".into(),
            label: "Vision ONNX Models".into(),
            path: vision_dir.to_string_lossy().into_owned(),
            bytes: vision_bytes,
            file_count: vision_files,
            clearable: true,
        },
        StorageCategoryStat {
            id: "temp_cache".into(),
            label: "Temp Render & Preview Cache".into(),
            path: temp_dir.to_string_lossy().into_owned(),
            bytes: temp_bytes,
            file_count: temp_files,
            clearable: true,
        },
        StorageCategoryStat {
            id: "app_data".into(),
            label: "Database, Config & Managed Binaries".into(),
            path: base.to_string_lossy().into_owned(),
            bytes: app_bytes,
            file_count: app_files,
            clearable: false,
        },
    ];
    let total_bytes = categories.iter().map(|c| c.bytes).sum();

    Ok(StorageBreakdown {
        total_bytes,
        categories,
    })
}

/// Safely clears a single clearable storage category (`temp_cache`, `whisper`, or `vision`).
/// Core database, `config.toml`, and OS credential secrets are never touched.
pub fn clear_storage_category(category_id: &str) -> Result<StorageBreakdown> {
    let base = data_dir()?;
    match category_id.trim() {
        "temp_cache" => {
            let Some(_permit) =
                crate::process_guard::BackgroundConcurrency::global().try_acquire_heavy_media()
            else {
                return Err(KanalCastError::Validation(
                    "Cannot clear temp cache while a video render, transcription, or analysis job is running.".into(),
                ));
            };
            clear_dir_contents_safe(&kanalcast_temp_dir())?;
            clear_dir_contents_safe(&crate::http::kanalcast_backup_temp_dir())?;
        }
        "whisper" => {
            let Some(_permit) =
                crate::process_guard::BackgroundConcurrency::global().try_acquire_heavy_media()
            else {
                return Err(KanalCastError::Validation(
                    "Cannot clear Whisper models while a transcription, render, or analysis job is running.".into(),
                ));
            };
            clear_dir_contents_safe(&base.join("whisper"))?;
        }
        "vision" => {
            let Some(_permit) =
                crate::process_guard::BackgroundConcurrency::global().try_acquire_heavy_media()
            else {
                return Err(KanalCastError::Validation(
                    "Cannot clear Vision models while a render, transcription, or analysis job is running.".into(),
                ));
            };
            crate::vision::clear_vision_cache();
            let vdir = crate::vision::vision_models_dir()
                .unwrap_or_else(|_| base.join("vision").join("models"));
            clear_dir_contents_safe(&vdir)?;
        }
        other => {
            return Err(KanalCastError::Validation(format!(
                "Storage category '{other}' cannot be cleared."
            )));
        }
    }
    inspect_storage_breakdown()
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn dir_usage_counts_nested_files_and_clear_removes_them() {
        let dir = std::env::temp_dir().join(format!("kanalcast-stat-{}", Uuid::new_v4()));
        let nested = dir.join("sub");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(dir.join("a.bin"), vec![0u8; 1024]).unwrap();
        std::fs::write(nested.join("b.bin"), vec![0u8; 2048]).unwrap();

        let (bytes, files) = dir_usage_no_symlinks(&dir);
        assert_eq!(bytes, 3072);
        assert_eq!(files, 2);

        clear_dir_contents_safe(&dir).unwrap();
        let (bytes_after, files_after) = dir_usage_no_symlinks(&dir);
        assert_eq!(bytes_after, 0);
        assert_eq!(files_after, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_storage_category_rejects_protected_or_unknown_ids() {
        assert!(clear_storage_category("app_data").is_err());
        assert!(clear_storage_category("../secret").is_err());
    }
}
