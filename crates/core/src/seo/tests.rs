    use super::ai_analysis::{
        build_seo_enhance_prompt, clips_overlap_heavily, resolve_content_is_english,
        sanitize_chapters,
    };
    use super::montage::{
        montage_plan_overlaps_excluded, resolve_llm_montages_json, segment_overlaps_excluded_range,
    };
    use super::packaging::format_srt_time;
    use super::*;
    use crate::models::{
        AudioPeak, ChapterMarker, ExcludedMontageHint, ExcludedRange, MontagePlan, MontageSegment,
        ProjectImport, WordTimestamp,
    };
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
        assert_eq!(
            extract_json_object(
                "Result: {\"a\":{\"b\":\"{braces}\"}} trailing {note: ignored}"
            ),
            "{\"a\":{\"b\":\"{braces}\"}}"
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

    #[test]
    fn utterances_from_words_respect_sentence_decimals_abbreviations_and_pauses() {
        let words = vec![
            WordTimestamp { word: "Menurut".into(), start_sec: 1.00, end_sec: 1.35 },
            WordTimestamp { word: "dr.".into(), start_sec: 1.38, end_sec: 1.58 },
            WordTimestamp { word: "Budi".into(), start_sec: 1.60, end_sec: 1.92 },
            WordTimestamp { word: "naik".into(), start_sec: 1.95, end_sec: 2.20 },
            WordTimestamp { word: "3.5".into(), start_sec: 2.24, end_sec: 2.60 },
            WordTimestamp { word: "persen.".into(), start_sec: 2.65, end_sec: 3.10 },
            WordTimestamp { word: "Lalu".into(), start_sec: 3.65, end_sec: 3.90 },
            WordTimestamp { word: "apakah".into(), start_sec: 3.94, end_sec: 4.30 },
            WordTimestamp { word: "ini".into(), start_sec: 4.33, end_sec: 4.50 },
            WordTimestamp { word: "aman?".into(), start_sec: 4.55, end_sec: 4.95 },
        ];

        let utterances = build_utterances_from_transcript("", Some(&words), 10.0);
        assert_eq!(utterances.len(), 2);
        assert_eq!(utterances[0].id, 1);
        assert_eq!(utterances[0].text, "Menurut dr. Budi naik 3.5 persen.");
        assert!(utterances[0].ends_sentence);
        assert!((utterances[0].start_sec - 1.0).abs() < 0.02);
        assert!((utterances[0].end_sec - 3.1).abs() < 0.02);

        assert_eq!(utterances[1].id, 2);
        assert_eq!(utterances[1].text, "Lalu apakah ini aman?");
        assert!(utterances[1].ends_sentence);
    }

    #[test]
    fn utterances_from_srt_merge_mid_sentence_cues() {
        let srt = "\
1
00:00:00,000 --> 00:00:02,000
Kenapa otak kita

2
00:00:02,100 --> 00:00:04,000
sering merasa lelah saat

3
00:00:04,100 --> 00:00:06,000
kurang tidur semalaman?

4
00:00:06,800 --> 00:00:09,000
Ini jawabannya.
";
        let utterances = build_utterances_from_transcript(srt, None, 15.0);
        assert_eq!(utterances.len(), 2);
        assert_eq!(
            utterances[0].text,
            "Kenapa otak kita sering merasa lelah saat kurang tidur semalaman?"
        );
        assert!((utterances[0].start_sec - 0.0).abs() < 0.02);
        assert!((utterances[0].end_sec - 6.0).abs() < 0.02);
        assert_eq!(utterances[1].text, "Ini jawabannya.");
        assert!((utterances[1].start_sec - 6.8).abs() < 0.02);
    }

    #[test]
    fn llm_utterance_id_selection_completes_sentences_and_snaps_to_silence() {
        let utterances = vec![
            TranscriptUtterance {
                id: 1,
                start_sec: 1.0,
                end_sec: 4.0,
                text: "Ini pembukaan lengkap.".into(),
                ends_sentence: true,
            },
            TranscriptUtterance {
                id: 2,
                start_sec: 4.5,
                end_sec: 7.5,
                text: "Tetapi masalah utamanya".into(),
                ends_sentence: false,
            },
            TranscriptUtterance {
                id: 3,
                start_sec: 7.7,
                end_sec: 10.2,
                text: "baru muncul setelah malam kedua.".into(),
                ends_sentence: true,
            },
            TranscriptUtterance {
                id: 4,
                start_sec: 10.8,
                end_sec: 14.0,
                text: "Kesimpulannya tidur itu penting.".into(),
                ends_sentence: true,
            },
        ];
        let silences = vec![(0.50, 0.96), (4.05, 4.46), (10.25, 10.75)];
        let val = serde_json::json!({
            "montages": [{
                "label": "Tes Story",
                "reason": "Alur jelas",
                "score": 93,
                "transition": "cut",
                "segments": [
                    { "start_id": "u1", "end_id": "u1", "role": "Hook", "note": "Pembuka" },
                    { "start_id": 2, "end_id": 2, "role": "Inti", "note": "Masalah" }
                ]
            }]
        });

        let resolved = resolve_llm_montages_json(&val, &utterances, &silences, 20.0);
        assert_eq!(resolved.len(), 1);
        let segs = &resolved[0].segments;
        assert_eq!(segs.len(), 2);

        // Segment 1 receives breath lead-in and pause decay without clipping u1 or entering u2.
        assert!(segs[0].start_sec >= 0.52 && segs[0].start_sec <= 0.96);
        assert!(segs[0].end_sec >= 4.00 && segs[0].end_sec < 4.46);

        // Segment 2 asked to stop on incomplete u2 -> auto-extends cleanly through end of u3, avoiding u4.
        assert!(segs[1].start_sec >= 4.08 && segs[1].start_sec <= 4.48);
        assert!(segs[1].end_sec >= 10.20 && segs[1].end_sec < 10.76);
    }

    #[test]
    fn llm_raw_timestamp_fallback_snaps_to_complete_utterance_boundaries() {
        let utterances = vec![
            TranscriptUtterance {
                id: 1,
                start_sec: 1.0,
                end_sec: 4.2,
                text: "Kalimat pertama selesai tuntas.".into(),
                ends_sentence: true,
            },
            TranscriptUtterance {
                id: 2,
                start_sec: 5.0,
                end_sec: 8.5,
                text: "Kalimat kedua selesai tuntas.".into(),
                ends_sentence: true,
            },
        ];
        let val = serde_json::json!({
            "montages": [{
                "label": "Fallback Snap",
                "reason": "Test snapping",
                "transition": "cut",
                "segments": [
                    { "start_sec": 1.6, "end_sec": 3.4, "role": "Hook", "note": "" },
                    { "start_sec": 5.4, "end_sec": 7.8, "role": "Klimaks", "note": "" }
                ]
            }]
        });
        let resolved = resolve_llm_montages_json(&val, &utterances, &[], 12.0);
        assert_eq!(resolved.len(), 1);
        assert!(resolved[0].segments[0].start_sec <= 1.0);
        assert!(resolved[0].segments[0].end_sec >= 4.2);
        assert!(resolved[0].segments[1].start_sec <= 5.0);
        assert!(resolved[0].segments[1].end_sec >= 8.5);
    }

    #[test]
    fn content_language_prefers_default_language_over_ui() {
        let mut cfg = crate::config::AppConfig {
            default_language: "id".into(),
            ui_language: "en".into(),
            ..Default::default()
        };
        assert!(!resolve_content_is_english(&cfg));

        cfg.default_language = "en".into();
        cfg.ui_language = "id".into();
        assert!(resolve_content_is_english(&cfg));

        cfg.default_language = "auto".into();
        assert!(!resolve_content_is_english(&cfg));
        cfg.ui_language = "en".into();
        assert!(resolve_content_is_english(&cfg));
    }

    #[test]
    fn sanitize_chapters_prepends_intro_when_first_chapter_is_late_and_caps_end() {
        let items = vec![
            serde_json::json!({ "start_sec": 45.0, "title": "Masalah Utama" }),
            serde_json::json!({ "start_sec": 95.0, "title": "Studi Kasus" }),
            serde_json::json!({ "start_sec": 145.0, "title": "Penutup Singkat" }),
        ];
        let chaps = sanitize_chapters(&items, 150.0);
        assert_eq!(chaps[0].start_sec, 0.0);
        assert_eq!(chaps[0].title, "Intro");
        assert_eq!(chaps[1].start_sec, 45.0);
        assert_eq!(chaps[1].title, "Masalah Utama");
        assert!(chaps.last().unwrap().end_sec <= 150.0);
    }

    #[tokio::test]
    async fn offline_viral_clipper_prefers_loudest_audio_peaks() {
        let proj = ProjectImport {
            id: "test-peaks".into(),
            name: "Tes Peaks".into(),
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
                duration_sec: 300.0,
                fps: 30.0,
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                size_bytes: 1000,
                bitrate_kbps: 2000,
            }),
            created_at: Utc::now(),
        };
        let peaks = vec![
            AudioPeak { time_sec: 15.0, rms_db: -25.0 },
            AudioPeak { time_sec: 45.0, rms_db: -24.0 },
            AudioPeak { time_sec: 75.0, rms_db: -23.0 },
            AudioPeak { time_sec: 110.0, rms_db: -22.0 },
            AudioPeak { time_sec: 220.0, rms_db: -4.5 },
        ];
        let cfg = crate::config::AppConfig {
            llm_provider: "none".into(),
            ..Default::default()
        };
        let clips = detect_ai_viral_clips_with_peaks(&proj, "", &peaks, &cfg)
            .await
            .unwrap();
        assert!(
            clips.iter().any(|c| c.start_sec <= 220.0 && c.end_sec >= 220.0),
            "expected loudest -4.5 dB peak at 220s to be selected, got {:?}",
            clips
        );
    }

    #[tokio::test]
    async fn viral_clip_variation_excludes_previous_ranges_and_exhausts_cleanly() {
        let mut srt = String::new();
        for i in 0..16usize {
            let s = i * 25;
            let e = s + 24;
            srt.push_str(&format!(
                "{}\n{} --> {}\nFakta penting segmen {i} tentang cara otak memproses informasi cepat.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time(e as f64),
            ));
        }
        let proj = ProjectImport {
            id: "test-clip-var".into(),
            name: "Tes Variasi Klip".into(),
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
                duration_sec: 400.0,
                fps: 30.0,
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                size_bytes: 1000,
                bitrate_kbps: 2000,
            }),
            created_at: Utc::now(),
        };
        let cfg = crate::config::AppConfig {
            llm_provider: "none".into(),
            ..Default::default()
        };

        let batch1 = detect_ai_viral_clips_with_exclusions(&proj, &srt, None, &[], &[], &[], &cfg)
            .await
            .unwrap();
        assert!(!batch1.is_empty());

        let excluded: Vec<ExcludedRange> = batch1
            .iter()
            .map(|c| ExcludedRange {
                start_sec: c.start_sec,
                end_sec: c.end_sec,
                label: Some(c.label.clone()),
            })
            .collect();

        let batch2 =
            detect_ai_viral_clips_with_exclusions(&proj, &srt, None, &[], &[], &excluded, &cfg)
                .await
                .unwrap();
        assert!(!batch2.is_empty(), "expected fresh non-overlapping clip variations");
        for c2 in &batch2 {
            for c1 in &batch1 {
                assert!(
                    !clips_overlap_heavily(c1, c2),
                    "batch2 clip {:?} overlapped batch1 clip {:?}",
                    c2,
                    c1
                );
            }
        }

        let full_exclusion = vec![ExcludedRange {
            start_sec: 0.0,
            end_sec: 400.0,
            label: Some("All".into()),
        }];
        let exhausted = detect_ai_viral_clips_with_exclusions(
            &proj,
            &srt,
            None,
            &[],
            &[],
            &full_exclusion,
            &cfg,
        )
        .await
        .unwrap();
        assert!(exhausted.is_empty(), "expected empty clips when full video is excluded");
    }

    #[test]
    fn offline_montage_variation_excludes_previous_plans_and_returns_fresh_scenes() {
        let mut srt = String::new();
        for i in 0..24usize {
            let s = i * 10;
            let e = s + 9;
            srt.push_str(&format!(
                "{}\n{} --> {}\nPoin menarik segmen {i} tentang tidur dan fokus otak.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time(e as f64),
            ));
        }
        let proj = ProjectImport {
            id: "test-montage-var".into(),
            name: "Tes Variasi Montage".into(),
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
                duration_sec: 250.0,
                fps: 30.0,
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                size_bytes: 1000,
                bitrate_kbps: 2000,
            }),
            created_at: Utc::now(),
        };
        let peaks = vec![
            AudioPeak { time_sec: 45.0, rms_db: -10.5 },
            AudioPeak { time_sec: 125.0, rms_db: -9.8 },
            AudioPeak { time_sec: 195.0, rms_db: -10.0 },
        ];

        let batch1 = suggest_montages_offline_with_exclusions(&proj, &srt, None, &peaks, &[], &[]);
        assert!(batch1.len() >= 2);

        let excluded: Vec<ExcludedMontageHint> = batch1
            .iter()
            .map(|p| ExcludedMontageHint {
                label: p.label.clone(),
                segments: p
                    .segments
                    .iter()
                    .map(|s| ExcludedRange {
                        start_sec: s.start_sec,
                        end_sec: s.end_sec,
                        label: Some(s.role.clone()),
                    })
                    .collect(),
            })
            .collect();
        let excluded_segs: Vec<ExcludedRange> = excluded
            .iter()
            .flat_map(|m| m.segments.iter().cloned())
            .collect();

        let batch2 =
            suggest_montages_offline_with_exclusions(&proj, &srt, None, &peaks, &[], &excluded);
        assert!(!batch2.is_empty(), "expected fresh non-overlapping montage variations");
        for plan in &batch2 {
            assert!(plan.segments.len() >= 2);
            assert!(!montage_plan_overlaps_excluded(plan, &excluded));
            for seg in &plan.segments {
                assert!(
                    !excluded_segs
                        .iter()
                        .any(|r| segment_overlaps_excluded_range(seg.start_sec, seg.end_sec, r)),
                    "variation montage segment {:?} overlapped excluded segments",
                    seg
                );
            }
        }

        let full_exclusion = vec![ExcludedMontageHint {
            label: "Full Video".into(),
            segments: vec![ExcludedRange {
                start_sec: 0.0,
                end_sec: 250.0,
                label: None,
            }],
        }];
        let exhausted = suggest_montages_offline_with_exclusions(
            &proj,
            &srt,
            None,
            &peaks,
            &[],
            &full_exclusion,
        );
        assert!(exhausted.is_empty(), "expected no montages when full timeline is excluded");
    }

    #[test]
    fn montage_plan_overlap_detector_catches_duplicate_title_and_scene_overlap() {
        let plan = MontagePlan {
            id: "m1".into(),
            label: "Montage Hook".into(),
            reason: "Tes".into(),
            score: Some(90),
            transition: "cut".into(),
            segments: vec![
                MontageSegment { start_sec: 0.0, end_sec: 8.0, role: "Hook".into(), note: String::new() },
                MontageSegment { start_sec: 30.0, end_sec: 38.0, role: "Inti".into(), note: String::new() },
                MontageSegment { start_sec: 70.0, end_sec: 78.0, role: "Klimaks".into(), note: String::new() },
            ],
        };

        let same_title = vec![ExcludedMontageHint {
            label: "  montage hook ".into(),
            segments: vec![],
        }];
        assert!(montage_plan_overlaps_excluded(&plan, &same_title));

        let heavy_overlap = vec![ExcludedMontageHint {
            label: "Other Plan".into(),
            segments: vec![
                ExcludedRange { start_sec: 0.0, end_sec: 8.0, label: None },
                ExcludedRange { start_sec: 30.0, end_sec: 38.0, label: None },
            ],
        }];
        assert!(montage_plan_overlaps_excluded(&plan, &heavy_overlap));

        let distinct = vec![ExcludedMontageHint {
            label: "Other Plan".into(),
            segments: vec![
                ExcludedRange { start_sec: 12.0, end_sec: 20.0, label: None },
                ExcludedRange { start_sec: 50.0, end_sec: 58.0, label: None },
                ExcludedRange { start_sec: 90.0, end_sec: 98.0, label: None },
            ],
        }];
        assert!(!montage_plan_overlaps_excluded(&plan, &distinct));
    }

    #[test]
    fn offline_seo_derives_title_and_tags_from_transcript_instead_of_generic_filename() {
        let proj = ProjectImport {
            id: "test-offline-seo".into(),
            name: "VID_20260412_final_v2".into(),
            root_dir: ".".into(),
            master_video_path: None,
            share_video_path: None,
            narration_text: "Halo semuanya. Minum kopi tepat setelah bangun tidur bikin kafein kalah saing. Adenosin pada otak baru siap menerima kafein 90 menit kemudian."
                .into(),
            chapters: vec![],
            recommended_clips: vec![],
            probe: None,
            created_at: Utc::now(),
        };
        let cfg = crate::config::AppConfig::default();
        let pkg = generate_seo_package(&proj, &cfg);
        let lower_title = pkg.primary_title.to_ascii_lowercase();
        assert!(!lower_title.contains("vid_20260412"));
        assert!(!lower_title.contains("pembahasan lengkap"));
        assert!(!lower_title.contains("bedah tuntas"));
        assert!(
            lower_title.contains("kafein") || lower_title.contains("kopi"),
            "expected transcript-derived title, got: {}",
            pkg.primary_title
        );
        assert!(!pkg.youtube_tags.iter().any(|t| t.contains("efek vid") || t.contains("fakta vid")));
        assert!(pkg.youtube_tags.iter().any(|t| t == "kafein" || t == "kopi"));

        let en_cfg = crate::config::AppConfig {
            default_language: "en".into(),
            ui_language: "en".into(),
            ..Default::default()
        };
        let en_pkg = generate_seo_package(&proj, &en_cfg);
        assert!(!en_pkg.threads_post.contains("Pernah mengalami"));
    }

    #[test]
    fn title_linter_penalizes_ai_slop_templates() {
        let slop = score_title("Bedah Tuntas Cara Kerja Mesin Jet dari Awal sampai Akhir");
        let crisp = score_title("Kenapa Mesin Jet Bisa Mendorong Pesawat 900 Km/Jam?");
        assert!(slop.score < crisp.score);
        assert!(!slop.warnings.is_empty());
    }

    #[test]
    fn seo_llm_prompt_prioritizes_transcript_and_includes_anti_slop_rules() {
        let mut srt = String::new();
        for i in 0..8usize {
            let s = i * 8;
            srt.push_str(&format!(
                "{}\n{} --> {}\nMenjelaskan cara turbin kompresor mesin jet bekerja pada menit {i}.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time((s + 7) as f64),
            ));
        }
        let proj = ProjectImport {
            id: "test-prompt".into(),
            name: "screen_recording_01_fix".into(),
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
                duration_sec: 70.0,
                fps: 30.0,
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                size_bytes: 1000,
                bitrate_kbps: 2000,
            }),
            created_at: Utc::now(),
        };
        let cfg = crate::config::AppConfig::default();
        let mut base = generate_seo_package(&proj, &cfg);
        base.srt_subtitles = srt;

        let (prompt, _, can_refine_chaps) = build_seo_enhance_prompt(&proj, &base, &cfg);
        assert!(can_refine_chaps);
        assert!(prompt.contains("PRIMARY SOURCE OF TRUTH"));
        assert!(prompt.contains("LOW PRIORITY reference only"));
        assert!(prompt.contains("STRICT ANTI-SLOP"));
        assert!(prompt.contains("ANTI-SPOILER TITLE RULE"));
        assert!(prompt.contains("shorts_title"));
        assert!(prompt.contains("shorts_description"));
        assert!(prompt.contains("turbin kompresor"));
    }

    #[test]
    fn seo_llm_prompt_preserves_non_generic_core_topic_and_long_form_rules() {
        let mut srt = String::new();
        for i in 0..8usize {
            let s = i * 45;
            srt.push_str(&format!(
                "{}\n{} --> {}\nAnalisis video objek GoFast berkecepatan 40 knot dan fenomena efek paralaks.\n\n",
                i + 1,
                format_srt_time(s as f64),
                format_srt_time((s + 40) as f64),
            ));
        }
        let proj = ProjectImport {
            id: "test-ufo".into(),
            name: "Misteri UFO Dan Paradoks Fermi MASTER".into(),
            root_dir: ".".into(),
            master_video_path: None,
            share_video_path: None,
            narration_text: String::new(),
            chapters: vec![],
            recommended_clips: vec![],
            probe: Some(crate::models::VideoProbe {
                path: "ufo.mp4".into(),
                width: 1920,
                height: 1080,
                duration_sec: 560.0,
                fps: 30.0,
                video_codec: "h264".into(),
                audio_codec: Some("aac".into()),
                size_bytes: 1000,
                bitrate_kbps: 2000,
            }),
            created_at: Utc::now(),
        };
        let cfg = crate::config::AppConfig::default();
        let mut base = generate_seo_package(&proj, &cfg);
        base.srt_subtitles = srt;

        let (prompt, _, can_refine_chaps) = build_seo_enhance_prompt(&proj, &base, &cfg);
        assert!(can_refine_chaps);
        assert!(prompt.contains("CORE EPISODE TOPIC / PROJECT NAME"));
        assert!(prompt.contains("Misteri UFO Dan Paradoks Fermi MASTER"));
        assert!(prompt.contains("Paragraph 1 = 2 punchy SEO hook sentences"));
        assert!(prompt.contains("15-22 high-intent search tags"));
    }

    #[test]
    fn montage_boundary_completion_bridges_mid_clause_pauses_and_aligns_start() {
        let utterances = vec![
            TranscriptUtterance {
                id: 1,
                start_sec: 1.0,
                end_sec: 3.5,
                text: "Ketika kamera inframerah merekam objek,".into(),
                ends_sentence: false,
            },
            TranscriptUtterance {
                id: 2,
                start_sec: 3.9,
                end_sec: 6.2,
                text: "kecepatan aslinya ternyata cuma 40 knot,".into(),
                ends_sentence: false,
            },
            TranscriptUtterance {
                id: 3,
                start_sec: 7.1, // 0.9s dramatic pause after comma
                end_sec: 9.8,
                text: "bukan melesat supersonik seperti dugaan awal.".into(),
                ends_sentence: true,
            },
            TranscriptUtterance {
                id: 4,
                start_sec: 14.0,
                end_sec: 17.5,
                text: "Lalu bagaimana efek paralaks menipu mata kita?".into(),
                ends_sentence: true,
            },
        ];
        let val = serde_json::json!({
            "montages": [{
                "label": "Tes Sambungan Montage",
                "reason": "Cek sambungan kalimat",
                "score": 92,
                "transition": "crossfade",
                "segments": [
                    { "start_id": "u2", "end_id": "u2", "role": "Hook", "note": "Tengah kalimat" },
                    { "start_id": "u4", "end_id": "u4", "role": "Klimaks", "note": "Pertanyaan" }
                ]
            }]
        });
        let resolved = resolve_llm_montages_json(&val, &utterances, &[], 25.0);
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].segments.len(), 2);
        // Segment 1 started mid-sentence on u2 -> pulled back to u1 (1.0s) and extended past 0.9s comma pause to u3 (9.8s).
        assert!(resolved[0].segments[0].start_sec <= 1.0);
        assert!(resolved[0].segments[0].end_sec >= 9.8);
        assert_eq!(resolved[0].transition, "crossfade");
    }
