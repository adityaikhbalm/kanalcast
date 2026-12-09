mod ai_analysis;
mod import;
mod llm;
mod montage;
mod packaging;
mod utterances;

pub use ai_analysis::{
    build_sampled_srt_for_llm, detect_ai_viral_clips, detect_ai_viral_clips_detailed,
    detect_ai_viral_clips_with_exclusions, detect_ai_viral_clips_with_peaks,
    detect_chapters_from_srt, detect_chapters_from_srt_offline, enhance_seo_with_llm,
};
pub use montage::{
    detect_ai_highlight_montages, detect_ai_highlight_montages_detailed,
    detect_ai_highlight_montages_with_exclusions, sanitize_montage_segments,
    suggest_montages_offline, suggest_montages_offline_detailed,
    suggest_montages_offline_with_exclusions,
    suggest_montages_offline_with_exclusions_localized,
};
pub use import::import_project;
pub use utterances::{
    build_utterances_from_transcript, format_utterances_for_llm, TranscriptUtterance,
};
pub use llm::{
    call_llm_text, extract_json_object, fetch_available_models, is_localhost_url,
    resolve_openai_chat_url, resolve_openai_models_url, test_llm_connection,
    transcribe_video_to_srt,
};
pub use packaging::{
    build_chapters_block, build_srt_from_chapters, format_youtube_timestamp,
    generate_seo_package, score_title, score_title_localized, suggest_clips, trim_youtube_tags,
    youtube_tags_char_count, YOUTUBE_TAGS_MAX_CHARS,
};

#[cfg(test)]
mod tests;
