mod install;
mod transcribe;

pub use install::{
    delete_offline_model, detect_whisper_cli, download_offline_bundle, find_offline_model,
    model_file_path, resolve_online_whisper_url, resolve_online_whisper_url_async, whisper_bin_dir,
    whisper_models_dir, whisper_root_dir, whisper_status, OfflineModelSpec,
    WhisperDownloadProgress, OFFLINE_MODELS,
};
pub use transcribe::{
    load_words_sidecar, parse_openai_verbose_json, parse_whisper_cpp_json_words,
    save_words_sidecar, srt_to_plain_text, transcribe_video_detailed, transcribe_video_to_srt,
    words_sidecar_path,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::http::kanalcast_temp_dir;
    use crate::models::WordTimestamp;
    use uuid::Uuid;

    #[test]
    fn srt_to_plain_text_strips_timestamps_and_indices() {
        let srt = "1\n00:00:00,200 --> 00:00:03,100\nBayangkan kamu bangun pagi.\n\n2\n00:00:03,200 --> 00:00:06,000\nLalu tidak tidur semalaman.\n";
        assert_eq!(
            srt_to_plain_text(srt),
            "Bayangkan kamu bangun pagi. Lalu tidak tidur semalaman."
        );
    }

    #[test]
    fn online_whisper_url_prefers_dedicated_base_url() {
        let mut cfg = AppConfig {
            llm_provider: "gemini".into(),
            whisper_base_url: "https://api.groq.com/openai/v1/".into(),
            ..AppConfig::default()
        };
        assert_eq!(
            resolve_online_whisper_url(&cfg).unwrap(),
            "https://api.groq.com/openai/v1/audio/transcriptions"
        );

        cfg.whisper_base_url = String::new();
        assert_eq!(
            resolve_online_whisper_url(&cfg).unwrap(),
            "https://api.openai.com/v1/audio/transcriptions"
        );
    }

    #[test]
    fn offline_model_catalog_finds_supported_ids() {
        assert!(find_offline_model("large-v3-turbo-q5_0").is_some());
        assert!(find_offline_model("small-q5_1").is_some());
        assert!(find_offline_model("base").is_some());
        assert!(find_offline_model("nonexistent").is_none());
    }

    #[test]
    fn parses_whisper_cpp_and_openai_word_timestamps() {
        let cpp_json = r#"{
          "transcription": [{
            "tokens": [
              {"text": "[_BEG_]", "offsets": {"from": 0, "to": 0}},
              {"text": " Halo", "offsets": {"from": 200, "to": 550}},
              {"text": " kre", "offsets": {"from": 600, "to": 800}},
              {"text": "ator", "offsets": {"from": 800, "to": 1100}}
            ]
          }]
        }"#;
        let cpp_words = parse_whisper_cpp_json_words(cpp_json);
        assert_eq!(cpp_words.len(), 2);
        assert_eq!(cpp_words[0].word, "Halo");
        assert_eq!(cpp_words[1].word, "kreator");
        assert!((cpp_words[1].start_sec - 0.6).abs() < 0.01);
        assert!((cpp_words[1].end_sec - 1.1).abs() < 0.01);

        let groq_json = r#"{
          "words": [
            {"word": "Tips", "start": 0.1, "end": 0.4},
            {"word": "editing", "start": 0.5, "end": 1.0}
          ],
          "segments": [
            {"start": 0.1, "end": 1.0, "text": "Tips editing"}
          ]
        }"#;
        let (srt, words) = parse_openai_verbose_json(groq_json).unwrap();
        assert!(srt.contains("Tips editing"));
        assert_eq!(words.len(), 2);
        assert_eq!(words[1].word, "editing");
    }

    #[test]
    fn whisper_cpp_json_resets_cur_end_and_skips_angle_control_tokens() {
        let json = r#"{
          "transcription": [{
            "tokens": [
              {"text": "<|startoftranscript|>", "offsets": {"from": 0, "to": 5000}},
              {"text": " Awal", "offsets": {"from": 500, "to": 2500}},
              {"text": "<|endoftext|>", "offsets": {"from": 0, "to": 9000}},
              {"text": " Dua", "offsets": {"from": 2600, "to": 2800}}
            ]
          }]
        }"#;
        let words = parse_whisper_cpp_json_words(json);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].word, "Awal");
        assert_eq!(words[1].word, "Dua");
        assert!((words[1].end_sec - 2.8).abs() < 0.01);
    }

    #[test]
    fn load_words_sidecar_rejects_stale_sidecar_when_srt_is_newer() {
        let dir = kanalcast_temp_dir();
        let srt = dir.join(format!("test_sidecar_{}.srt", Uuid::new_v4()));
        let sidecar = words_sidecar_path(&srt);
        std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nHalo\n").unwrap();
        save_words_sidecar(
            &srt,
            &[WordTimestamp {
                word: "Halo".into(),
                start_sec: 0.0,
                end_sec: 0.9,
            }],
        )
        .unwrap();
        assert!(load_words_sidecar(&srt).is_some());

        // Set .srt modified time 5 seconds in the future -> sidecar is stale -> None
        let future = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        let f = std::fs::OpenOptions::new().write(true).open(&srt).unwrap();
        f.set_modified(future).unwrap();
        drop(f);

        assert!(load_words_sidecar(&srt).is_none());
        let _ = std::fs::remove_file(&srt);
        let _ = std::fs::remove_file(&sidecar);
    }
}
