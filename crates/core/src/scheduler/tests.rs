use super::policy::reject_unsafe_asset_syntax;
use super::*;
use crate::http::kanalcast_temp_dir;
use crate::models::{Platform, ThreadsOptions};

#[test]
fn merge_job_lists_preserves_terminal_remote_status() {
    let now = Utc::now();
    let make = |status: JobStatus, updated_offset_secs: i64| ScheduledJob {
        id: "j1".into(),
        project_id: None,
        profile_id: "default".into(),
        platform: Platform::Threads,
        status,
        scheduled_for: now,
        local_video_path: None,
        r2_object_key: None,
        remote_video_url: None,
        payload: PlatformPayload::Threads(ThreadsOptions {
            text: "Halo".into(),
            attach_video: false,
            topic_tag: None,
            reply_control: "everyone".into(),
            extra_posts: vec![],
            is_made_with_ai: false,
        }),
        remote_post_id: None,
        release_url: None,
        error_message: None,
        error_category: None,
        idempotency_key: None,
        attempts: 0,
        created_at: now,
        updated_at: now + chrono::Duration::seconds(updated_offset_secs),
    };

    let local = vec![make(JobStatus::ScheduledQueue, 10)];
    let remote = vec![make(JobStatus::Published, 5)];
    let merged = merge_job_lists(local, remote, &[]);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].status, JobStatus::Published);

    let after_delete = merge_job_lists(vec![make(JobStatus::Failed, 0)], vec![make(JobStatus::Failed, 0)], &["j1"]);
    assert!(after_delete.is_empty());
}

#[test]
fn r2_media_key_and_release_url_validators_block_abuse() {
    assert!(validate_r2_media_key("_media/job_1-clip.mp4").is_ok());
    assert!(validate_r2_media_key("_kanalcast/queue.bin").is_err());
    assert!(validate_r2_media_key("_media/../_kanalcast/queue.bin").is_err());
    assert!(validate_r2_media_key("_media/nested/clip.mp4").is_err());

    assert_eq!(
        sanitize_release_url("https://youtu.be/dQw4w9WgXcQ").as_deref(),
        Some("https://youtu.be/dQw4w9WgXcQ")
    );
    assert_eq!(sanitize_release_url("javascript:alert(1)"), None);
    assert_eq!(sanitize_release_url("file:///C:/Windows/win.ini"), None);
}

#[test]
fn merge_job_lists_allows_reschedule_from_failed_to_scheduled_queue() {
    let now = Utc::now();
    let make = |status: JobStatus, updated_offset_secs: i64| ScheduledJob {
        id: "j_resched".into(),
        project_id: None,
        profile_id: "default".into(),
        platform: Platform::Threads,
        status,
        scheduled_for: now,
        local_video_path: None,
        r2_object_key: None,
        remote_video_url: None,
        payload: PlatformPayload::Threads(ThreadsOptions {
            text: "Halo".into(),
            attach_video: false,
            topic_tag: None,
            reply_control: "everyone".into(),
            extra_posts: vec![],
            is_made_with_ai: false,
        }),
        remote_post_id: None,
        release_url: None,
        error_message: None,
        error_category: None,
        idempotency_key: None,
        attempts: 0,
        created_at: now,
        updated_at: now + chrono::Duration::seconds(updated_offset_secs),
    };

    let local_rescheduled = vec![make(JobStatus::ScheduledQueue, 20)];
    let remote_older_failed = vec![make(JobStatus::Failed, 5)];
    let merged = merge_job_lists(local_rescheduled, remote_older_failed, &[]);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].status, JobStatus::ScheduledQueue);
}

#[test]
fn recover_stuck_publishing_jobs_marks_interrupted_jobs_needs_review() {
    let tmp_db = kanalcast_temp_dir().join(format!("test_recover_{}.db", Uuid::new_v4()));
    let db = Database::open(&tmp_db).expect("open temp db");
    let now = Utc::now();
    let stuck = ScheduledJob {
        id: "j_stuck".into(),
        project_id: None,
        profile_id: "default".into(),
        platform: Platform::Youtube,
        status: JobStatus::Publishing,
        scheduled_for: now,
        local_video_path: None,
        r2_object_key: None,
        remote_video_url: None,
        payload: PlatformPayload::Threads(ThreadsOptions {
            text: "Test".into(),
            attach_video: false,
            topic_tag: None,
            reply_control: "everyone".into(),
            extra_posts: vec![],
            is_made_with_ai: false,
        }),
        remote_post_id: None,
        release_url: None,
        error_message: None,
        error_category: None,
        idempotency_key: Some("idem-stuck".into()),
        attempts: 1,
        created_at: now,
        updated_at: now,
    };
    db.upsert_job(&stuck).expect("upsert stuck");
    let count = recover_stuck_publishing_jobs(&db);
    assert_eq!(count, 1);
    let reloaded = db.get_job("j_stuck").expect("get").expect("present");
    assert_eq!(reloaded.status, JobStatus::NeedsReview);
    assert_eq!(reloaded.error_category, Some(PublishErrorCategory::NetworkAmbiguous));
    assert!(reloaded.error_message.unwrap_or_default().contains("Interrupted"));
    assert_eq!(db.list_job_attempts("j_stuck").unwrap().len(), 1);
    let _ = std::fs::remove_file(&tmp_db);
}

#[test]
fn classify_publish_error_maps_auth_rate_quota_and_network() {
    let auth_err = KanalCastError::PlatformApi {
        platform: "meta".into(),
        message: "Error validating access token (401) sub:463".into(),
    };
    assert_eq!(classify_publish_error(&auth_err).0, PublishErrorCategory::AuthExpired);
    assert_eq!(classify_publish_error(&auth_err).1, Some(401));

    let rate_err = KanalCastError::PlatformApi {
        platform: "tiktok".into(),
        message: "Request failed (429): spam_risk_too_many_posts".into(),
    };
    assert_eq!(classify_publish_error(&rate_err).0, PublishErrorCategory::RateLimited);
    assert_eq!(classify_publish_error(&rate_err).1, Some(429));

    let quota_err = KanalCastError::PlatformApi {
        platform: "youtube".into(),
        message: "403/quotaExceeded daily limit".into(),
    };
    assert_eq!(classify_publish_error(&quota_err).0, PublishErrorCategory::QuotaExceeded);
}

#[test]
fn merge_job_lists_strips_untrusted_local_paths_from_remote_jobs() {
    let now = Utc::now();
    let remote_job = ScheduledJob {
        id: "j_remote_evil".into(),
        project_id: None,
        profile_id: "default".into(),
        platform: Platform::Youtube,
        status: JobStatus::ScheduledQueue,
        scheduled_for: now,
        local_video_path: Some(r"C:\Users\victim\secret.mp4".into()),
        r2_object_key: Some("_media/j_remote_evil.mp4".into()),
        remote_video_url: None,
        payload: PlatformPayload::Youtube(crate::models::YoutubeOptions {
            title: "Remote".into(),
            description: String::new(),
            tags: vec![],
            category_id: "27".into(),
            default_language: "id".into(),
            privacy_status: "private".into(),
            made_for_kids: false,
            contains_synthetic_media: false,
            thumbnail_path: Some(r"\\attacker\share\thumb.jpg".into()),
            caption_srt_path: Some(r"/\attacker\share\sub.srt".into()),
            playlist_id: None,
            publish_at: None,
            is_short: false,
            related_video_id: None,
            first_comment: None,
        }),
        remote_post_id: None,
        release_url: None,
        error_message: None,
        error_category: None,
        idempotency_key: None,
        attempts: 0,
        created_at: now,
        updated_at: now,
    };
    let merged = merge_job_lists(vec![], vec![remote_job], &[]);
    assert_eq!(merged.len(), 1);
    assert!(merged[0].local_video_path.is_none());
    if let PlatformPayload::Youtube(ref yt) = merged[0].payload {
        assert!(yt.thumbnail_path.is_none());
        assert!(yt.caption_srt_path.is_none());
    } else {
        panic!("expected youtube payload");
    }
}

#[test]
fn reject_unsafe_asset_syntax_blocks_mixed_slash_unc_and_ads() {
    assert!(reject_unsafe_asset_syntax(Path::new(r"/\attacker\share\v.mp4"), "video").is_err());
    assert!(reject_unsafe_asset_syntax(Path::new(r"\/attacker/share/v.mp4"), "video").is_err());
    assert!(reject_unsafe_asset_syntax(Path::new("evil.exe:fake.mp4"), "video").is_err());
    assert!(reject_unsafe_asset_syntax(Path::new("../v.mp4"), "video").is_err());
    assert!(reject_unsafe_asset_syntax(Path::new(r"C:\Videos\clip.mp4"), "video").is_ok());
}

#[test]
fn classify_publish_error_distinguishes_auth_config_and_meta_codes() {
    assert_eq!(
        classify_publish_error(&KanalCastError::Auth {
            platform: "youtube".into(),
            message: "token expired".into(),
        })
        .0,
        PublishErrorCategory::AuthExpired
    );
    assert_eq!(
        classify_publish_error(&KanalCastError::Config("missing page id".into())).0,
        PublishErrorCategory::PermissionDenied
    );
    let meta_190 = KanalCastError::PlatformApi {
        platform: "meta".into(),
        message: "[190/sub:463] Session has expired".into(),
    };
    assert_eq!(
        classify_publish_error(&meta_190).0,
        PublishErrorCategory::AuthExpired
    );
    let meta_rate = KanalCastError::PlatformApi {
        platform: "meta".into(),
        message: "[4/sub:0] Application request limit reached".into(),
    };
    assert_eq!(
        classify_publish_error(&meta_rate).0,
        PublishErrorCategory::RateLimited
    );
}

#[tokio::test]
async fn scheduler_guards_needs_review_publishing_and_clears_native_timestamps() {
    let db = Database::open_in_memory().unwrap();
    let cfg = AppConfig::default();
    let now = Utc::now();

    let mk_job = |id: &str, status: JobStatus| ScheduledJob {
        id: id.into(),
        project_id: None,
        profile_id: "default".into(),
        platform: Platform::Youtube,
        status,
        scheduled_for: now + chrono::Duration::hours(1),
        local_video_path: None,
        r2_object_key: None,
        remote_video_url: None,
        payload: PlatformPayload::Youtube(crate::models::YoutubeOptions {
            title: "Guard Test".into(),
            description: "Desc".into(),
            tags: vec![],
            category_id: "27".into(),
            default_language: "id".into(),
            privacy_status: "private".into(),
            made_for_kids: false,
            contains_synthetic_media: false,
            thumbnail_path: None,
            caption_srt_path: None,
            playlist_id: None,
            publish_at: Some(now + chrono::Duration::hours(1)),
            is_short: false,
            related_video_id: None,
            first_comment: None,
        }),
        remote_post_id: None,
        release_url: None,
        error_message: None,
        error_category: None,
        idempotency_key: None,
        attempts: 1,
        created_at: now,
        updated_at: now,
    };

    db.upsert_job(&mk_job("j_review", JobStatus::NeedsReview)).unwrap();
    db.upsert_job(&mk_job("j_pub", JobStatus::Publishing)).unwrap();
    db.upsert_job(&mk_job("j_fail", JobStatus::Failed)).unwrap();

    // NeedsReview cannot be retried, rescheduled, or deleted until explicitly resolved.
    assert!(retry_job(&db, &cfg, "j_review").await.is_err());
    assert!(
        reschedule_job(&db, &cfg, "j_review", now + chrono::Duration::hours(3))
            .await
            .is_err()
    );
    assert!(delete_job(&db, &cfg, "j_review").await.is_err());
    // Resolving NeedsReview as published rejects malformed non-HTTPS release URLs.
    assert!(
        resolve_needs_review_job(
            &db,
            &cfg,
            "j_review",
            true,
            Some("javascript:alert(1)".to_string()),
        )
        .await
        .is_err()
    );

    // merge_job_lists must keep NeedsReview sticky over a newer ScheduledQueue update.
    let mut review_job = mk_job("j_sticky", JobStatus::NeedsReview);
    review_job.updated_at = now;
    let mut stale_queue = mk_job("j_sticky", JobStatus::ScheduledQueue);
    stale_queue.updated_at = now + chrono::Duration::seconds(30);
    let merged = merge_job_lists(vec![review_job], vec![stale_queue], &[]);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].status, JobStatus::NeedsReview);

    // Actively Publishing job cannot be cancelled or deleted.
    assert!(cancel_job(&db, &cfg, "j_pub").await.is_err());
    assert!(delete_job(&db, &cfg, "j_pub").await.is_err());

    // Rescheduling a Failed YouTube job clears embedded native publish_at.
    let moved = reschedule_job(&db, &cfg, "j_fail", now + chrono::Duration::hours(4))
        .await
        .unwrap();
    assert_eq!(moved.status, JobStatus::ScheduledQueue);
    if let PlatformPayload::Youtube(ref yt) = moved.payload {
        assert!(yt.publish_at.is_none());
    } else {
        panic!("expected youtube payload");
    }

    // fb.watch short Facebook video URLs are accepted as valid release URLs.
    assert!(sanitize_release_url("https://fb.watch/abc123XYZ/").is_some());

    // Boot-time cutoff protects freshly started Publishing jobs from startup recovery.
    let boot = now + chrono::Duration::seconds(10);
    let mut fresh_pub = mk_job("j_fresh_pub", JobStatus::Publishing);
    fresh_pub.updated_at = boot + chrono::Duration::seconds(5);
    db.upsert_job(&fresh_pub).unwrap();
    let recovered = recover_stuck_publishing_jobs_before(&db, Some(boot));
    assert_eq!(recovered, 1);
    assert_eq!(
        db.get_job("j_pub").unwrap().unwrap().status,
        JobStatus::NeedsReview
    );
    assert_eq!(
        db.get_job("j_fresh_pub").unwrap().unwrap().status,
        JobStatus::Publishing
    );
}
