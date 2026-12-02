use super::*;
use crate::http::kanalcast_temp_dir;
use crate::models::{ClipPreset, Platform, VerticalCropMode, WordTimestamp};
use uuid::Uuid;

    #[test]
    fn vertical_crop_filter_is_deterministic() {
        let preset = ClipPreset {
            id: "c1".into(),
            label: "Hook".into(),
            start_sec: 0.0,
            end_sec: 35.0,
            crop_mode: VerticalCropMode::Crop,
            burn_subtitles: false,
            ..ClipPreset::default()
        };
        let f = build_vertical_filter(&preset, 1920, 1080, None);
        assert!(f.contains("crop=608:1080:656:0"));
        assert!(f.contains("scale=1080:1920"));
    }

    #[test]
    fn split_screen_and_dsp_filtergraph_builds_cleanly() {
        let preset = ClipPreset {
            crop_mode: VerticalCropMode::SplitTopFace,
            split_face_zoom: 1.8,
            split_face_x_offset: 0.6,
            split_face_y_offset: 0.5,
            show_progress_bar: true,
            voice_enhance: true,
            bgm_volume: 0.25,
            ..ClipPreset::default()
        };
        let (graph, has_audio) = build_full_filter_graph(
            &preset,
            1920,
            1080,
            true,
            12.0,
            &[(0.0, 4.0), (6.0, 14.0)],
            None,
            None,
            Some(1),
            Some(2),
        );
        assert!(has_audio);
        assert!(graph.contains("concat=n=2:v=1:a=1[v_src][a_src]"));
        assert!(graph.contains("vstack=inputs=2"));
        assert!(graph.contains("colorchannelmixer=aa=0.65"));
        assert!(graph.contains("color=c=#5CA4F6:s=1080x8"));
        assert!(graph.contains("highpass=f=80,afftdn="));
        assert!(graph.contains("sidechaincompress="));
        assert!(graph.contains("[aout]"));
    }

    #[test]
    fn silencedetect_parser_and_speech_segments_work() {
        let log = "\
[silencedetect @ 0x1] silence_start: 2.0\n\
[silencedetect @ 0x1] silence_end: 4.5 | silence_duration: 2.5\n\
[silencedetect @ 0x1] silence_start: 8.0\n\
[silencedetect @ 0x1] silence_end: 10.0 | silence_duration: 2.0\n";
        let silences = parse_silencedetect_log(log, 12.0);
        assert_eq!(silences.len(), 2);
        let (kept, removed) = build_kept_speech_segments(&silences, 12.0, 0.10, 24);
        assert_eq!(kept.len(), 3);
        assert!(removed > 3.8 && removed < 4.5);
    }

    #[test]
    fn audio_peak_extractor_spaces_and_ranks_peaks() {
        let windows = vec![
            (0.5, -38.0),
            (2.5, -36.0),
            (5.5, -14.0),
            (10.5, -15.0), // too close to 5.5
            (18.5, -35.0),
            (32.5, -11.5),
            (45.5, -37.0),
            (60.5, -12.0),
        ];
        let peaks = extract_top_audio_peaks(&windows, 5, 22.0);
        assert_eq!(peaks.len(), 3);
        assert!((peaks[0].time_sec - 5.5).abs() < 0.01);
        assert!((peaks[1].time_sec - 32.5).abs() < 0.01);
        assert!((peaks[2].time_sec - 60.5).abs() < 0.01);
    }

    #[test]
    fn instagram_validator_flags_landscape_and_long_video() {
        let probe = VideoProbe {
            path: "master.mp4".into(),
            width: 1920,
            height: 1080,
            duration_sec: 306.3,
            fps: 30.0,
            video_codec: "h264".into(),
            audio_codec: Some("aac".into()),
            size_bytes: 73_000_000,
            bitrate_kbps: 2000,
        };
        let issues = validate_for_platform(&probe, Platform::Instagram);
        assert_eq!(issues.len(), 2);
    }

    #[test]
    fn end_to_end_real_ffmpeg_studio_pro_render_pipeline() {
        let cfg = AppConfig::default();
        let media = MediaEngine::from_config(&cfg);
        if media.check_ffmpeg().is_err() {
            // Skip gracefully on environments without FFmpeg installed.
            return;
        }

        let work_dir = kanalcast_temp_dir().join(format!("kc_e2e_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&work_dir).unwrap();
        struct DirGuard(PathBuf);
        impl Drop for DirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _dir_guard = DirGuard(work_dir.clone());

        let src_video = work_dir.join("src_16x9.mp4");
        let bgm_mp3 = work_dir.join("bgm.mp3");
        let logo_png = work_dir.join("logo.png");
        let srt_path = work_dir.join("subtitles.srt");
        let out_split = work_dir.join("out_split_pro.mp4");
        let out_track = work_dir.join("out_track_pro.mp4");
        let out_split_screen = work_dir.join("out_split_screen.mp4");

        // 1. Synthesize 7-second 1280x720 video with speech-band tones [0..2.2s], dead silence [2.2..4.8s], loud climax [4.8..7.0s].
        let gen_vid = new_command(&cfg.ffmpeg_bin)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1280x720:rate=30:duration=7",
                "-f",
                "lavfi",
                "-i",
                "aevalsrc=if(between(t\\,2.2\\,4.8)\\,0\\,if(gte(t\\,5.0)\\,0.45*sin(2*PI*440*t)\\,0.18*sin(2*PI*330*t))):s=48000:d=7",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
            ])
            .arg(&src_video)
            .output()
            .expect("ffmpeg synthetic video");
        assert!(
            gen_vid.status.success(),
            "synthetic video failed: {}",
            String::from_utf8_lossy(&gen_vid.stderr)
        );

        // 2. Synthesize BGM audio + PNG watermark + SRT + word-level sidecar JSON.
        let gen_bgm = new_command(&cfg.ffmpeg_bin)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=220:sample_rate=48000:duration=3",
                "-c:a",
                "libmp3lame",
                "-b:a",
                "96k",
            ])
            .arg(&bgm_mp3)
            .output()
            .expect("ffmpeg bgm");
        assert!(gen_bgm.status.success());

        let gen_logo = new_command(&cfg.ffmpeg_bin)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=#5CA4F6:s=128x128:d=0.1",
                "-frames:v",
                "1",
            ])
            .arg(&logo_png)
            .output()
            .expect("ffmpeg logo");
        assert!(gen_logo.status.success());

        let srt_text = "\
1
00:00:00,200 --> 00:00:02,000
Halo kreator hebat

2
00:00:05,000 --> 00:00:06,800
Fitur pro jalan mulus
";
        std::fs::write(&srt_path, srt_text).unwrap();
        let words = vec![
            WordTimestamp { word: "Halo".into(), start_sec: 0.2, end_sec: 0.7 },
            WordTimestamp { word: "kreator".into(), start_sec: 0.8, end_sec: 1.3 },
            WordTimestamp { word: "hebat".into(), start_sec: 1.4, end_sec: 2.0 },
            WordTimestamp { word: "Fitur".into(), start_sec: 5.0, end_sec: 5.5 },
            WordTimestamp { word: "pro".into(), start_sec: 5.6, end_sec: 5.9 },
            WordTimestamp { word: "jalan".into(), start_sec: 6.0, end_sec: 6.3 },
            WordTimestamp { word: "mulus".into(), start_sec: 6.4, end_sec: 6.8 },
        ];
        crate::whisper::save_words_sidecar(&srt_path, &words).unwrap();

        // 3. Test Audio Peak Detector on real video.
        let peaks = media.detect_audio_peaks(&src_video).unwrap();
        assert!(!peaks.is_empty(), "expected audio peaks on loud tone segment");

        // 4. Test Kitchen-Sink Studio Pro Render (SplitTopFace + Silence Cut + Voice DSP + BGM Auto-Ducking
        //    + Watermark + Progress Bar + Word-Synced Cobalt Karaoke + Hook Banner + Outro CTA + 60fps + Auto GPU).
        let pro_preset = ClipPreset {
            id: "e2e-pro".into(),
            label: "E2E Pro Clip".into(),
            start_sec: 0.0,
            end_sec: 7.0,
            crop_mode: VerticalCropMode::SplitTopFace,
            burn_subtitles: true,
            karaoke_subtitles: true,
            subtitle_style: "cobalt".into(),
            subtitle_font: "Segoe UI".into(),
            subtitle_position: "bottom_safe".into(),
            subtitle_font_size: 58,
            subtitle_max_words: 3,
            hook_banner_text: Some("Hook 3 Detik Pertama!".into()),
            hook_banner_sec: 2.5,
            outro_cta_text: Some("Tonton video lengkapnya!".into()),
            show_progress_bar: true,
            watermark_path: Some(logo_png.to_string_lossy().into_owned()),
            watermark_opacity: 0.7,
            watermark_position: "top_right".into(),
            remove_silence: true,
            silence_threshold_db: -34.0,
            silence_min_sec: 0.6,
            voice_enhance: true,
            bgm_path: Some(bgm_mp3.to_string_lossy().into_owned()),
            bgm_volume: 0.25,
            split_face_zoom: 1.8,
            split_face_x_offset: 0.5,
            split_face_y_offset: 0.5,
            output_fps: 60,
            hw_encoder: "auto".into(),
            ..ClipPreset::default()
        };

        let mut progress_events = Vec::new();
        let res = media
            .render_vertical_clip_with_progress(
                &src_video,
                &out_split,
                &pro_preset,
                Some(&srt_path),
                None,
                |ev| progress_events.push(ev),
            )
            .expect("kitchen-sink studio pro render must succeed");

        assert_eq!(res.width, 1080);
        assert_eq!(res.height, 1920);
        assert!(res.size_bytes > 10_000);
        assert!(res.karaoke_burned);
        assert!(res.word_level_synced, "sidecar word timestamps should activate word_level_synced");
        assert!(res.voice_enhanced);
        assert!(res.bgm_mixed);
        assert!(
            res.silence_removed_sec >= 1.5,
            "expected >= 1.5s dead air cut, got {}",
            res.silence_removed_sec
        );
        assert!(
            res.duration_sec < 5.8,
            "expected trimmed output < 5.8s after silence cut, got {:.2}s",
            res.duration_sec
        );
        assert!(progress_events.iter().any(|p| p.percent == 100));

        // 5. Test Auto-Track Crop + Silence Cut + Hormozi Box style together.
        let track_preset = ClipPreset {
            id: "e2e-track".into(),
            label: "E2E Track Clip".into(),
            start_sec: 0.0,
            end_sec: 7.0,
            crop_mode: VerticalCropMode::Crop,
            auto_track_face: true,
            remove_silence: true,
            subtitle_style: "box".into(),
            subtitle_position: "middle".into(),
            output_fps: 30,
            hw_encoder: "cpu".into(),
            ..ClipPreset::default()
        };
        let res_track = media
            .render_vertical_clip(&src_video, &out_track, &track_preset, Some(&srt_path))
            .expect("auto-track + silence cut render must succeed");
        assert_eq!(res_track.width, 1080);
        assert_eq!(res_track.height, 1920);
        assert!(res_track.face_tracked);
        assert_eq!(res_track.encoder_used, "libx264");

        // 6. Test SplitTopScreen layout cleanly.
        let split_screen_preset = ClipPreset {
            id: "e2e-split-screen".into(),
            label: "E2E SplitTopScreen".into(),
            start_sec: 0.0,
            end_sec: 2.0,
            crop_mode: VerticalCropMode::SplitTopScreen,
            burn_subtitles: false,
            hw_encoder: "cpu".into(),
            ..ClipPreset::default()
        };
        let res_ss = media
            .render_vertical_clip(&src_video, &out_split_screen, &split_screen_preset, None)
            .expect("split_top_screen render must succeed");
        assert_eq!(res_ss.width, 1080);
        assert_eq!(res_ss.height, 1920);
    }

    #[test]
    fn end_to_end_real_ffmpeg_highlight_montage_render() {
        use crate::models::MontageSegment;
        let cfg = AppConfig::default();
        let media = MediaEngine::from_config(&cfg);
        if media.check_ffmpeg().is_err() {
            return;
        }

        let work_dir = kanalcast_temp_dir().join(format!("kc_montage_e2e_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&work_dir).unwrap();
        struct DirGuard(PathBuf);
        impl Drop for DirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = DirGuard(work_dir.clone());

        let src_video = work_dir.join("src_long.mp4");
        let srt_path = work_dir.join("sub.srt");
        let out_cut = work_dir.join("montage_cut.mp4");
        let out_xfade = work_dir.join("montage_xfade.mp4");

        // Create 12-second 16:9 test source with color bands + continuous 440Hz tone.
        let gen_src = Command::new(&media.ffmpeg_bin)
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=640x360:rate=30:duration=12",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=12",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&src_video)
            .output()
            .unwrap();
        assert!(gen_src.status.success());

        std::fs::write(
            &srt_path,
            "1\n00:00:08,500 --> 00:00:10,500\nHook klimaks pertama\n\n\
             2\n00:00:01,000 --> 00:00:03,000\nFakta awal pembuka\n\n\
             3\n00:00:05,000 --> 00:00:07,000\nPenjelasan inti akhir\n\n",
        )
        .unwrap();

        let segs = vec![
            MontageSegment {
                start_sec: 8.0,
                end_sec: 11.0,
                role: "Hook".into(),
                note: String::new(),
            },
            MontageSegment {
                start_sec: 0.5,
                end_sec: 3.5,
                role: "Inti".into(),
                note: String::new(),
            },
            MontageSegment {
                start_sec: 4.5,
                end_sec: 7.5,
                role: "Penutup".into(),
                note: String::new(),
            },
        ];

        let preset_cut = ClipPreset {
            id: "montage-cut".into(),
            label: "Montage Cut".into(),
            start_sec: 0.5,
            end_sec: 3.5,
            crop_mode: VerticalCropMode::PadBlur,
            burn_subtitles: true,
            karaoke_subtitles: true,
            hw_encoder: "cpu".into(),
            montage_segments: Some(segs.clone()),
            montage_transition: Some("cut".into()),
            ..ClipPreset::default()
        };
        let res_cut = media
            .render_vertical_clip(&src_video, &out_cut, &preset_cut, Some(&srt_path))
            .expect("montage cut render must succeed");
        assert_eq!(res_cut.width, 1080);
        assert_eq!(res_cut.height, 1920);
        assert!(
            res_cut.duration_sec >= 8.2 && res_cut.duration_sec <= 9.8,
            "expected ~9.0s montage cut output, got {:.2}s",
            res_cut.duration_sec
        );

        let preset_xfade = ClipPreset {
            id: "montage-xfade".into(),
            label: "Montage Xfade".into(),
            start_sec: 0.5,
            end_sec: 3.5,
            crop_mode: VerticalCropMode::Crop,
            auto_track_face: true,
            burn_subtitles: true,
            karaoke_subtitles: true,
            hw_encoder: "cpu".into(),
            montage_segments: Some(segs),
            montage_transition: Some("crossfade".into()),
            ..ClipPreset::default()
        };
        let res_xfade = media
            .render_vertical_clip(&src_video, &out_xfade, &preset_xfade, Some(&srt_path))
            .expect("montage crossfade + auto-track render must succeed");
        assert_eq!(res_xfade.width, 1080);
        assert_eq!(res_xfade.height, 1920);
        assert!(res_xfade.face_tracked);
        assert!(
            res_xfade.duration_sec >= 7.8 && res_xfade.duration_sec <= 9.2,
            "expected ~8.6s montage crossfade output, got {:.2}s",
            res_xfade.duration_sec
        );
    }

    #[test]
    fn extract_silence_spans_detects_real_pauses_and_ignores_flat_tone() {
        let mut frames = vec![-14.0_f64; 120];
        for f in &mut frames[40..60] {
            *f = -48.0;
        }
        let spans = extract_silence_spans_from_rms(&frames, 0.05, 0.15);
        assert_eq!(spans.len(), 1);
        assert!((spans[0].0 - 2.0).abs() < 0.06);
        assert!((spans[0].1 - 3.0).abs() < 0.06);

        let flat = vec![-18.0_f64; 60];
        assert!(extract_silence_spans_from_rms(&flat, 0.05, 0.15).is_empty());
    }
