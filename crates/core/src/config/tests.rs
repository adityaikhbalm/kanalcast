use super::*;
use super::backup::*;

#[test]
fn secret_validation_rejects_url_in_api_key_fields() {
    assert!(SecretStore::validate_secret_value(
        SecretKey::LlmApiKeyCompatible,
        "https://api.inferhub.dev/v1"
    )
    .is_err());
    assert!(SecretStore::validate_secret_value(
        SecretKey::LlmApiKey,
        "http://127.0.0.1:11434/v1"
    )
    .is_err());
    assert!(SecretStore::validate_secret_value(
        SecretKey::WhisperApiKey,
        "sk-key with spaces"
    )
    .is_err());
    assert!(SecretStore::validate_secret_value(
        SecretKey::LlmApiKeyCompatible,
        "sk-example-valid-key-1234567890"
    )
    .is_ok());
}

#[test]
fn secret_mask_hint_redacts_safely_and_flags_urls() {
    assert_eq!(
        SecretStore::mask_secret_hint(
            SecretKey::LlmApiKeyCompatible,
            "https://api.inferhub.dev/v1"
        ),
        "INVALID_URL"
    );
    assert_eq!(
        SecretStore::mask_secret_hint(
            SecretKey::LlmApiKeyCompatible,
            "sk-airo-1234567890abcdef"
        ),
        "••••cdef"
    );
    assert_eq!(
        SecretStore::mask_secret_hint(SecretKey::LlmApiKey, "short"),
        "••••••••"
    );
    // OAuth tokens and AES master encryption key never leak trailing characters.
    assert_eq!(
        SecretStore::mask_secret_hint(
            SecretKey::YoutubeRefreshToken,
            "1//0g_very_long_oauth_refresh_token_secret"
        ),
        ""
    );
    assert_eq!(
        SecretStore::mask_secret_hint(
            SecretKey::QueueEncryptionKey,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ),
        ""
    );
}

#[test]
fn reveal_allowlist_forbids_tokens_r2_and_master_keys() {
    assert!(SecretKey::LlmApiKeyCompatible.is_revealable_in_ui());
    assert!(SecretKey::WhisperApiKey.is_revealable_in_ui());
    assert!(!SecretKey::YoutubeRefreshToken.is_revealable_in_ui());
    assert!(!SecretKey::MetaAccessToken.is_revealable_in_ui());
    assert!(!SecretKey::QueueEncryptionKey.is_revealable_in_ui());
    assert!(!SecretKey::R2SecretAccessKey.is_revealable_in_ui());
    assert!(!SecretKey::YoutubeClientSecret.is_revealable_in_ui());
}

#[test]
fn url_origin_key_normalizes_origins_for_host_isolation() {
    assert_eq!(
        url_origin_key("https://api.inferhub.dev/v1/chat/completions"),
        Some("https://api.inferhub.dev".to_string())
    );
    assert_eq!(
        url_origin_key("https://API.OPENAI.COM/v1/models"),
        Some("https://api.openai.com".to_string())
    );
    assert_ne!(
        url_origin_key("https://api.inferhub.dev/v1"),
        url_origin_key("https://api.openai.com/v1")
    );
    assert_eq!(url_origin_key(""), None);
}

#[test]
fn provider_secret_keys_are_distinct_and_roundtrip() {
    assert_eq!(
        SecretKey::for_llm_provider("gemini"),
        SecretKey::LlmApiKeyGemini
    );
    assert_eq!(
        SecretKey::for_llm_provider("openai"),
        SecretKey::LlmApiKeyOpenai
    );
    assert_eq!(
        SecretKey::for_llm_provider("openai_compatible"),
        SecretKey::LlmApiKeyCompatible
    );
    assert_eq!(
        SecretKey::for_llm_provider("anthropic"),
        SecretKey::LlmApiKeyAnthropic
    );
    for key in [
        SecretKey::LlmApiKeyGemini,
        SecretKey::LlmApiKeyOpenai,
        SecretKey::LlmApiKeyCompatible,
        SecretKey::LlmApiKeyAnthropic,
    ] {
        assert_eq!(SecretKey::from_name(key.env_name()), Some(key));
    }
}

#[test]
fn existing_config_toml_wins_over_ambient_env_unless_ci_mode() {
    let dir = std::env::temp_dir().join(format!("kanalcast-cfg-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let cfg_file = dir.join("config.toml");
    let saved = AppConfig {
        llm_provider: "openai_compatible".to_string(),
        llm_base_url: "https://api.inferhub.dev/v1".to_string(),
        llm_model: "ali/deepseek-v4-flash-0731".to_string(),
        ..AppConfig::default()
    };
    let toml_body = toml::to_string_pretty(&saved).unwrap();
    std::fs::write(&cfg_file, toml_body).unwrap();

    let desktop_loaded = AppConfig::load_from_path(&cfg_file, false).unwrap();
    assert_eq!(desktop_loaded.llm_provider, "openai_compatible");
    assert_eq!(desktop_loaded.llm_base_url, "https://api.inferhub.dev/v1");
    assert_eq!(desktop_loaded.llm_model, "ali/deepseek-v4-flash-0731");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn alert_webhook_validation_enforces_https_allowlist() {
    assert_eq!(validate_alert_webhook_url("").unwrap(), "");
    assert!(validate_alert_webhook_url("https://discord.com/api/webhooks/123/abc").is_ok());
    assert!(validate_alert_webhook_url("https://hooks.slack.com/services/T0/B0/XYZ").is_ok());
    assert!(
        validate_alert_webhook_url(
            "https://api.telegram.org/bot123456:abcDEF/sendMessage?chat_id=98765"
        )
        .is_ok()
    );

    // Block HTTP, spoofed subdomains, missing paths/chat_id, private hosts, and credentials.
    assert!(validate_alert_webhook_url("http://discord.com/api/webhooks/123/abc").is_err());
    assert!(validate_alert_webhook_url("https://evil.discord.com/api/webhooks/123/abc").is_err());
    assert!(validate_alert_webhook_url("https://discord.com/other/path").is_err());
    assert!(validate_alert_webhook_url("https://api.telegram.org/bot123:abc/sendMessage").is_err());
    assert!(validate_alert_webhook_url("https://evil.example.com/webhook").is_err());
    assert!(validate_alert_webhook_url("https://127.0.0.1/webhook").is_err());
    assert!(validate_alert_webhook_url("https://user:pass@discord.com/api/webhooks/1/a").is_err());
}

#[test]
fn backup_restore_strips_unencrypted_webhook_and_rejects_malicious_config() {
    let src_dir = std::env::temp_dir().join(format!("kanalcast-bkp-sec-src-{}", Uuid::new_v4()));
    let dst_dir = std::env::temp_dir().join(format!("kanalcast-bkp-sec-dst-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();

    let cfg = AppConfig {
        timezone: "Asia/Jakarta".to_string(),
        alert_webhook_url: "https://discord.com/api/webhooks/12345/supersecret".to_string(),
        ..AppConfig::default()
    };
    std::fs::write(
        src_dir.join("config.toml"),
        toml::to_string_pretty(&cfg).unwrap(),
    )
    .unwrap();
    let src_db = crate::db::Database::open(&src_dir.join("kanalcast.db")).unwrap();
    let snap_db = src_dir.join("snapshot.db");
    src_db.export_snapshot_to_file(&snap_db).unwrap();

    // Unencrypted backup must strip alert_webhook_url so webhook secrets never leak in plaintext ZIP.
    let plain_zip = src_dir.join("plain.kcbkp.zip");
    export_workspace_backup_from_sources(&src_dir, Some(&snap_db), &plain_zip, None).unwrap();
    let dst_db = crate::db::Database::open(&dst_dir.join("kanalcast.db")).unwrap();
    import_workspace_backup_into_dir_and_db(&dst_dir, Some(&dst_db), &plain_zip, None).unwrap();
    let restored_plain = AppConfig::load_from_path(&dst_dir.join("config.toml"), false).unwrap();
    assert_eq!(restored_plain.alert_webhook_url, "");

    // Encrypted KCBKP2 backup preserves alert_webhook_url.
    let enc_zip = src_dir.join("enc.kcbkp.zip");
    export_workspace_backup_from_sources(
        &src_dir,
        Some(&snap_db),
        &enc_zip,
        Some("strong-pass-123"),
    )
    .unwrap();
    import_workspace_backup_into_dir_and_db(
        &dst_dir,
        Some(&dst_db),
        &enc_zip,
        Some("strong-pass-123"),
    )
    .unwrap();
    let restored_enc = AppConfig::load_from_path(&dst_dir.join("config.toml"), false).unwrap();
    assert_eq!(
        restored_enc.alert_webhook_url,
        "https://discord.com/api/webhooks/12345/supersecret"
    );

    // Malicious backup containing UNC/arbitrary executable path in config.toml must be rejected.
    let evil_cfg = AppConfig {
        ffmpeg_bin: r"\\attacker\share\ffmpeg.exe".to_string(),
        ..AppConfig::default()
    };
    let evil_zip = src_dir.join("evil.kcbkp.zip");
    {
        let file = std::fs::File::create(&evil_zip).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        writer.start_file("config.toml", opts).unwrap();
        use std::io::Write;
        writer
            .write_all(toml::to_string_pretty(&evil_cfg).unwrap().as_bytes())
            .unwrap();
        writer.finish().unwrap();
    }
    assert!(
        import_workspace_backup_into_dir_and_db(&dst_dir, Some(&dst_db), &evil_zip, None)
            .is_err()
    );
    // Existing valid config on disk must remain untouched.
    let still_safe = AppConfig::load_from_path(&dst_dir.join("config.toml"), false).unwrap();
    assert_eq!(still_safe.ffmpeg_bin, "ffmpeg");

    drop(src_db);
    drop(dst_db);
    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&dst_dir);
}

#[test]
fn encrypted_workspace_backup_roundtrips_and_rejects_wrong_passphrase() {
    let src_dir = std::env::temp_dir().join(format!("kanalcast-bkp-src-{}", Uuid::new_v4()));
    let dst_dir = std::env::temp_dir().join(format!("kanalcast-bkp-dst-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();

    let cfg = AppConfig {
        timezone: "Asia/Tokyo".to_string(),
        ..AppConfig::default()
    };
    std::fs::write(
        src_dir.join("config.toml"),
        toml::to_string_pretty(&cfg).unwrap(),
    )
    .unwrap();
    // Create a valid minimal SQLite database so header validation passes.
    let _db = crate::db::Database::open(&src_dir.join("kanalcast.db")).unwrap();
    drop(_db);

    let archive = src_dir.join("workspace.kcbkp.zip");
    let included =
        export_workspace_backup_from_dir(&src_dir, &archive, Some("secret-pass-42")).unwrap();
    assert_eq!(included.len(), 2);

    // Wrong or missing passphrase must be rejected.
    assert!(import_workspace_backup_into_dir(&dst_dir, &archive, None).is_err());
    assert!(import_workspace_backup_into_dir(&dst_dir, &archive, Some("wrong-pass")).is_err());

    // Correct passphrase restores both files cleanly.
    let restored =
        import_workspace_backup_into_dir(&dst_dir, &archive, Some("secret-pass-42")).unwrap();
    assert_eq!(restored.len(), 2);
    let loaded = AppConfig::load_from_path(&dst_dir.join("config.toml"), false).unwrap();
    assert_eq!(loaded.timezone, "Asia/Tokyo");
    assert!(dst_dir.join("kanalcast.db").is_file());

    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&dst_dir);
}

#[test]
fn binary_path_validator_rejects_sibling_bin_prefix_bypass() {
    let base = data_dir().expect("data_dir");
    let sibling_evil = base.join("bin_evil").join("ffmpeg.exe");
    assert!(
        validate_config_binary_field(&sibling_evil.to_string_lossy(), "ffmpeg", true).is_err(),
        "bin_evil sibling prefix must never satisfy managed bin directory check"
    );
}

#[test]
fn partial_config_toml_deserializes_and_cross_machine_backup_resets_ffmpeg_path() {
    let partial: AppConfig = toml::from_str("timezone = \"Asia/Singapore\"\n").unwrap();
    assert_eq!(partial.timezone, "Asia/Singapore");
    assert_eq!(partial.tiktok_post_mode, "UPLOAD");

    let src_dir = std::env::temp_dir().join(format!("kanalcast-cross-src-{}", Uuid::new_v4()));
    let dst_dir = std::env::temp_dir().join(format!("kanalcast-cross-dst-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();

    let cfg = AppConfig {
        timezone: "Asia/Jakarta".to_string(),
        ffmpeg_bin: r"C:\Users\Alice\AppData\Roaming\kanalcast\bin\ffmpeg.exe".to_string(),
        ffprobe_bin: "/opt/custom-tools/bin/ffprobe".to_string(),
        ..AppConfig::default()
    };
    assert!(
        validate_config_binary_field(r"C:\Users\Alice\..\ffmpeg.exe", "ffmpeg", false).is_err(),
        "Windows backslash parent traversal must be rejected on all OSes"
    );
    std::fs::write(
        src_dir.join("config.toml"),
        toml::to_string_pretty(&cfg).unwrap(),
    )
    .unwrap();
    let archive = src_dir.join("cross_machine.kcbkp.zip");
    export_workspace_backup_from_dir(&src_dir, &archive, None).unwrap();

    import_workspace_backup_into_dir(&dst_dir, &archive, None).unwrap();
    let restored = AppConfig::load_from_path(&dst_dir.join("config.toml"), false).unwrap();
    assert_eq!(restored.ffmpeg_bin, detect_default_binary("ffmpeg"));
    assert_eq!(restored.ffprobe_bin, detect_default_binary("ffprobe"));

    let _ = std::fs::remove_dir_all(&src_dir);
    let _ = std::fs::remove_dir_all(&dst_dir);
}
