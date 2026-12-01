    use super::packaging::format_srt_time;
    use super::*;
    use crate::models::{AudioPeak, ChapterMarker, ProjectImport};
    use chrono::Utc;

    #[test]
    fn title_linter_scores_good_indonesian_title_high() {
        let good = score_title("Apa yang Terjadi pada Otak Jika Tidak Tidur 24 Jam?");
        let spam = score_title("WOW GILA BANGET!!! TIDAK TIDUR 24 JAM BIKIN KAGET!!!");
        assert!(good.score >= 85);
        assert!(spam.score < good.score);
        assert!(!good.mobile_truncated);
    }

    #[test]
    fn youtube_tags_budget_respects_500_char_cap() {
        let tags: Vec<String> = (0..60)
            .map(|i| format!("tag edukasi sains {i}"))
            .collect();
        let trimmed = trim_youtube_tags(tags);
        assert!(youtube_tags_char_count(&trimmed) <= YOUTUBE_TAGS_MAX_CHARS);
        assert!(!trimmed.is_empty());
    }

    #[test]
    fn chapters_and_srt_generation_start_at_zero() {
        let chaps = vec![
            ChapterMarker {
                index: 1,
                start_sec: 0.2,
                end_sec: 20.5,
                title: "Premis & Hook".into(),
                narration_excerpt: Some("Bayangkan kamu bangun pagi. Lalu begadang semalaman.".into()),
            },
            ChapterMarker {
                index: 2,
                start_sec: 21.8,
                end_sec: 46.0,
                title: "Adenosin & Kafein".into(),
                narration_excerpt: Some("Adenosin terus menumpuk di otak.".into()),
            },
        ];
        let block = build_chapters_block(&chaps);
        assert!(block.starts_with("00:00 Premis & Hook"));
        assert!(block.contains("00:22 Adenosin & Kafein"));

        let srt = build_srt_from_chapters(&chaps);
        assert!(srt.contains("00:00:00,200 -->"));
        assert!(srt.contains("Adenosin terus menumpuk di otak"));
    }

    #[test]
    fn openai_compatible_url_and_json_extract_helpers() {
        assert_eq!(
            resolve_openai_chat_url("https://openrouter.ai/api/v1/").unwrap(),
            "https://openrouter.ai/api/v1/chat/completions"
        );
        assert_eq!(
            resolve_openai_chat_url("https://api.groq.com/openai/v1/chat/completions").unwrap(),
            "https://api.groq.com/openai/v1/chat/completions"
        );
        assert_eq!(
            resolve_openai_models_url("https://openrouter.ai/api/v1/chat/completions").unwrap(),
            "https://openrouter.ai/api/v1/models"
        );
        assert_eq!(
            resolve_openai_models_url("http://127.0.0.1:11434/v1").unwrap(),
            "http://127.0.0.1:11434/v1/models"
        );
        assert!(is_localhost_url("http://127.0.0.1:11434/v1"));
        assert_eq!(
            extract_json_object("Here is the JSON:\n```json\n{\"primary_title\":\"Halo\"}\n```"),
            "{\"primary_title\":\"Halo\"}"
        );
    }

    #[test]
    fn offline_chapter_detection_splits_timed_srt_into_valid_youtube_chapters() {
        let mut srt = String::new();
        let topics = [
            "Jam pertama tidak tidur tubuh masih terasa normal.",
            "Setelah delapan belas jam koordinasi mata dan tangan mulai turun.",
            "Dua puluh empat jam tanpa tidur memicu mikrotidur mendadak.",
            "Kortisol naik tajam membuat emosi mudah tersinggung.",
            "Cara paling aman memulihkan ritme sirkadian setelah begadang.",
        ];
        for i in 0..25usize {
            let s = i * 12;
            let e = s + 10;
            let topic = topics[i / 5];
            srt.push_str(&format!(
                "{}\n{} --> {}\n{} Kalimat tambahan segmen {i}.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time(e as f64),
                topic
            ));
        }

        let chaps = detect_chapters_from_srt_offline(&srt, 300.0, false);
        assert!(chaps.len() >= 3, "expected >= 3 chapters, got {}", chaps.len());
        assert_eq!(chaps[0].start_sec, 0.0);
        for w in chaps.windows(2) {
            assert!(w[1].start_sec - w[0].start_sec >= 15.0);
        }
        let block = build_chapters_block(&chaps);
        assert!(block.starts_with("00:00 "));
        assert!(block.lines().count() >= 3);
    }

    #[test]
    fn sampled_srt_covers_full_timeline_within_budget() {
        let mut srt = String::new();
        for i in 0..80usize {
            let s = i * 10;
            let e = s + 8;
            srt.push_str(&format!(
                "{}\n{} --> {}\nPenjelasan rinci bagian {i} tentang efek kurang tidur pada otak.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time(e as f64),
            ));
        }

        let sampled = build_sampled_srt_for_llm(&srt, 1200);
        assert!(sampled.len() <= 1200);
        assert!(sampled.contains("[00:00]"));
        assert!(sampled.contains("[13:10]"));
    }

    #[test]
    fn offline_highlight_montage_generates_valid_non_empty_plans() {
        let mut srt = String::new();
        for i in 0..12usize {
            let s = i * 8;
            srt.push_str(&format!(
                "{}\n{} --> {}\nPoin menarik segmen {i} tentang tidur dan otak.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time((s + 7) as f64)
            ));
        }
        let proj = ProjectImport {
            id: "test-montage".into(),
            name: "Tes Montage".into(),
            root_dir: ".".into(),
            master_video_path: None,
            share_video_path: None,
            narration_text: String::new(),
            chapters: vec![],
            recommended_clips: vec![],
            probe: Some(crate::models::VideoProbe {
                path: "x.mp4".into(),
                width: 1920,
                height: 1080,
                duration_sec: 100.0,
                fps: 30.0,
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                size_bytes: 1000,
                bitrate_kbps: 2000,
            }),
            created_at: Utc::now(),
        };
        let peaks = vec![
            AudioPeak { time_sec: 18.0, rms_db: -11.0 },
            AudioPeak { time_sec: 64.0, rms_db: -9.5 },
            AudioPeak { time_sec: 88.0, rms_db: -10.2 },
        ];
        let plans = suggest_montages_offline(&proj, &srt, &peaks);
        assert!(plans.len() >= 2);
        for plan in &plans {
            assert!(plan.segments.len() >= 2);
            for seg in &plan.segments {
                assert!(seg.end_sec > seg.start_sec + 2.0);
                assert!(seg.end_sec <= 100.0);
            }
        }
    }
