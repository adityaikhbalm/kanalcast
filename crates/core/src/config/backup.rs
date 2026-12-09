use super::{
    atomic_rename_with_retry, atomic_write_file, config_rmw_lock, data_dir,
    validate_app_config_security, AppConfig,
};
use crate::error::{KanalCastError, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zeroize::Zeroizing;

pub(super) const BACKUP_MAGIC_V1: &[u8; 6] = b"KCBKP1";
pub(super) const BACKUP_MAGIC_V2: &[u8; 6] = b"KCBKP2";
pub(super) const BACKUP_KDF_ROUNDS_V1: u32 = 50_000;
const BACKUP_KDF_ROUNDS_V2: u32 = 600_000;

pub(super) fn derive_backup_key_with_rounds(passphrase: &str, salt: &[u8; 16], rounds: u32) -> [u8; 32] {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    type HmacSha256 = Hmac<Sha256>;
    // PBKDF2-HMAC-SHA256 single 32-byte block (RFC 2898) using existing hmac + sha2 crates.
    let mut mac = <HmacSha256 as Mac>::new_from_slice(passphrase.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(salt);
    mac.update(&1u32.to_be_bytes());
    let mut u: [u8; 32] = mac.finalize().into_bytes().into();
    let mut out = u;
    for _ in 1..rounds {
        let mut step = <HmacSha256 as Mac>::new_from_slice(passphrase.as_bytes())
            .expect("HMAC accepts any key length");
        step.update(&u);
        u = step.finalize().into_bytes().into();
        for i in 0..32 {
            out[i] ^= u[i];
        }
    }
    out
}

/// Exports `config.toml` and a consistent SQLite Online Backup snapshot of `kanalcast.db`
/// (NEVER secrets or OAuth tokens) into a portable `.zip` archive, optionally encrypted with
/// AES-256-GCM (`KCBKP2`, 600k PBKDF2-HMAC-SHA256 + header AAD) using `passphrase`.
pub fn export_workspace_backup(
    db: &crate::db::Database,
    dest_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    let cfg_dir = data_dir()?;
    let tmp_db = crate::http::kanalcast_backup_temp_dir()
        .join(format!("kanalcast_backup_export_{}.db", Uuid::new_v4()));
    let _tmp_db_guard = crate::path_safety::TempFileGuard::new(tmp_db.clone());
    db.export_snapshot_to_file(&tmp_db)?;
    export_workspace_backup_from_sources(&cfg_dir, Some(&tmp_db), dest_path, passphrase)
}

pub(super) fn export_workspace_backup_from_sources(
    cfg_dir: &Path,
    db_snapshot_path: Option<&Path>,
    dest_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    use aes_gcm::{
        aead::{Aead, Payload},
        Aes256Gcm, KeyInit, Nonce,
    };
    use rand::RngCore;
    use zip::write::SimpleFileOptions;

    let pass = passphrase.map(str::trim).filter(|s| !s.is_empty());
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // Stream ZIP directly to a staging file on disk to avoid buffering full DB + ZIP in RAM.
    let tmp_zip = crate::http::kanalcast_backup_temp_dir()
        .join(format!("kanalcast_backup_stage_{}.zip", Uuid::new_v4()));
    let tmp_zip_guard = crate::path_safety::TempFileGuard::new(tmp_zip.clone());
    let mut included = Vec::new();
    {
        let zip_file = std::fs::File::create(&tmp_zip)?;
        let mut zw = zip::ZipWriter::new(std::io::BufWriter::new(zip_file));
        let opts = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        let cfg_src = cfg_dir.join("config.toml");
        if cfg_src.is_file() {
            let raw_cfg = std::fs::read_to_string(&cfg_src)?;
            let out_cfg_bytes = if pass.is_none() {
                // Unencrypted backups must never leak bearer-secret webhook URLs.
                if let Ok(mut parsed) = toml::from_str::<AppConfig>(&raw_cfg) {
                    parsed.alert_webhook_url.clear();
                    toml::to_string_pretty(&parsed)
                        .map(|s| s.into_bytes())
                        .unwrap_or_else(|_| raw_cfg.into_bytes())
                } else {
                    raw_cfg.into_bytes()
                }
            } else {
                raw_cfg.into_bytes()
            };
            zw.start_file("config.toml", opts)
                .map_err(|e| KanalCastError::Config(format!("Backup zip failed: {e}")))?;
            zw.write_all(&out_cfg_bytes)?;
            included.push("config.toml".to_string());
        }

        let fallback_db = cfg_dir.join("kanalcast.db");
        let db_src = db_snapshot_path.unwrap_or(&fallback_db);
        if db_src.is_file() {
            let mut f = std::fs::File::open(db_src)?;
            zw.start_file("kanalcast.db", opts)
                .map_err(|e| KanalCastError::Config(format!("Backup zip failed: {e}")))?;
            std::io::copy(&mut f, &mut zw)?;
            included.push("kanalcast.db".to_string());
        }
        let mut inner = zw
            .finish()
            .map_err(|e| KanalCastError::Config(format!("Backup zip finish failed: {e}")))?;
        inner.flush()?;
        inner
            .into_inner()
            .map_err(|e| KanalCastError::Io(e.into_error()))?
            .sync_all()?;
    }

    if let Some(pw) = pass {
        let plain_zip = Zeroizing::new(std::fs::read(&tmp_zip)?);
        let mut salt = [0u8; 16];
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut salt);
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let key = Zeroizing::new(derive_backup_key_with_rounds(pw, &salt, BACKUP_KDF_ROUNDS_V2));
        let cipher = Aes256Gcm::new_from_slice(&*key)
            .map_err(|e| KanalCastError::Crypto(e.to_string()))?;
        let mut aad = [0u8; 34];
        aad[..6].copy_from_slice(BACKUP_MAGIC_V2);
        aad[6..22].copy_from_slice(&salt);
        aad[22..34].copy_from_slice(&nonce_bytes);
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: plain_zip.as_slice(),
                    aad: &aad,
                },
            )
            .map_err(|e| KanalCastError::Crypto(format!("Backup encryption failed: {e}")))?;
        drop(plain_zip);
        let mut out = Vec::with_capacity(34 + ct.len());
        out.extend_from_slice(&aad);
        out.extend_from_slice(&ct);
        atomic_write_file(dest_path, &out, false)?;
    } else {
        // Stream unencrypted ZIP to a temp sibling beside `dest_path`, sync, then atomically rename.
        let file_name = dest_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("backup.zip");
        let dest_tmp = dest_path.with_file_name(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
        let mut dest_tmp_guard = crate::path_safety::TempFileGuard::new(dest_tmp.clone());
        {
            let mut src = std::fs::File::open(&tmp_zip)?;
            let mut dst = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&dest_tmp)?;
            std::io::copy(&mut src, &mut dst)?;
            dst.sync_all()?;
        }
        atomic_rename_with_retry(&dest_tmp, dest_path)?;
        dest_tmp_guard.disarm();
        let _ = tmp_zip_guard.path();
    }
    Ok(included)
}

#[cfg(test)]
pub(super) fn export_workspace_backup_from_dir(
    cfg_dir: &Path,
    dest_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    export_workspace_backup_from_sources(cfg_dir, None, dest_path, passphrase)
}

/// Restores `config.toml` and/or `kanalcast.db` into a live open `Database` connection using the
/// SQLite Online Backup API so WAL files are never corrupted or hit by Windows file-lock errors.
/// Validates ALL archive entries completely (including security validators and SQLite integrity)
/// before mutating either `config.toml` or `kanalcast.db`.
pub fn import_workspace_backup_with_db(
    db: &crate::db::Database,
    src_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    let cfg_dir = data_dir()?;
    import_workspace_backup_into_dir_and_db(&cfg_dir, Some(db), src_path, passphrase)
}

/// Restores `config.toml` and/or `kanalcast.db` when no live `Database` connection is open.
pub fn import_workspace_backup(
    src_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    let cfg_dir = data_dir()?;
    import_workspace_backup_into_dir_and_db(&cfg_dir, None, src_path, passphrase)
}

pub(super) fn import_workspace_backup_into_dir_and_db(
    cfg_dir: &Path,
    live_db: Option<&crate::db::Database>,
    src_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    use aes_gcm::{
        aead::{Aead, Payload},
        Aes256Gcm, KeyInit, Nonce,
    };
    use std::io::Read;

    const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
    const MAX_DB_BYTES: u64 = 200 * 1024 * 1024;

    let meta = std::fs::metadata(src_path)?;
    if meta.len() > 256 * 1024 * 1024 {
        return Err(KanalCastError::Validation(
            "Backup file exceeds 256 MB safety limit.".into(),
        ));
    }

    // Check magic header before reading the full file into memory so unencrypted ZIPs stream
    // directly from disk without copying up to 256 MB into RAM.
    let mut header = [0u8; 6];
    let header_len = {
        let mut f = std::fs::File::open(src_path)?;
        f.read(&mut header)?
    };
    let is_encrypted = header_len == 6
        && (&header == BACKUP_MAGIC_V2 || &header == BACKUP_MAGIC_V1);

    let staged_zip_path: PathBuf;
    let _staged_zip_guard: Option<crate::path_safety::TempFileGuard>;
    if is_encrypted {
        let raw = std::fs::read(src_path)?;
        let is_v2 = raw.starts_with(BACKUP_MAGIC_V2);
        if raw.len() < 6 + 16 + 12 + 16 {
            return Err(KanalCastError::Crypto("Malformed encrypted backup file.".into()));
        }
        let pw = passphrase
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                KanalCastError::Crypto(
                    "This backup is encrypted; enter its passphrase to restore.".into(),
                )
            })?;
        let mut salt = [0u8; 16];
        salt.copy_from_slice(&raw[6..22]);
        let nonce = Nonce::from_slice(&raw[22..34]);
        let rounds = if is_v2 {
            BACKUP_KDF_ROUNDS_V2
        } else {
            BACKUP_KDF_ROUNDS_V1
        };
        let key = Zeroizing::new(derive_backup_key_with_rounds(pw, &salt, rounds));
        let cipher = Aes256Gcm::new_from_slice(&*key)
            .map_err(|e| KanalCastError::Crypto(e.to_string()))?;
        let plain_zip = Zeroizing::new(if is_v2 {
            cipher
                .decrypt(
                    nonce,
                    Payload {
                        msg: &raw[34..],
                        aad: &raw[..34],
                    },
                )
                .map_err(|_| {
                    KanalCastError::Crypto("Wrong backup passphrase or corrupted archive.".into())
                })?
        } else {
            cipher.decrypt(nonce, &raw[34..]).map_err(|_| {
                KanalCastError::Crypto("Wrong backup passphrase or corrupted archive.".into())
            })?
        });
        drop(raw);
        let tmp_zip = crate::http::kanalcast_backup_temp_dir()
            .join(format!("kanalcast_backup_dec_{}.zip", Uuid::new_v4()));
        let guard = crate::path_safety::TempFileGuard::new(tmp_zip.clone());
        atomic_write_file(&tmp_zip, &plain_zip, true)?;
        drop(plain_zip);
        staged_zip_path = tmp_zip;
        _staged_zip_guard = Some(guard);
    } else {
        staged_zip_path = src_path.to_path_buf();
        _staged_zip_guard = None;
    }

    let zip_file = std::fs::File::open(&staged_zip_path)?;
    let mut zr = zip::ZipArchive::new(zip_file)
        .map_err(|e| KanalCastError::Validation(format!("Invalid backup zip archive: {e}")))?;

    let mut validated_config_toml: Option<String> = None;
    let mut staged_db_guard: Option<crate::path_safety::TempFileGuard> = None;

    // Phase 1: Decompress with hard byte limits (streaming DB directly to disk) and validate ALL
    // entries before mutating live config/DB.
    for i in 0..zr.len() {
        let entry = zr
            .by_index(i)
            .map_err(|e| KanalCastError::Validation(format!("Backup read error: {e}")))?;
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|e| KanalCastError::Validation(format!("Invalid backup entry name: {e}")))?
            .to_string();
        if name != "config.toml" && name != "kanalcast.db" {
            continue;
        }

        if name == "config.toml" {
            let mut buf = Vec::new();
            let mut limited = entry.take(MAX_CONFIG_BYTES + 1);
            limited.read_to_end(&mut buf)?;
            if (buf.len() as u64) > MAX_CONFIG_BYTES {
                return Err(KanalCastError::Validation(format!(
                    "Backup entry '{name}' exceeds safety size limit ({MAX_CONFIG_BYTES} bytes)."
                )));
            }
            let txt = String::from_utf8(buf).map_err(|_| {
                KanalCastError::Validation("Backup config.toml is not valid UTF-8.".into())
            })?;
            let mut parsed_cfg: AppConfig = toml::from_str(&txt)
                .map_err(|e| KanalCastError::Validation(format!("Invalid backup config.toml: {e}")))?;
            // Reject unsafe/malicious paths (UNC, traversal, ADS, bad filenames, invalid URLs).
            validate_app_config_security(&parsed_cfg, false)?;
            // If a cross-machine or custom local FFmpeg/FFprobe path does not live inside this
            // machine's managed `<data_dir>/bin`, reset it safely to this host's default binary
            // instead of aborting the entire workspace restore (symlinks are still rejected).
            if super::validate_config_binary_field(&parsed_cfg.ffmpeg_bin, "ffmpeg", true).is_err() {
                if std::fs::symlink_metadata(Path::new(parsed_cfg.ffmpeg_bin.trim()))
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false)
                {
                    return Err(KanalCastError::Validation(
                        "Backup config contains a symlink for 'ffmpeg', which is not permitted.".into(),
                    ));
                }
                parsed_cfg.ffmpeg_bin = super::detect_default_binary("ffmpeg");
            }
            if super::validate_config_binary_field(&parsed_cfg.ffprobe_bin, "ffprobe", true).is_err() {
                if std::fs::symlink_metadata(Path::new(parsed_cfg.ffprobe_bin.trim()))
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false)
                {
                    return Err(KanalCastError::Validation(
                        "Backup config contains a symlink for 'ffprobe', which is not permitted.".into(),
                    ));
                }
                parsed_cfg.ffprobe_bin = super::detect_default_binary("ffprobe");
            }
            let clean_toml = toml::to_string_pretty(&parsed_cfg).map_err(|e| {
                KanalCastError::Config(format!("Failed to re-serialize backup config: {e}"))
            })?;
            validated_config_toml = Some(clean_toml);
        } else if name == "kanalcast.db" {
            let tmp_db = crate::http::kanalcast_backup_temp_dir()
                .join(format!("kanalcast_backup_import_{}.db", Uuid::new_v4()));
            let guard = crate::path_safety::TempFileGuard::new(tmp_db.clone());
            let mut limited = entry.take(MAX_DB_BYTES + 1);
            let mut written: u64 = 0;
            let mut sqlite_header = [0u8; 16];
            let mut header_filled = 0usize;
            {
                let mut out_f = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&tmp_db)?;
                let mut chunk = [0u8; 64 * 1024];
                loop {
                    let n = limited.read(&mut chunk)?;
                    if n == 0 {
                        break;
                    }
                    written = written.saturating_add(n as u64);
                    if written > MAX_DB_BYTES {
                        return Err(KanalCastError::Validation(format!(
                            "Backup entry '{name}' exceeds safety size limit ({MAX_DB_BYTES} bytes)."
                        )));
                    }
                    if header_filled < 16 {
                        let take = (16 - header_filled).min(n);
                        sqlite_header[header_filled..header_filled + take]
                            .copy_from_slice(&chunk[..take]);
                        header_filled += take;
                    }
                    out_f.write_all(&chunk[..n])?;
                }
                out_f.sync_all()?;
            }
            if header_filled < 16 || &sqlite_header != b"SQLite format 3\0" {
                return Err(KanalCastError::Validation(
                    "Backup kanalcast.db does not have a valid SQLite header.".into(),
                ));
            }
            // Verify SQLite integrity & schema version before touching config.toml or live DB.
            // Open the isolated staged copy read-write so legacy v0.4.0 WAL-mode snapshots can
            // switch cleanly to DELETE mode without leaving orphaned `-shm`/`-wal` sidecars.
            let check_conn = rusqlite::Connection::open(&tmp_db)?;
            let _ = check_conn.pragma_update(None, "journal_mode", "DELETE");
            let src_ver: i32 =
                check_conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if src_ver > crate::db::CURRENT_SCHEMA_VERSION {
                drop(check_conn);
                return Err(KanalCastError::Validation(format!(
                    "Backup database schema v{src_ver} is newer than this version of KanalCast (v{}). Update KanalCast first.",
                    crate::db::CURRENT_SCHEMA_VERSION
                )));
            }
            let qc: String = check_conn.pragma_query_value(None, "quick_check", |r| r.get(0))?;
            drop(check_conn);
            let _ = std::fs::remove_file(format!("{}-wal", tmp_db.display()));
            let _ = std::fs::remove_file(format!("{}-shm", tmp_db.display()));
            if !qc.eq_ignore_ascii_case("ok") {
                return Err(KanalCastError::Validation(format!(
                    "Backup kanalcast.db failed SQLite integrity check: {qc}"
                )));
            }
            staged_db_guard = Some(guard);
        }
    }

    if validated_config_toml.is_none() && staged_db_guard.is_none() {
        return Err(KanalCastError::Validation(
            "Backup archive contains neither config.toml nor kanalcast.db.".into(),
        ));
    }

    // Phase 2: Commit validated artifacts.
    let mut restored = Vec::new();
    if let Some(ref db_guard) = staged_db_guard {
        if let Some(tmp_db) = db_guard.path() {
            if let Some(db) = live_db {
                db.restore_from_file(tmp_db)?;
            } else {
                let target = cfg_dir.join("kanalcast.db");
                let db_opened = crate::db::Database::open(&target)?;
                db_opened.restore_from_file(tmp_db)?;
            }
            restored.push("kanalcast.db".to_string());
        }
    }

    if let Some(clean_toml) = validated_config_toml {
        let target = cfg_dir.join("config.toml");
        let _cfg_guard = config_rmw_lock().lock().ok();
        atomic_write_file(&target, clean_toml.as_bytes(), false)?;
        restored.push("config.toml".to_string());
    }

    Ok(restored)
}

#[cfg(test)]
pub(super) fn import_workspace_backup_into_dir(
    cfg_dir: &Path,
    src_path: &Path,
    passphrase: Option<&str>,
) -> Result<Vec<String>> {
    import_workspace_backup_into_dir_and_db(cfg_dir, None, src_path, passphrase)
}

