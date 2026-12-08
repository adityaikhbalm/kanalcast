#![deny(clippy::all)]

mod commands;
mod security;
mod state;
mod webview_perf;

use kanalcast_core::application::{CoreServices, LocalCorePorts};
use kanalcast_core::config::{db_path, AppConfig};
use kanalcast_core::db::Database;
use state::{
    AutoQcCancelState, DbState, ManualOAuthState, OAuthCancelState, RenderCancelState,
    ServicesState,
};
use std::sync::{Arc, Mutex};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .setup(|app| {
            let db = Arc::new(Database::open(&db_path()?)?);
            let _ = kanalcast_core::scheduler::recover_stuck_publishing_jobs(&db);
            let services = Arc::new(CoreServices::new(LocalCorePorts::new(Arc::clone(&db))));
            app.manage(DbState(Arc::clone(&db)));
            app.manage(ServicesState(services));

            // Lightweight background due-queue runner (every 5 minutes while app is open)
            let db_bg = Arc::clone(&db);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                let mut ticker = tokio::time::interval(std::time::Duration::from_secs(300));
                loop {
                    ticker.tick().await;
                    let cfg_res = tokio::task::spawn_blocking(AppConfig::load).await;
                    if let Ok(Ok(cfg)) = cfg_res {
                        let _ =
                            kanalcast_core::scheduler::run_due_queue(Some(&db_bg), &cfg, false)
                                .await;
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Focused(focused) = event {
                if let Some(wv) = window.app_handle().get_webview_window(window.label()) {
                    webview_perf::set_memory_target_low(&wv, !focused);
                }
            }
        })
        .manage(OAuthCancelState(Mutex::new(None)))
        .manage(ManualOAuthState(Mutex::new(None)))
        .manage(RenderCancelState(Mutex::new(None)))
        .manage(AutoQcCancelState(Mutex::new(None)))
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

    if let Err(err) = builder.run(tauri::generate_context!()) {
        eprintln!("Error while running KanalCast desktop application: {err}");
        std::process::exit(1);
    }
}
