use super::studio::scan_project_audio_envelope;
use crate::security::{map_err, validate_allowed_extension, validate_local_ipc_path};
use kanalcast_core::config::{atomic_write_file, AppConfig, SecretStore};
use kanalcast_core::media::MediaEngine;
use kanalcast_core::models::{
    ChapterMarker, ClipPreset, ExcludedMontageHint, ExcludedRange, FaceTrackResult, MontagePlan,
    ProjectImport, SeoPackage, TitleScore, WordTimestamp,
};
use kanalcast_core::process_guard::BackgroundConcurrency;
use kanalcast_core::seo::{
    detect_ai_highlight_montages_with_exclusions, detect_ai_viral_clips_with_exclusions,
    detect_chapters_from_srt, enhance_seo_with_llm, fetch_available_models, generate_seo_package,
    resolve_openai_models_url, score_title_localized, test_llm_connection, transcribe_video_to_srt,
};
use kanalcast_core::tracker::TrackOptions;
use kanalcast_core::whisper::{load_words_sidecar, save_words_sidecar, transcribe_video_detailed};
use serde::Serialize;
use std::path::PathBuf;

const MAX_SRT_IPC_BYTES: usize = 5 * 1024 * 1024;
const MAX_EXCLUDED_ITEMS: usize = 200;

#[derive(Debug, Serialize)]
pub struct TranscriptSummary {
    pub srt: String,
    pub word_count: usize,
    pub engine: String,
}

#[tauri::command]
pub async fn test_llm_cmd() -> Result<String, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    test_llm_connection(&cfg).await.map_err(map_err)
}

#[tauri::command]
pub async fn fetch_llm_models_cmd(
    provider: String,
    base_url: Option<String>,
    use_whisper_key: Option<bool>,
) -> Result<Vec<String>, String> {
    let use_whisper = use_whisper_key.unwrap_or(false);
    let prov = provider.trim().to_ascii_lowercase();
    let req_base_owned = base_url
        .as_deref()
        .unwrap_or("")
        .trim()
        .trim_end_matches('/')
        .to_string();

    // Prevent cross-provider/arbitrary-host key exfiltration and keep SecretStore reads off async workers.
    let api_key = tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        let req_base = req_base_owned.as_str();
        if use_whisper {
            if prov != "openai" && prov != "openai_compatible" {
                return Err(
                    "Whisper model discovery only supports OpenAI or OpenAI-compatible endpoints."
                        .into(),
                );
            }
            let saved_w = cfg.whisper_base_url.trim().trim_end_matches('/');
            let req_is_openai_default =
                req_base.is_empty() || req_base.eq_ignore_ascii_case("https://api.openai.com/v1");
            if kanalcast_core::seo::is_localhost_url(req_base) {
                Ok(None)
            } else if (!saved_w.is_empty() && req_base.eq_ignore_ascii_case(saved_w))
                || (saved_w.is_empty() && req_is_openai_default)
            {
                let target_url = resolve_openai_models_url(req_base).map_err(map_err)?;
                Ok(SecretStore::whisper_api_key_for_endpoint(&cfg, &target_url))
            } else if saved_w.is_empty()
                && cfg.llm_provider.eq_ignore_ascii_case("openai_compatible")
                && !cfg.llm_base_url.trim().is_empty()
                && req_base.eq_ignore_ascii_case(cfg.llm_base_url.trim().trim_end_matches('/'))
            {
                Ok(SecretStore::llm_api_key_for_provider(&cfg, &cfg.llm_provider))
            } else {
                Err("Save your Whisper Base URL and API key first before fetching models.".into())
            }
        } else if prov == "openai_compatible" {
            let saved_l = cfg.llm_base_url.trim().trim_end_matches('/');
            if cfg.llm_provider.eq_ignore_ascii_case("openai_compatible")
                && !saved_l.is_empty()
                && req_base.eq_ignore_ascii_case(saved_l)
            {
                Ok(SecretStore::llm_api_key_for_provider(&cfg, "openai_compatible"))
            } else if kanalcast_core::seo::is_localhost_url(req_base) {
                Ok(None)
            } else {
                Err(
                    "Save your OpenAI-Compatible provider and Base URL in Settings first before fetching models with your stored API key."
                        .into(),
                )
            }
        } else if cfg.llm_provider.eq_ignore_ascii_case(&prov) {
            Ok(SecretStore::llm_api_key_for_provider(&cfg, &prov))
        } else {
            Err(format!(
                "Save provider '{prov}' and its API key in Settings first before fetching its model list."
            ))
        }
    })
    .await
    .map_err(map_err)??;

    fetch_available_models(&provider, base_url.as_deref(), api_key.as_deref())
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn transcribe_video_srt_cmd(video_path: String) -> Result<String, String> {
    let vp = PathBuf::from(video_path.trim());
    let vp_check = vp.clone();
    let cfg = tokio::task::spawn_blocking(move || {
        validate_local_ipc_path(&vp_check, "video", true)?;
        AppConfig::load().map_err(map_err)
    })
    .await
    .map_err(map_err)??;
    let _permit = BackgroundConcurrency::global().acquire_heavy_media().await;
    transcribe_video_to_srt(&vp, &cfg).await.map_err(map_err)
}

#[tauri::command]
pub async fn transcribe_video_detailed_cmd(
    video_path: String,
    save_srt_path: Option<String>,
) -> Result<TranscriptSummary, String> {
    let vp = PathBuf::from(video_path.trim());
    let vp_check = vp.clone();
    let save_p_raw = save_srt_path.map(|s| PathBuf::from(s.trim()));
    let (cfg, save_p) = tokio::task::spawn_blocking(move || {
        validate_local_ipc_path(&vp_check, "video", true)?;
        if let Some(ref p) = save_p_raw {
            validate_local_ipc_path(p, "subtitle output", true)?;
            validate_allowed_extension(p, &["srt", "vtt"], "subtitle")?;
        }
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok::<(AppConfig, Option<PathBuf>), String>((cfg, save_p_raw))
    })
    .await
    .map_err(map_err)??;
    let _permit = BackgroundConcurrency::global().acquire_heavy_media().await;
    let result = transcribe_video_detailed(&vp, &cfg).await.map_err(map_err)?;
    let word_count = result.words.len();

    if let Some(sp) = save_p {
        let srt_copy = result.srt.clone();
        let words_copy = result.words;
        tokio::task::spawn_blocking(move || {
            validate_local_ipc_path(&sp, "subtitle output", true)?;
            validate_allowed_extension(&sp, &["srt", "vtt"], "subtitle")?;
            atomic_write_file(&sp, srt_copy.as_bytes(), false).map_err(map_err)?;
            let _ = save_words_sidecar(&sp, &words_copy);
            Ok::<(), String>(())
        })
        .await
        .map_err(map_err)??;
    }

    Ok(TranscriptSummary {
        srt: result.srt,
        word_count,
        engine: result.engine,
    })
}

#[tauri::command]
pub async fn detect_chapters_cmd(
    project: ProjectImport,
    srt_content: String,
) -> Result<Vec<ChapterMarker>, String> {
    if srt_content.len() > MAX_SRT_IPC_BYTES {
        return Err("SRT subtitle content exceeds 5 MB limit.".into());
    }
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    detect_chapters_from_srt(&project, &srt_content, &cfg)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub async fn generate_seo_cmd(project: ProjectImport) -> Result<SeoPackage, String> {
    tokio::task::spawn_blocking(move || {
        let cfg = AppConfig::load().map_err(map_err)?;
        Ok(generate_seo_package(&project, &cfg))
    })
    .await
    .map_err(map_err)?
}

#[tauri::command]
pub async fn enhance_seo_ai_cmd(
    project: ProjectImport,
    base: SeoPackage,
) -> Result<SeoPackage, String> {
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    enhance_seo_with_llm(&project, &base, &cfg)
        .await
        .map_err(map_err)
}

#[tauri::command]
pub fn lint_title_cmd(title: String, language: Option<String>) -> TitleScore {
    score_title_localized(&title, language.as_deref().unwrap_or("id"))
}

async fn load_words_for_project_srt(
    project: &ProjectImport,
    srt_path: Option<&str>,
) -> Option<Vec<WordTimestamp>> {
    let fallback_srt = format!(
        "{}/kanalcast_exports/subtitles_whisper.srt",
        if project.root_dir.trim().is_empty() {
            "."
        } else {
            project.root_dir.trim()
        }
    );
    let candidate_srt = srt_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(fallback_srt));

    tokio::task::spawn_blocking(move || {
        if validate_local_ipc_path(&candidate_srt, "subtitle", true).is_ok()
            && candidate_srt.is_file()
        {
            load_words_sidecar(&candidate_srt)
        } else {
            None
        }
    })
    .await
    .unwrap_or(None)
}

#[tauri::command]
pub async fn detect_ai_viral_clips_cmd(
    project: ProjectImport,
    srt_content: String,
    srt_path: Option<String>,
    excluded_ranges: Option<Vec<ExcludedRange>>,
) -> Result<Vec<ClipPreset>, String> {
    if srt_content.len() > MAX_SRT_IPC_BYTES {
        return Err("SRT subtitle content exceeds 5 MB limit.".into());
    }
    if excluded_ranges
        .as_ref()
        .is_some_and(|v| v.len() > MAX_EXCLUDED_ITEMS)
    {
        return Err("Excluded ranges exceed safety limit (200).".into());
    }
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let words = load_words_for_project_srt(&project, srt_path.as_deref()).await;
    let (peaks, silences) = scan_project_audio_envelope(&project, &cfg).await;
    detect_ai_viral_clips_with_exclusions(
        &project,
        &srt_content,
        words.as_deref(),
        &peaks,
        &silences,
        excluded_ranges.as_deref().unwrap_or(&[]),
        &cfg,
    )
    .await
    .map_err(map_err)
}

#[tauri::command]
pub async fn detect_ai_montages_cmd(
    project: ProjectImport,
    srt_content: String,
    srt_path: Option<String>,
    excluded_montages: Option<Vec<ExcludedMontageHint>>,
) -> Result<Vec<MontagePlan>, String> {
    if srt_content.len() > MAX_SRT_IPC_BYTES {
        return Err("SRT subtitle content exceeds 5 MB limit.".into());
    }
    if excluded_montages
        .as_ref()
        .is_some_and(|v| v.len() > MAX_EXCLUDED_ITEMS)
    {
        return Err("Excluded montages exceed safety limit (200).".into());
    }
    let cfg = tokio::task::spawn_blocking(AppConfig::load)
        .await
        .map_err(map_err)?
        .map_err(map_err)?;
    let words = load_words_for_project_srt(&project, srt_path.as_deref()).await;
    let (peaks, silences) = scan_project_audio_envelope(&project, &cfg).await;
    detect_ai_highlight_montages_with_exclusions(
        &project,
        &srt_content,
        words.as_deref(),
        &peaks,
        &silences,
        excluded_montages.as_deref().unwrap_or(&[]),
        &cfg,
    )
    .await
    .map_err(map_err)
}

#[tauri::command]
pub async fn analyze_face_track_cmd(
    video_path: String,
    start_sec: f64,
    end_sec: f64,
    subject_mode: Option<String>,
    model_tier: Option<String>,
) -> Result<FaceTrackResult, String> {
    let _permit = BackgroundConcurrency::global().acquire_heavy_media().await;
    let vp = PathBuf::from(video_path.trim());
    tokio::task::spawn_blocking(move || {
        validate_local_ipc_path(&vp, "video", true)?;
        let cfg = AppConfig::load().map_err(map_err)?;
        let media = MediaEngine::from_config(&cfg);
        let opts = TrackOptions {
            subject_mode: subject_mode.unwrap_or_else(|| cfg.vision_subject_mode.clone()),
            model_tier: model_tier.unwrap_or_else(|| cfg.vision_model_tier.clone()),
        };
        media
            .analyze_face_track_with_options(&vp, start_sec, end_sec, &opts)
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}
