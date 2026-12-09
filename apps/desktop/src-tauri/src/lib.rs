#![deny(clippy::all)]

mod commands;
mod security;
mod state;
mod webview_perf;

use kanalcast_core::config::{data_dir, db_path, AppConfig};
use kanalcast_core::db::Database;
use kanalcast_core::http::sanitize_error_text;
use kanalcast_core::services::CoreServices;
use state::{
    AutoQcCancelState, BgQueueAbortState, BlurThrottleGenState, DbState, ManualOAuthState,
    OAuthCancelState, RenderCancelState, ServicesState,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::Manager;

fn cancel_all_background_work(app_handle: &tauri::AppHandle) {
    if let Some(render_cancel) = app_handle.try_state::<RenderCancelState>() {
        if let Ok(guard) = render_cancel.0.lock() {
            if let Some(flag) = guard.as_ref() {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }
    if let Some(qc_cancel) = app_handle.try_state::<AutoQcCancelState>() {
        if let Ok(guard) = qc_cancel.0.lock() {
            if let Some(flag) = guard.as_ref() {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }
    if let Some(oauth_cancel) = app_handle.try_state::<OAuthCancelState>() {
        if let Ok(mut guard) = oauth_cancel.0.lock() {
            if let Some(tx) = guard.take() {
                let _ = tx.send(());
            }
        }
    }
    if let Some(bg_abort) = app_handle.try_state::<BgQueueAbortState>() {
        if let Ok(mut guard) = bg_abort.0.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
    }
    kanalcast_core::vision::clear_vision_cache();
}

fn record_startup_error(context: &str, err: &dyn std::fmt::Display) {
    let safe_msg = sanitize_error_text(&err.to_string(), 600);
    let entry = format!(
        "[{}] {}: {}\n",
        chrono::Utc::now().to_rfc3339(),
        context,
        safe_msg
    );
    eprintln!("{entry}");
    if let Ok(dir) = data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let log_path = dir.join("startup-error.log");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
        {
            use std::io::Write;
            let _ = file.write_all(entry.as_bytes());
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .setup(|app| {
            let path = db_path().inspect_err(|e| {
                record_startup_error("Failed to resolve database path", e);
            })?;
            let db = Arc::new(Database::open(&path).inspect_err(|e| {
                record_startup_error("Failed to open or migrate database", e);
            })?);
            let services = Arc::new(CoreServices::new(Arc::clone(&db)));
            app.manage(DbState(Arc::clone(&db)));
            app.manage(ServicesState(services));

            // Offload stuck-job recovery and periodic due-queue/history maintenance off `.setup()`.
            let db_bg = Arc::clone(&db);
            let boot_time = chrono::Utc::now();
            let bg_handle = tauri::async_runtime::spawn(async move {
                let db_rec = Arc::clone(&db_bg);
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = kanalcast_core::scheduler::recover_stuck_publishing_jobs_before(
                        &db_rec,
                        Some(boot_time),
                    );
                    let _ = db_rec.prune_old_history(2000);
                })
                .await;

                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                let mut ticker = tokio::time::interval(std::time::Duration::from_secs(300));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    ticker.tick().await;
                    let cfg_res = tokio::task::spawn_blocking(AppConfig::load).await;
                    if let Ok(Ok(cfg)) = cfg_res {
                        let _ =
                            kanalcast_core::scheduler::run_due_queue(Some(&db_bg), &cfg, false)
                                .await;
                    }
                    let _ = kanalcast_core::vision::evict_idle_vision_models(
                        std::time::Duration::from_secs(180),
                    );
                }
            });
            if let Some(slot) = app.try_state::<BgQueueAbortState>() {
                if let Ok(mut guard) = slot.0.lock() {
                    *guard = Some(bg_handle);
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::Focused(focused) => {
                let app_handle = window.app_handle().clone();
                let label = window.label().to_string();
                let gen_state = app_handle
                    .try_state::<BlurThrottleGenState>()
                    .map(|s| Arc::clone(&s.0));
                if *focused {
                    if let Some(gen) = gen_state {
                        gen.fetch_add(1, Ordering::SeqCst);
                    }
                    if let Some(wv) = app_handle.get_webview_window(&label) {
                        webview_perf::set_memory_target_low(&wv, false);
                    }
                } else if let Some(gen) = gen_state {
                    let my_gen = gen.fetch_add(1, Ordering::SeqCst) + 1;
                    // Debounce blur throttling by 8s so native file pickers never thrash caches,
                    // then evict idle ONNX models after 45s unfocused.
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_secs(8)).await;
                        if gen.load(Ordering::SeqCst) != my_gen {
                            return;
                        }
                        if let Some(wv) = app_handle.get_webview_window(&label) {
                            webview_perf::set_memory_target_low(&wv, true);
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(37)).await;
                        if gen.load(Ordering::SeqCst) == my_gen {
                            let _ = kanalcast_core::vision::evict_idle_vision_models(
                                std::time::Duration::from_secs(30),
                            );
                        }
                    });
                }
            }
            tauri::WindowEvent::CloseRequested { .. } => {
                cancel_all_background_work(window.app_handle());
            }
            _ => {}
        })
        .manage(OAuthCancelState(Mutex::new(None)))
        .manage(ManualOAuthState(Mutex::new(None)))
        .manage(RenderCancelState(Mutex::new(None)))
        .manage(AutoQcCancelState(Mutex::new(None)))
        .manage(BgQueueAbortState(Mutex::new(None)))
        .manage(BlurThrottleGenState(Arc::new(AtomicU64::new(0))))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::system::allow_media_preview_cmd,
            commands::system::get_system_status,
            commands::system::save_app_config,
            commands::system::save_secret_cmd,
            commands::system::reveal_secret_cmd,
            commands::oauth::oauth_login_localhost_cmd,
            commands::oauth::oauth_cancel_localhost_cmd,
            commands::oauth::oauth_start_manual_cmd,
            commands::oauth::oauth_cancel_manual_cmd,
            commands::oauth::oauth_complete_manual_cmd,
            commands::oauth::discover_meta_ids_cmd,
            commands::oauth::discover_threads_id_cmd,
            commands::oauth::oauth_refresh_threads_cmd,
            commands::ai::test_llm_cmd,
            commands::ai::fetch_llm_models_cmd,
            commands::system::get_whisper_status_cmd,
            commands::system::download_whisper_offline_cmd,
            commands::system::delete_whisper_model_cmd,
            commands::system::get_vision_status_cmd,
            commands::system::download_vision_pack_cmd,
            commands::system::delete_vision_model_cmd,
            commands::system::read_local_srt_if_exists_cmd,
            commands::system::read_text_file_cmd,
            commands::ai::transcribe_video_srt_cmd,
            commands::ai::transcribe_video_detailed_cmd,
            commands::system::detect_encoders_cmd,
            commands::studio::detect_audio_peaks_cmd,
            commands::system::reveal_in_folder_cmd,
            commands::studio::capture_thumbnail_cmd,
            commands::studio::import_project_cmd,
            commands::studio::get_project_cmd,
            commands::studio::list_projects_cmd,
            commands::studio::delete_project_cmd,
            commands::studio::save_studio_workspace_cmd,
            commands::studio::load_studio_workspace_cmd,
            commands::studio::save_project_file_cmd,
            commands::studio::load_project_file_cmd,
            commands::ai::detect_chapters_cmd,
            commands::ai::generate_seo_cmd,
            commands::ai::enhance_seo_ai_cmd,
            commands::ai::detect_ai_viral_clips_cmd,
            commands::ai::detect_ai_montages_cmd,
            commands::ai::analyze_face_track_cmd,
            commands::ai::lint_title_cmd,
            commands::system::write_srt_file_cmd,
            commands::studio::cancel_render_cmd,
            commands::studio::cancel_auto_qc_cmd,
            commands::studio::render_vertical_clip_cmd,
            commands::studio::validate_video_cmd,
            commands::studio::run_video_auto_qc_cmd,
            commands::analytics::schedule_job_cmd,
            commands::analytics::list_jobs_cmd,
            commands::analytics::cancel_job_cmd,
            commands::analytics::retry_job_cmd,
            commands::analytics::reschedule_job_cmd,
            commands::analytics::delete_job_cmd,
            commands::analytics::run_queue_now_cmd,
            commands::analytics::sync_analytics_cmd,
            commands::analytics::get_algorithm_report_cmd,
            commands::analytics::fetch_trend_radar_cmd,
            commands::analytics::analyze_trends_ai_cmd,
            commands::analytics::list_job_attempts_cmd,
            commands::analytics::resolve_needs_review_job_cmd,
            commands::analytics::export_publishing_logs_cmd,
            commands::analytics::run_preflight_cmd,
            commands::system::list_templates_cmd,
            commands::system::save_template_cmd,
            commands::system::delete_template_cmd,
            commands::system::download_ffmpeg_cmd,
            commands::system::get_storage_breakdown_cmd,
            commands::system::clear_storage_category_cmd,
            commands::system::export_workspace_backup_cmd,
            commands::system::import_workspace_backup_cmd,
        ]);

    match builder.build(tauri::generate_context!()) {
        Ok(app) => {
            app.run(|app_handle, event| {
                if matches!(
                    event,
                    tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
                ) {
                    cancel_all_background_work(app_handle);
                }
            });
        }
        Err(err) => {
            record_startup_error("Error while building KanalCast desktop application", &err);
            std::process::exit(1);
        }
    }
}
