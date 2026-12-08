use crate::config::data_dir;
#[cfg(target_os = "windows")]
use crate::config::AppConfig;
use crate::error::{KanalCastError, Result};
#[cfg(target_os = "windows")]
use crate::http::download_client;
use crate::models::FfmpegDownloadProgress;
#[cfg(target_os = "windows")]
use crate::process_guard::BackgroundConcurrency;
#[cfg(target_os = "windows")]
use sha2::{Digest, Sha256};
#[cfg(any(target_os = "windows", test))]
use std::io::Read;
#[cfg(any(target_os = "windows", test))]
use std::path::Path;
use std::path::PathBuf;
#[cfg(target_os = "windows")]
use tokio::io::AsyncWriteExt;

pub const FFMPEG_WINDOWS_VERSION: &str = "9.1";
pub const FFMPEG_WINDOWS_ZIP_URL: &str =
    "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip";
pub const FFMPEG_WINDOWS_ZIP_SHA256: &str =
    "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd";
#[cfg(target_os = "windows")]
const FFMPEG_WINDOWS_FALLBACK_SIZE: u64 = 119_467_219;

pub fn managed_ffmpeg_dir() -> Result<PathBuf> {
    let dir = data_dir()?.join("bin");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn managed_ffmpeg_paths() -> Result<(PathBuf, PathBuf)> {
    let dir = managed_ffmpeg_dir()?;
    if cfg!(windows) {
        Ok((dir.join("ffmpeg.exe"), dir.join("ffprobe.exe")))
    } else {
        Ok((dir.join("ffmpeg"), dir.join("ffprobe")))
    }
}

/// Safely extracts ONLY `ffmpeg.exe` and `ffprobe.exe` from a verified FFmpeg essentials `.zip`
/// into `target_dir`, ignoring all other entries and neutralizing any Zip Slip path segments.
#[cfg(any(target_os = "windows", test))]
fn extract_ffmpeg_binaries_from_zip(zip_path: &Path, target_dir: &Path) -> Result<(PathBuf, PathBuf)> {
    std::fs::create_dir_all(target_dir)?;
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| KanalCastError::Media(format!("Failed to open FFmpeg zip archive: {e}")))?;

    let mut extracted_ffmpeg: Option<PathBuf> = None;
    let mut extracted_ffprobe: Option<PathBuf> = None;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| KanalCastError::Media(format!("FFmpeg zip read error: {e}")))?;
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        let raw_name = entry
            .name()
            .map_err(|e| KanalCastError::Media(format!("Invalid FFmpeg zip entry name: {e}")))?
            .replace('\\', "/");
        if raw_name.contains("..") || raw_name.starts_with('/') {
            continue;
        }
        let file_name = Path::new(&raw_name)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        let target_name = match file_name.as_str() {
            "ffmpeg.exe" => "ffmpeg.exe",
            "ffprobe.exe" => "ffprobe.exe",
            _ => continue,
        };

        // Guard against oversized corrupted entries (each static binary is < 250 MB).
        if entry.size() > 260 * 1024 * 1024 {
            return Err(KanalCastError::Media(format!(
                "FFmpeg archive entry '{target_name}' exceeds safety size limit."
            )));
        }

        let tmp_out = target_dir.join(format!("{target_name}.{}.tmp", uuid::Uuid::new_v4()));
        let mut tmp_guard = crate::path_safety::TempFileGuard::new(tmp_out.clone());
        let final_out = target_dir.join(target_name);
        {
            let mut out = std::fs::File::create(&tmp_out)?;
            let mut buf = [0u8; 64 * 1024];
            let mut written: u64 = 0;
            loop {
                let n = entry.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                written += n as u64;
                if written > 260 * 1024 * 1024 {
                    drop(out);
                    return Err(KanalCastError::Media(format!(
                        "Extracted '{target_name}' exceeded safety size limit."
                    )));
                }
                std::io::Write::write_all(&mut out, &buf[..n])?;
            }
            out.sync_all()?;
        }
        crate::config::atomic_rename_with_retry(&tmp_out, &final_out)?;
        tmp_guard.disarm();

        if target_name == "ffmpeg.exe" {
            extracted_ffmpeg = Some(final_out);
        } else {
            extracted_ffprobe = Some(final_out);
        }
        if extracted_ffmpeg.is_some() && extracted_ffprobe.is_some() {
            break;
        }
    }

    match (extracted_ffmpeg, extracted_ffprobe) {
        (Some(ff), Some(fp)) => Ok((ff, fp)),
        _ => Err(KanalCastError::Media(
            "FFmpeg archive did not contain both ffmpeg.exe and ffprobe.exe.".into(),
        )),
    }
}

/// Downloads the pinned official Windows FFmpeg essentials build, verifies its SHA-256 digest,
/// extracts `ffmpeg.exe` & `ffprobe.exe` into `<data_dir>/bin/`, and updates `config.toml`.
pub async fn download_and_install_ffmpeg<F>(mut on_progress: F) -> Result<(String, String)>
where
    F: FnMut(FfmpegDownloadProgress),
{
    #[cfg(not(target_os = "windows"))]
    {
        let _ = &mut on_progress;
        Err(KanalCastError::Config(
            "One-click FFmpeg installer currently targets Windows builds; install ffmpeg via your OS package manager.".into(),
        ))
    }

    #[cfg(target_os = "windows")]
    {
        let _permit = BackgroundConcurrency::global().acquire_network_io().await;
        let bin_dir = managed_ffmpeg_dir()?;
        let part_zip = bin_dir.join(format!("ffmpeg-essentials-{}.zip.part", uuid::Uuid::new_v4()));
        let _part_zip_guard = crate::path_safety::TempFileGuard::new(part_zip.clone());
        const MAX_FFMPEG_DOWNLOAD_BYTES: u64 = 300 * 1024 * 1024;

        on_progress(FfmpegDownloadProgress {
            stage: format!("Connecting to FFmpeg {FFMPEG_WINDOWS_VERSION} release..."),
            percent: 1,
            downloaded_mb: 0.0,
            total_mb: (FFMPEG_WINDOWS_FALLBACK_SIZE as f64) / 1_048_576.0,
        });

        let client = download_client();
        let mut resp = client.get(FFMPEG_WINDOWS_ZIP_URL).send().await?;
        if !resp.status().is_success() {
            return Err(KanalCastError::Media(format!(
                "Failed to download FFmpeg archive (HTTP {})",
                resp.status()
            )));
        }

        let total_bytes = resp
            .content_length()
            .unwrap_or(FFMPEG_WINDOWS_FALLBACK_SIZE);
        let mut file = tokio::fs::File::create(&part_zip).await?;
        let mut hasher = Sha256::new();
        let mut downloaded: u64 = 0;
        let mut last_pct: u8 = 0;

        while let Some(chunk) = resp.chunk().await? {
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if downloaded > MAX_FFMPEG_DOWNLOAD_BYTES {
                drop(file);
                let _ = tokio::fs::remove_file(&part_zip).await;
                return Err(KanalCastError::Media(
                    "FFmpeg download exceeded 300 MB safety limit.".into(),
                ));
            }
            file.write_all(&chunk).await?;
            hasher.update(&chunk);
            let pct = downloaded
                .saturating_mul(85)
                .checked_div(total_bytes)
                .unwrap_or(0)
                .min(85) as u8;
            if pct > last_pct {
                last_pct = pct;
                on_progress(FfmpegDownloadProgress {
                    stage: format!("Downloading FFmpeg {FFMPEG_WINDOWS_VERSION}..."),
                    percent: pct,
                    downloaded_mb: (downloaded as f64) / 1_048_576.0,
                    total_mb: (total_bytes as f64) / 1_048_576.0,
                });
            }
        }
        file.flush().await?;
        drop(file);

        on_progress(FfmpegDownloadProgress {
            stage: "Verifying SHA-256 integrity...".into(),
            percent: 88,
            downloaded_mb: (downloaded as f64) / 1_048_576.0,
            total_mb: (total_bytes as f64) / 1_048_576.0,
        });

        let actual_hex = hex::encode(hasher.finalize());
        if !actual_hex.eq_ignore_ascii_case(FFMPEG_WINDOWS_ZIP_SHA256) {
            let _ = std::fs::remove_file(&part_zip);
            return Err(KanalCastError::Media(format!(
                "FFmpeg SHA-256 verification failed: expected {FFMPEG_WINDOWS_ZIP_SHA256}, got {actual_hex}"
            )));
        }

        on_progress(FfmpegDownloadProgress {
            stage: "Extracting ffmpeg.exe & ffprobe.exe...".into(),
            percent: 93,
            downloaded_mb: (downloaded as f64) / 1_048_576.0,
            total_mb: (total_bytes as f64) / 1_048_576.0,
        });

        let zip_clone = part_zip.clone();
        let dir_clone = bin_dir.clone();
        let (ffmpeg_path, ffprobe_path) =
            tokio::task::spawn_blocking(move || extract_ffmpeg_binaries_from_zip(&zip_clone, &dir_clone))
                .await
                .map_err(|e| KanalCastError::Media(format!("Extraction join error: {e}")))??;
        let _ = std::fs::remove_file(&part_zip);

        let ffmpeg_str = ffmpeg_path.to_string_lossy().into_owned();
        let ffprobe_str = ffprobe_path.to_string_lossy().into_owned();

        let ff_save = ffmpeg_str.clone();
        let fp_save = ffprobe_str.clone();
        tokio::task::spawn_blocking(move || {
            AppConfig::update(|cfg| {
                cfg.ffmpeg_bin = ff_save;
                cfg.ffprobe_bin = fp_save;
            })
        })
        .await
        .map_err(|e| KanalCastError::Config(format!("Config save join error: {e}")))??;

        on_progress(FfmpegDownloadProgress {
            stage: format!("FFmpeg {FFMPEG_WINDOWS_VERSION} installed and ready"),
            percent: 100,
            downloaded_mb: (downloaded as f64) / 1_048_576.0,
            total_mb: (total_bytes as f64) / 1_048_576.0,
        });

        Ok((ffmpeg_str, ffprobe_str))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use uuid::Uuid;
    use zip::write::SimpleFileOptions;

    #[test]
    fn extractor_only_writes_allowlisted_ffmpeg_binaries_and_ignores_traversal() {
        let dir = std::env::temp_dir().join(format!("kanalcast-ffzip-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let zip_file = dir.join("sample.zip");
        let out_dir = dir.join("bin");

        {
            let f = std::fs::File::create(&zip_file).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            zw.start_file("ffmpeg-9.1/bin/ffmpeg.exe", opts).unwrap();
            zw.write_all(b"fake-ffmpeg").unwrap();
            zw.start_file("ffmpeg-9.1/bin/ffprobe.exe", opts).unwrap();
            zw.write_all(b"fake-ffprobe").unwrap();
            zw.start_file("../evil.exe", opts).unwrap();
            zw.write_all(b"nope").unwrap();
            zw.start_file("ffmpeg-9.1/README.txt", opts).unwrap();
            zw.write_all(b"readme").unwrap();
            zw.finish().unwrap();
        }

        let (ff, fp) = extract_ffmpeg_binaries_from_zip(&zip_file, &out_dir).unwrap();
        assert_eq!(std::fs::read(&ff).unwrap(), b"fake-ffmpeg");
        assert_eq!(std::fs::read(&fp).unwrap(), b"fake-ffprobe");
        assert!(!dir.join("evil.exe").exists());
        assert!(!out_dir.join("README.txt").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
