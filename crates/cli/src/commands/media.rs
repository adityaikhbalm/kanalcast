use crate::args::CliCropMode;
use crate::io_safety::{validate_cli_path, SRT_EXTENSIONS, VIDEO_EXTENSIONS};
use anyhow::Result;
use kanalcast_core::config::{atomic_write_file, db_path, AppConfig};
use kanalcast_core::db::Database;
use kanalcast_core::media::MediaEngine;
use kanalcast_core::models::{ClipPreset, VerticalCropMode};
use kanalcast_core::seo::{
    enhance_seo_with_llm, generate_seo_package, import_project, score_title_localized,
    transcribe_video_to_srt,
};
use kanalcast_core::services::CoreServices;
use kanalcast_core::validation::validate_render_preset;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

pub async fn cmd_import(path: PathBuf, json: bool) -> Result<ExitCode> {
    validate_cli_path(&path, "import path", None, true)?;
    let project = tokio::task::spawn_blocking(move || -> Result<_> {
        let db = Arc::new(Database::open(&db_path()?)?);
        let services = CoreServices::new(db);
        Ok(services.import_and_save_project(&path)?)
    })
    .await??;

    if json {
        println!("{}", serde_json::to_string_pretty(&project)?);
    } else {
        println!("Imported project: {}", project.name);
        if let Some(ref p) = project.probe {
            println!(
                "Video    : {} ({}x{}, {:.1}s, {}, {:.1} MB)",
                p.path,
                p.width,
                p.height,
                p.duration_sec,
                p.video_codec,
                p.size_bytes as f64 / (1024.0 * 1024.0)
            );
        }
        println!("Chapters : {}", project.chapters.len());
        for c in &project.chapters {
            println!(
                "  {:>2}. {:>5.1}s - {:>5.1}s  {}",
                c.index, c.start_sec, c.end_sec, c.title
            );
        }
        println!("Suggested 9:16 Clips: {}", project.recommended_clips.len());
        for clip in &project.recommended_clips {
            println!(
                "  - {} ({:.1}s -> {:.1}s): {}",
                clip.label, clip.start_sec, clip.end_sec, clip.reason
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub async fn cmd_seo(
    cfg: &AppConfig,
    path: PathBuf,
    write_srt: Option<PathBuf>,
    ai: bool,
    json: bool,
) -> Result<ExitCode> {
    validate_cli_path(&path, "import path", None, true)?;
    if let Some(ref srt_path) = write_srt {
        validate_cli_path(srt_path, "subtitle SRT output", Some(SRT_EXTENSIONS), true)?;
    }
    let cfg_bg = cfg.clone();
    let (project, mut pkg) = tokio::task::spawn_blocking(move || -> Result<_> {
        let project = import_project(&path, &cfg_bg)?;
        let pkg = generate_seo_package(&project, &cfg_bg);
        Ok((project, pkg))
    })
    .await??;

    if ai {
        pkg = enhance_seo_with_llm(&project, &pkg, cfg).await?;
    }
    if let Some(srt_path) = write_srt {
        let srt_bytes = pkg.srt_subtitles.clone().into_bytes();
        let srt_display = srt_path.display().to_string();
        tokio::task::spawn_blocking(move || atomic_write_file(&srt_path, &srt_bytes, false))
            .await??;
        eprintln!("Wrote SRT subtitles to {srt_display}");
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&pkg)?);
    } else {
        println!("Primary Title: {}", pkg.primary_title);
        println!("\nTitle Variants:");
        for v in &pkg.title_variants {
            println!("  [{:>3}/100 | {:>2} chars] {}", v.score, v.char_count, v.title);
        }
        println!("\nYouTube Description:\n{}\n", pkg.youtube_description);
        println!(
            "YouTube Tags ({}/500 chars):\n  {}",
            pkg.youtube_tags_char_count,
            pkg.youtube_tags.join(", ")
        );
        println!("\nInstagram Caption:\n{}", pkg.instagram_caption);
        println!("\nTikTok Caption:\n{}", pkg.tiktok_caption);
        println!("\nThreads Post:\n{}", pkg.threads_post);
    }
    Ok(ExitCode::SUCCESS)
}

pub fn cmd_lint_title(cfg: &AppConfig, title: String) -> Result<ExitCode> {
    let scored = score_title_localized(&title, &cfg.ui_language);
    println!("{}", serde_json::to_string_pretty(&scored)?);
    Ok(ExitCode::SUCCESS)
}

pub async fn cmd_transcribe(
    cfg: &AppConfig,
    video: PathBuf,
    output: Option<PathBuf>,
) -> Result<ExitCode> {
    validate_cli_path(&video, "video file", Some(VIDEO_EXTENSIONS), true)?;
    if let Some(ref out_path) = output {
        validate_cli_path(out_path, "subtitle SRT output", Some(SRT_EXTENSIONS), true)?;
    }
    let srt = transcribe_video_to_srt(&video, cfg).await?;
    if let Some(out_path) = output {
        let out_display = out_path.display().to_string();
        let bytes = srt.into_bytes();
        tokio::task::spawn_blocking(move || atomic_write_file(&out_path, &bytes, false)).await??;
        println!("Wrote Whisper SRT to {out_display}");
    } else {
        println!("{srt}");
    }
    Ok(ExitCode::SUCCESS)
}

#[allow(clippy::too_many_arguments)]
pub async fn cmd_clip(
    cfg: &AppConfig,
    input: PathBuf,
    output: PathBuf,
    start: f64,
    end: f64,
    mode: CliCropMode,
    pan_x: f32,
    srt: Option<PathBuf>,
) -> Result<ExitCode> {
    validate_cli_path(&input, "input video", Some(VIDEO_EXTENSIONS), true)?;
    validate_cli_path(&output, "output video", Some(VIDEO_EXTENSIONS), true)?;
    if let Some(ref srt_path) = srt {
        validate_cli_path(srt_path, "subtitle SRT", Some(SRT_EXTENSIONS), true)?;
    }

    let crop_mode: VerticalCropMode = mode.into();
    let preset = ClipPreset {
        id: "cli-clip".into(),
        label: "CLI Vertical Clip".into(),
        start_sec: start,
        end_sec: end,
        crop_mode,
        crop_x_offset: pan_x,
        burn_subtitles: srt.is_some(),
        reason: "CLI export".into(),
        ..ClipPreset::default()
    };
    let (valid_input, valid_preset) = validate_render_preset(input, preset)?;

    let cfg_bg = cfg.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<_> {
        let media = MediaEngine::from_config(&cfg_bg);
        Ok(media.render_vertical_clip(&valid_input, &output, &valid_preset, srt.as_deref())?)
    })
    .await??;

    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(ExitCode::SUCCESS)
}
