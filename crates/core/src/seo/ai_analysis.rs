use super::llm::{call_configured_llm, extract_json_object};
use super::packaging::{
    build_chapters_block, format_youtube_timestamp, score_title, suggest_clips,
    trim_youtube_tags, truncate_on_word_boundary, youtube_tags_char_count,
};
use crate::config::AppConfig;
use crate::error::Result;
use crate::models::{
    AudioPeak, ChapterMarker, ClipPreset, MontagePlan, MontageSegment, ProjectImport, SeoPackage,
};

/// AI Viral Auto-Clipper: inspects timestamped `.SRT` transcript cues (or chapter excerpts)
/// across the ENTIRE video using multi-chunk scanning (covering 60+ minute videos/podcasts)
/// plus optional audio vocal-energy peaks, selecting 3-6 standalone high-retention moments (18s-65s).
/// Falls back to a transcript hook-density + audio-energy heuristic when no LLM API key is configured.
pub async fn detect_ai_viral_clips(
    project: &ProjectImport,
    srt_content: &str,
    cfg: &AppConfig,
) -> Result<Vec<ClipPreset>> {
    detect_ai_viral_clips_with_peaks(project, srt_content, &[], cfg).await
}

fn split_transcript_chunks(lines: &[String], max_chars: usize, max_chunks: usize) -> Vec<String> {
    if lines.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut cur = String::new();
    for line in lines {
        if !cur.is_empty() && cur.len() + line.len() + 1 > max_chars {
            chunks.push(std::mem::take(&mut cur));
            if chunks.len() >= max_chunks {
                break;
            }
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(line);
    }
    if !cur.is_empty() && chunks.len() < max_chunks {
        chunks.push(cur);
    }
    chunks
}

fn clips_overlap_heavily(a: &ClipPreset, b: &ClipPreset) -> bool {
    let overlap_s = a.start_sec.max(b.start_sec);
    let overlap_e = a.end_sec.min(b.end_sec);
    if overlap_e <= overlap_s {
        return false;
    }
    let overlap = overlap_e - overlap_s;
    let min_len = (a.end_sec - a.start_sec).min(b.end_sec - b.start_sec).max(1.0);
    overlap / min_len >= 0.35 || (a.start_sec - b.start_sec).abs() < 15.0
}

pub async fn detect_ai_viral_clips_with_peaks(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
    cfg: &AppConfig,
) -> Result<Vec<ClipPreset>> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(5.0);

    let cues = crate::captions::parse_srt(srt_content);

    let mut transcript_lines = Vec::new();
    if !cues.is_empty() {
        for cue in &cues {
            transcript_lines.push(format!(
                "[{:.1}s-{:.1}s] {}",
                cue.start_sec, cue.end_sec, cue.text
            ));
        }
    } else {
        for ch in &project.chapters {
            let excerpt = ch.narration_excerpt.as_deref().unwrap_or("");
            if !excerpt.trim().is_empty() || project.chapters.len() > 1 {
                transcript_lines.push(format!(
                    "[{:.1}s-{:.1}s] {}: {}",
                    ch.start_sec, ch.end_sec, ch.title, excerpt
                ));
            }
        }
    }

    if transcript_lines.is_empty() && audio_peaks.is_empty() {
        return Ok(suggest_clips(&project.chapters, total_dur));
    }

    // Cover up to 6 chunks (~57,000 chars -> 60+ minutes of dialogue) instead of stopping at 11k.
    let chunks = split_transcript_chunks(&transcript_lines, 9_500, 6);
    let lang_hint = if cfg.ui_language.eq_ignore_ascii_case("en") {
        "Write clip labels and reasons in concise English."
    } else {
        "Tulis label klip dan alasan dalam Bahasa Indonesia singkat tanpa em dash."
    };

    let peaks_hint = if audio_peaks.is_empty() {
        String::new()
    } else {
        let stamps: Vec<String> = audio_peaks
            .iter()
            .take(12)
            .map(|p| format!("{:.1}s ({:.1} dB)", p.time_sec, p.rms_db))
            .collect();
        format!(
            "\nHigh-energy audio moments (laughter, vocal emphasis, climax peaks): {}\n",
            stamps.join(", ")
        )
    };

    let per_chunk_target = if chunks.len() > 1 { "2 to 3" } else { "3 to 5" };
    let mut llm_candidates: Vec<ClipPreset> = Vec::new();

    for (chunk_idx, chunk_text) in chunks.iter().enumerate() {
        let prompt = format!(
            "You are an expert short-form viral video editor (YouTube Shorts, TikTok, Instagram Reels).\n\
             Video title: {}\n\
             Total video duration: {:.1} seconds. (Transcript segment {}/{})\n\
             {lang_hint}{peaks_hint}\n\
             Timestamped transcript:\n{chunk_text}\n\n\
             Select {per_chunk_target} standalone high-retention moments (each 18 to 65 seconds long, never exceeding {:.1}s) \
             that open with a strong curiosity hook or dramatic claim and end on a complete thought.\n\
             Return STRICT JSON ONLY with this exact schema:\n\
             {{\"clips\": [{{\"label\": \"Short hook title\", \"start_sec\": 12.5, \"end_sec\": 48.0, \"score\": 91, \"reason\": \"Why viewers stay until the end\"}}]}}",
            project.name,
            total_dur,
            chunk_idx + 1,
            chunks.len(),
            total_dur
        );

        let Ok(raw) = call_configured_llm(cfg, &prompt, true).await else {
            // If LLM is unconfigured or fails on the first chunk, break straight to offline heuristic.
            if chunk_idx == 0 {
                break;
            }
            continue;
        };

        let json_str = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
            if let Some(arr) = val["clips"].as_array() {
                for (idx, item) in arr.iter().enumerate().take(6) {
                    let s = item["start_sec"].as_f64().unwrap_or(-1.0);
                    let e = item["end_sec"].as_f64().unwrap_or(-1.0);
                    if !s.is_finite() || !e.is_finite() || s < 0.0 || e <= s + 5.0 {
                        continue;
                    }
                    let start_clamped = s.clamp(0.0, (total_dur - 5.0).max(0.0));
                    let end_clamped = e.clamp(start_clamped + 5.0, total_dur);
                    let label = item["label"]
                        .as_str()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(String::from)
                        .unwrap_or_else(|| format!("AI Highlight {}", idx + 1));
                    let reason = item["reason"]
                        .as_str()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(String::from)
                        .unwrap_or_else(|| "High-retention standalone moment.".into());
                    let has_peak = audio_peaks
                        .iter()
                        .any(|p| p.time_sec >= start_clamped && p.time_sec <= end_clamped);
                    let base_score = item["score"].as_u64().map(|v| v.clamp(50, 99) as u8).unwrap_or(85);
                    let boosted_score = if has_peak {
                        base_score.saturating_add(3).min(99)
                    } else {
                        base_score
                    };
                    llm_candidates.push(ClipPreset {
                        id: format!("ai-clip-{}-{}", chunk_idx + 1, idx + 1),
                        label: label.clone(),
                        start_sec: (start_clamped * 10.0).round() / 10.0,
                        end_sec: (end_clamped * 10.0).round() / 10.0,
                        reason,
                        score: Some(boosted_score),
                        hook_banner_text: Some(label),
                        ..ClipPreset::default()
                    });
                }
            }
        }
    }

    if !llm_candidates.is_empty() {
        llm_candidates.sort_by_key(|a| std::cmp::Reverse(a.score));
        let mut deduped: Vec<ClipPreset> = Vec::new();
        for mut clip in llm_candidates {
            if deduped.iter().any(|existing| clips_overlap_heavily(existing, &clip)) {
                continue;
            }
            clip.id = format!("ai-clip-{}", deduped.len() + 1);
            deduped.push(clip);
            if deduped.len() >= 6 {
                break;
            }
        }
        if !deduped.is_empty() {
            return Ok(deduped);
        }
    }

    // Smart offline fallback when no LLM API key is configured: score 25-45s cue windows by
    // hook density + speech cadence + vocal energy peaks across the full video.
    if !cues.is_empty() {
        let mut windows: Vec<(f64, f64, u8, String, bool)> = Vec::new();
        let hook_terms = [
            "?", "ternyata", "rahasia", "kenapa", "mengapa", "bahaya", "fakta", "jangan",
            "kesalahan", "caranya", "tips", "penting", "why", "secret", "mistake", "never",
            "actually", "truth", "how to",
        ];
        for i in 0..cues.len() {
            let start = cues[i].start_sec;
            let mut end = cues[i].end_sec;
            let mut combined = cues[i].text.clone();
            let mut j = i + 1;
            while j < cues.len() && (cues[j].end_sec - start) <= 44.0 {
                end = cues[j].end_sec;
                combined.push(' ');
                combined.push_str(&cues[j].text);
                j += 1;
            }
            let span = end - start;
            if span < 15.0 {
                continue;
            }
            let lower = combined.to_ascii_lowercase();
            let hits = hook_terms.iter().filter(|t| lower.contains(**t)).count();
            let word_rate = combined.split_whitespace().count() as f64 / span.max(1.0);
            let peak_hit = audio_peaks
                .iter()
                .any(|p| p.time_sec >= start && p.time_sec <= end);
            let peak_bonus = if peak_hit { 9.0 } else { 0.0 };
            let score = (66.0 + (hits as f64 * 6.0) + (word_rate * 4.0).min(12.0) + peak_bonus)
                .round()
                .clamp(65.0, 96.0) as u8;
            let preview: String = cues[i].text.chars().take(46).collect();
            windows.push((start, end.min(total_dur), score, preview, peak_hit));
        }
        windows.sort_by_key(|a| std::cmp::Reverse(a.2));
        let mut picked: Vec<ClipPreset> = Vec::new();
        for (start, end, score, preview, peak_hit) in windows {
            let cand = ClipPreset {
                id: format!("transcript-clip-{}", picked.len() + 1),
                label: format!("Clip {}: {preview}", picked.len() + 1),
                start_sec: (start * 10.0).round() / 10.0,
                end_sec: (end * 10.0).round() / 10.0,
                reason: if peak_hit {
                    "Selected from high-energy vocal peak + transcript hook density.".into()
                } else {
                    "Selected from transcript hook density & complete sentence boundaries.".into()
                },
                score: Some(score),
                ..ClipPreset::default()
            };
            if picked.iter().any(|p| clips_overlap_heavily(p, &cand)) {
                continue;
            }
            picked.push(cand);
            if picked.len() >= 5 {
                break;
            }
        }
        if !picked.is_empty() {
            return Ok(picked);
        }
    }

    // Pure audio-peak fallback when video has no transcript yet (e.g. gaming/reaction highlights).
    if !audio_peaks.is_empty() {
        let mut picked = Vec::new();
        for (idx, peak) in audio_peaks.iter().take(4).enumerate() {
            let s = (peak.time_sec - 8.0).max(0.0);
            let e = (s + 35.0).min(total_dur);
            if e - s < 8.0 {
                continue;
            }
            let cand = ClipPreset {
                id: format!("audio-peak-{}", idx + 1),
                label: format!("Audio Highlight #{} ({})", idx + 1, format_youtube_timestamp(peak.time_sec)),
                start_sec: (s * 10.0).round() / 10.0,
                end_sec: (e * 10.0).round() / 10.0,
                reason: format!("Strong audio energy peak ({:.1} dB) detected around {}.", peak.rms_db, format_youtube_timestamp(peak.time_sec)),
                score: Some(80),
                ..ClipPreset::default()
            };
            if picked.iter().any(|p| clips_overlap_heavily(p, &cand)) {
                continue;
            }
            picked.push(cand);
        }
        if !picked.is_empty() {
            return Ok(picked);
        }
    }

    Ok(suggest_clips(&project.chapters, total_dur))
}

/// Sanitizes Highlight Montage segments cleanly within `[0..total_dur]` enforcing sane durations.
pub fn sanitize_montage_segments(
    raw: &[MontageSegment],
    total_dur: f64,
) -> Vec<MontageSegment> {
    let max_d = total_dur.max(5.0);
    let mut out = Vec::new();
    let mut cum_dur = 0.0_f64;
    for seg in raw {
        if !seg.start_sec.is_finite() || !seg.end_sec.is_finite() {
            continue;
        }
        let s = (seg.start_sec.clamp(0.0, (max_d - 2.5).max(0.0)) * 10.0).round() / 10.0;
        let e = (seg.end_sec.clamp(s + 2.5, max_d) * 10.0).round() / 10.0;
        let dur = e - s;
        if dur < 2.4 {
            continue;
        }
        if cum_dur + dur > 88.0 && out.len() >= 2 {
            break;
        }
        out.push(MontageSegment {
            start_sec: s,
            end_sec: e,
            role: if seg.role.trim().is_empty() {
                format!("Scene {}", out.len() + 1)
            } else {
                seg.role.trim().to_string()
            },
            note: seg.note.trim().to_string(),
        });
        cum_dur += dur;
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// Deterministic offline Highlight Montage builder selecting 3-5 varied moments (Hook -> Core -> Climax).
pub fn suggest_montages_offline(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
) -> Vec<MontagePlan> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(12.0);
    let cues = crate::captions::parse_srt(srt_content);
    let mut plans = Vec::new();

    // Plan 1: Hook -> Core -> Climax across audio peaks or chapters/cues
    let mut story_segs: Vec<MontageSegment> = Vec::new();
    let anchor_points: Vec<(f64, String, String)> = if !cues.is_empty() {
        let mut pts = Vec::new();
        let n = cues.len();
        let picks = [0, n / 3, (n * 2) / 3, n.saturating_sub(2)];
        let roles = ["Hook", "Poin Inti", "Fakta Kunci", "Klimaks"];
        for (k, &idx) in picks.iter().enumerate() {
            if let Some(c) = cues.get(idx) {
                let s = c.start_sec.max(0.0);
                let e = (s + 9.5).min(total_dur);
                if e - s >= 3.0 {
                    pts.push((s, roles[k].to_string(), c.text.chars().take(55).collect()));
                }
            }
        }
        pts
    } else if project.chapters.len() >= 2 {
        project
            .chapters
            .iter()
            .take(4)
            .enumerate()
            .map(|(k, ch)| {
                let role = if k == 0 {
                    "Hook".to_string()
                } else {
                    format!("Bab {}", k + 1)
                };
                (ch.start_sec, role, ch.title.clone())
            })
            .collect()
    } else {
        vec![
            (0.0, "Hook".into(), "Pembuka cepat".into()),
            ((total_dur * 0.35).min(total_dur - 4.0), "Inti".into(), "Bagian tengah".into()),
            ((total_dur * 0.72).min(total_dur - 4.0), "Klimaks".into(), "Poin utama".into()),
        ]
    };

    for (s, role, note) in anchor_points {
        let s_clamped = s.clamp(0.0, (total_dur - 3.5).max(0.0));
        let e_clamped = (s_clamped + 10.0).min(total_dur);
        if story_segs
            .iter()
            .any(|ex| (ex.start_sec - s_clamped).abs() < 4.0)
        {
            continue;
        }
        story_segs.push(MontageSegment {
            start_sec: (s_clamped * 10.0).round() / 10.0,
            end_sec: (e_clamped * 10.0).round() / 10.0,
            role,
            note,
        });
    }
    let clean_story = sanitize_montage_segments(&story_segs, total_dur);
    if clean_story.len() >= 2 {
        plans.push(MontagePlan {
            id: "montage-story".into(),
            label: "Montage 1: Hook, Inti & Klimaks".into(),
            reason: "Menggabungkan pembuka menarik, poin tengah, dan klimaks akhir ke 1 video pendek.".into(),
            score: Some(89),
            transition: "cut".into(),
            segments: clean_story,
        });
    }

    // Plan 2: Peak-first fast montage (if >= 2 spaced audio peaks exist)
    if audio_peaks.len() >= 2 {
        let mut peak_segs = Vec::new();
        for (i, pk) in audio_peaks.iter().take(4).enumerate() {
            let s = (pk.time_sec - 3.5).max(0.0);
            let e = (s + 9.0).min(total_dur);
            if e - s < 3.0
                || peak_segs
                    .iter()
                    .any(|ex: &MontageSegment| (ex.start_sec - s).abs() < 4.0)
            {
                continue;
            }
            peak_segs.push(MontageSegment {
                start_sec: (s * 10.0).round() / 10.0,
                end_sec: (e * 10.0).round() / 10.0,
                role: if i == 0 {
                    "Hook Energi".into()
                } else {
                    format!("Puncak #{}", i + 1)
                },
                note: format!("Energi vokal {:.1} dB ({})", pk.rms_db, format_youtube_timestamp(pk.time_sec)),
            });
        }
        let clean_peaks = sanitize_montage_segments(&peak_segs, total_dur);
        if clean_peaks.len() >= 2 {
            plans.push(MontagePlan {
                id: "montage-peaks".into(),
                label: "Montage 2: Kompilasi Puncak Audio".into(),
                reason: "Menjahit momen intonasi tertinggi secara berurutan dengan transisi cepat.".into(),
                score: Some(86),
                transition: "crossfade".into(),
                segments: clean_peaks,
            });
        }
    }

    plans
}

/// Uses AI (+ full-timeline `.SRT` & audio peaks) to propose 2-3 cohesive multi-scene Highlight
/// Montages (`Hook -> Inti -> Klimaks -> Penutup`), falling back cleanly offline if unconfigured.
pub async fn detect_ai_highlight_montages(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
    cfg: &AppConfig,
) -> Result<Vec<MontagePlan>> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(12.0);
    let sampled_srt = build_sampled_srt_for_llm(srt_content, 13_000);
    if sampled_srt.trim().is_empty() && project.chapters.len() < 2 {
        return Ok(suggest_montages_offline(project, srt_content, audio_peaks));
    }

    let lang_hint = if cfg.ui_language.eq_ignore_ascii_case("en") {
        "Write montage labels, reasons, roles, and notes in crisp English."
    } else {
        "Tulis label, alasan, peran scene, dan catatan dalam Bahasa Indonesia singkat tanpa em dash."
    };
    let peaks_hint = if audio_peaks.is_empty() {
        String::new()
    } else {
        let stamps: Vec<String> = audio_peaks
            .iter()
            .take(10)
            .map(|p| format!("{:.1}s ({:.1} dB)", p.time_sec, p.rms_db))
            .collect();
        format!("\nAudio energy peaks: {}\n", stamps.join(", "))
    };
    let source_text = if !sampled_srt.trim().is_empty() {
        sampled_srt
    } else {
        project
            .chapters
            .iter()
            .map(|c| format!("[{:.1}s-{:.1}s] {}", c.start_sec, c.end_sec, c.title))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let prompt = format!(
        "You are an expert short-form Highlight Montage editor (YouTube Shorts, TikTok, Reels).\n\
         Video title: {}\nTotal duration: {:.1}s.\n{lang_hint}{peaks_hint}\n\
         Timeline context:\n{source_text}\n\n\
         Design 2 or 3 distinct Highlight Montage compilations.\n\
         Each montage MUST stitch 3 to 5 non-contiguous scenes (each scene 4 to 16 seconds long, total 25 to 58 seconds, within 0..{:.1}s) \
         that flow together as a cohesive story (Hook -> Core Point -> Climax -> Closing).\n\
         Return STRICT JSON ONLY:\n\
         {{\"montages\": [{{\"label\": \"Short montage title\", \"reason\": \"Why this arc retains viewers\", \"score\": 94, \"transition\": \"cut\", \"segments\": [{{\"start_sec\": 42.0, \"end_sec\": 51.0, \"role\": \"Hook\", \"note\": \"Strong opening question\"}}]}}]}}",
        project.name, total_dur, total_dur
    );

    if let Ok(raw) = call_configured_llm(cfg, &prompt, true).await {
        let json_str = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
            if let Some(arr) = val["montages"].as_array() {
                let mut out = Vec::new();
                for (m_idx, item) in arr.iter().enumerate().take(4) {
                    let Some(segs_arr) = item["segments"].as_array() else {
                        continue;
                    };
                    let mut raw_segs = Vec::new();
                    for seg in segs_arr {
                        let s = seg["start_sec"].as_f64().unwrap_or(-1.0);
                        let e = seg["end_sec"].as_f64().unwrap_or(-1.0);
                        if s >= 0.0 && e > s + 2.0 {
                            raw_segs.push(MontageSegment {
                                start_sec: s,
                                end_sec: e,
                                role: seg["role"].as_str().unwrap_or("").to_string(),
                                note: seg["note"].as_str().unwrap_or("").to_string(),
                            });
                        }
                    }
                    let clean_segs = sanitize_montage_segments(&raw_segs, total_dur);
                    if clean_segs.len() < 2 {
                        continue;
                    }
                    let trans = match item["transition"].as_str().unwrap_or("cut").trim() {
                        "crossfade" => "crossfade".to_string(),
                        _ => "cut".to_string(),
                    };
                    out.push(MontagePlan {
                        id: format!("ai-montage-{}", out.len() + 1),
                        label: item["label"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .unwrap_or_else(|| format!("AI Highlight Montage #{}", m_idx + 1)),
                        reason: item["reason"]
                            .as_str()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .unwrap_or_else(|| "Kompilasi adegan terbaik otomatis dari AI.".into()),
                        score: item["score"].as_u64().map(|v| v.clamp(60, 99) as u8),
                        transition: trans,
                        segments: clean_segs,
                    });
                }
                if !out.is_empty() {
                    return Ok(out);
                }
            }
        }
    }

    Ok(suggest_montages_offline(project, srt_content, audio_peaks))
}

/// Formats a timestamped `[MM:SS] text` digest of the full `.SRT` transcript within `max_chars`
/// so AI chaptering and SEO prompts see beginning, middle, and ending rather than truncating early.
pub fn build_sampled_srt_for_llm(srt_content: &str, max_chars: usize) -> String {
    let cues = crate::captions::parse_srt(srt_content);
    if cues.is_empty() || max_chars == 0 {
        return String::new();
    }

    let formatted: Vec<String> = cues
        .iter()
        .filter_map(|c| {
            let clean = c.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if clean.is_empty() {
                None
            } else {
                Some(format!(
                    "[{}] {}",
                    format_youtube_timestamp(c.start_sec),
                    clean
                ))
            }
        })
        .collect();

    if formatted.is_empty() {
        return String::new();
    }

    let full = formatted.join("\n");
    if full.len() <= max_chars {
        return full;
    }

    let n = formatted.len();
    let tail_start = n.saturating_sub(2);
    let mut tail_lines: Vec<&str> = Vec::new();
    let mut tail_bytes = 0usize;
    for line in &formatted[tail_start..] {
        let extra = if tail_lines.is_empty() { 0 } else { 1 };
        if tail_bytes + extra + line.len() <= max_chars / 2 {
            tail_bytes += extra + line.len();
            tail_lines.push(line.as_str());
        }
    }

    let head_budget = if tail_lines.is_empty() {
        max_chars
    } else {
        max_chars.saturating_sub(tail_bytes + 1)
    };

    let head_limit = tail_start;
    let avg_line_len = (full.len() / n).max(24);
    let est_slots = (head_budget / avg_line_len).max(2).min(head_limit);
    let mut picked_indices: Vec<usize> = Vec::new();
    if head_limit > 0 {
        picked_indices.push(0);
    }
    if est_slots > 1 && head_limit > 1 {
        for slot in 1..est_slots {
            let idx = (slot * head_limit) / est_slots;
            if idx < head_limit && !picked_indices.contains(&idx) {
                picked_indices.push(idx);
            }
        }
    }
    picked_indices.sort_unstable();

    let mut out = String::new();
    for idx in picked_indices {
        let line = &formatted[idx];
        let needed = if out.is_empty() {
            line.len()
        } else {
            line.len() + 1
        };
        if out.len() + needed > head_budget {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    for line in tail_lines {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

fn clean_offline_chapter_title(raw: &str, fallback_title: &str) -> String {
    let first_clause = raw
        .split(['.', '?', '!', '\n', ';'])
        .next()
        .unwrap_or(raw)
        .replace(" — ", ", ")
        .replace('—', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = first_clause
        .trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
        .to_string();
    if trimmed.chars().count() < 4 {
        return fallback_title.to_string();
    }
    if trimmed.chars().count() <= 48 {
        trimmed
    } else {
        truncate_on_word_boundary(&trimmed, 48)
            .trim_end_matches("...")
            .trim()
            .to_string()
    }
}

/// Generates YouTube-compliant chapter markers offline from timed `.SRT` cues when no LLM is available.
pub fn detect_chapters_from_srt_offline(
    srt_content: &str,
    total_dur: f64,
    is_en: bool,
) -> Vec<ChapterMarker> {
    let cues = crate::captions::parse_srt(srt_content);
    if cues.is_empty() || total_dur < 35.0 {
        return Vec::new();
    }
    let effective_total = total_dur.max(cues.last().map(|c| c.end_sec).unwrap_or(0.0));
    let target = ((effective_total / 55.0).round() as usize)
        .clamp(3, 8)
        .min(cues.len());
    if target < 2 {
        return Vec::new();
    }

    let mut anchors: Vec<usize> = vec![0];
    let mut last_start = 0.0_f64;

    for k in 1..target {
        let target_sec = effective_total * (k as f64 / target as f64);
        if let Some((idx, cue)) = cues.iter().enumerate().skip(1).find(|(idx, c)| {
            *idx > *anchors.last().unwrap_or(&0)
                && c.start_sec >= target_sec.max(last_start + 15.0)
                && c.start_sec <= effective_total - 10.0
        }) {
            anchors.push(idx);
            last_start = cue.start_sec;
        }
    }

    if anchors.len() < 2 {
        return Vec::new();
    }

    let mut chapters = Vec::with_capacity(anchors.len());
    for (i, &cue_idx) in anchors.iter().enumerate() {
        let next_idx = anchors.get(i + 1).copied().unwrap_or(cues.len());
        let start_sec = if i == 0 {
            0.0
        } else {
            cues[cue_idx].start_sec
        };
        let end_sec = if i + 1 < anchors.len() {
            cues[next_idx].start_sec
        } else {
            effective_total
        };
        let excerpt = cues[cue_idx..next_idx]
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        let fallback = if i == 0 {
            if is_en {
                "Introduction"
            } else {
                "Pembukaan"
            }
        } else if is_en {
            "Key Discussion"
        } else {
            "Pembahasan Utama"
        };
        let title = if i == 0 {
            let candidate = clean_offline_chapter_title(&cues[cue_idx].text, fallback);
            if candidate.split_whitespace().count() >= 2 {
                candidate
            } else {
                fallback.to_string()
            }
        } else {
            clean_offline_chapter_title(&cues[cue_idx].text, fallback)
        };

        chapters.push(ChapterMarker {
            index: i + 1,
            start_sec,
            end_sec,
            title,
            narration_excerpt: if excerpt.is_empty() {
                None
            } else {
                Some(truncate_on_word_boundary(&excerpt, 240))
            },
        });
    }

    chapters
}

fn sanitize_chapters(raw_items: &[serde_json::Value], total_dur: f64) -> Vec<ChapterMarker> {
    let mut pairs: Vec<(f64, String)> = Vec::new();
    for item in raw_items {
        let Some(start) = item["start_sec"].as_f64() else {
            continue;
        };
        if !start.is_finite() || start < 0.0 || start >= total_dur {
            continue;
        }
        let raw_title = item["title"]
            .as_str()
            .unwrap_or("")
            .trim()
            .replace(" — ", ", ")
            .replace('—', "-")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if raw_title.is_empty() {
            continue;
        }
        let clean_title = if raw_title.chars().count() > 68 {
            truncate_on_word_boundary(&raw_title, 68)
                .trim_end_matches("...")
                .trim()
                .to_string()
        } else {
            raw_title
        };
        if !clean_title.is_empty() {
            pairs.push((start, clean_title));
        }
    }

    if pairs.is_empty() {
        return Vec::new();
    }

    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    pairs[0].0 = 0.0;

    let mut filtered: Vec<(f64, String)> = Vec::new();
    for (idx, (start, title)) in pairs.into_iter().enumerate() {
        if idx == 0 {
            filtered.push((0.0, title));
        } else if let Some(prev) = filtered.last() {
            if start - prev.0 >= 10.0 {
                filtered.push((start, title));
            }
        }
    }

    let len = filtered.len();
    let mut out = Vec::with_capacity(len);
    for (i, (start, title)) in filtered.iter().enumerate() {
        let end = filtered
            .get(i + 1)
            .map(|(s, _)| *s)
            .unwrap_or(total_dur)
            .max(*start + 1.0);
        out.push(ChapterMarker {
            index: i + 1,
            start_sec: *start,
            end_sec: end,
            title: title.clone(),
            narration_excerpt: None,
        });
    }
    out
}

fn populate_chapter_excerpts(chapters: &mut [ChapterMarker], srt_content: &str) {
    let cues = crate::captions::parse_srt(srt_content);
    if cues.is_empty() {
        return;
    }
    for ch in chapters.iter_mut() {
        let text = cues
            .iter()
            .filter(|c| c.start_sec >= ch.start_sec && c.start_sec < ch.end_sec)
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !clean.is_empty() {
            ch.narration_excerpt = Some(truncate_on_word_boundary(&clean, 240));
        }
    }
}

/// Detects meaningful timestamped YouTube chapters from `.SRT` using configured LLM,
/// falling back cleanly to structured offline SRT segmentation if LLM is unconfigured/fails.
pub async fn detect_chapters_from_srt(
    project: &ProjectImport,
    srt_content: &str,
    cfg: &AppConfig,
) -> Result<Vec<ChapterMarker>> {
    let cues = crate::captions::parse_srt(srt_content);
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| cues.last().map(|c| c.end_sec))
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0);
    let is_en = cfg.default_language.eq_ignore_ascii_case("en")
        || cfg.ui_language.eq_ignore_ascii_case("en");
    let sampled = build_sampled_srt_for_llm(srt_content, 12_000);
    if sampled.is_empty() || total_dur < 35.0 {
        return Ok(project.chapters.clone());
    }

    let lang_hint = if is_en {
        "Write chapter titles in concise, natural English (2-6 words each, never use em-dash '—')."
    } else {
        "Tulis judul bab dalam Bahasa Indonesia alami singkat (2-6 kata, jangan pernah pakai tanda em-dash '—')."
    };
    let prompt = format!(
        "You are an expert YouTube video editor creating clickable YouTube chapters.\n\
         Video topic: {}\n\
         Total duration: {:.1} seconds.\n\
         {lang_hint}\n\
         Timestamped transcript:\n{sampled}\n\n\
         Segment the entire video into 3 to 8 clear topic chapters covering 00:00 through the conclusion.\n\
         Rules: first chapter MUST start at start_sec: 0, timestamps must increase monotonically, and each chapter must be at least 15 seconds apart.\n\
         Return STRICT JSON ONLY:\n\
         {{\"chapters\": [{{\"start_sec\": 0, \"title\": \"Opening Hook\"}}]}}",
        project.name, total_dur
    );

    if let Ok(raw) = call_configured_llm(cfg, &prompt, true).await {
        let cleaned = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(cleaned) {
            if let Some(arr) = val["chapters"].as_array() {
                let mut chapters = sanitize_chapters(arr, total_dur);
                if chapters.len() >= 2 {
                    populate_chapter_excerpts(&mut chapters, srt_content);
                    return Ok(chapters);
                }
            }
        }
    }

    let offline = detect_chapters_from_srt_offline(srt_content, total_dur, is_en);
    if offline.len() >= 2 {
        Ok(offline)
    } else {
        Ok(project.chapters.clone())
    }
}

/// Optional LLM packaging enhancer (Gemini / OpenAI / OpenAI-Compatible / Anthropic).
pub async fn enhance_seo_with_llm(
    project: &ProjectImport,
    base: &SeoPackage,
    cfg: &AppConfig,
) -> Result<SeoPackage> {
    let style_block = if cfg.brand_ai_instructions.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\nBrand tone instructions: {}\n",
            cfg.brand_ai_instructions.trim()
        )
    };

    let cues = crate::captions::parse_srt(&base.srt_subtitles);
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| cues.last().map(|c| c.end_sec))
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0);
    let is_en = cfg.default_language.eq_ignore_ascii_case("en")
        || cfg.ui_language.eq_ignore_ascii_case("en");
    let sampled_srt = build_sampled_srt_for_llm(&base.srt_subtitles, 12_000);
    let transcript_block = if !sampled_srt.is_empty() {
        format!("Timestamped transcript:\n{sampled_srt}")
    } else {
        format!(
            "Narration excerpt: {}",
            project.narration_text.chars().take(6000).collect::<String>()
        )
    };

    let needs_chapters = project.chapters.len() <= 1 && !sampled_srt.is_empty() && total_dur >= 35.0;
    let chapters_instruction = if needs_chapters {
        format!(
            "Existing chapters only contain a single placeholder. Derive 3 to 8 accurate YouTube chapters across the full {:.0}s timeline from the [MM:SS] transcript above, put them in JSON `chapters`: [{{\"start_sec\": 0, \"title\": \"...\"}}], AND list those exact `MM:SS Title` lines inside `youtube_description`.",
            total_dur
        )
    } else {
        format!(
            "Existing chapters:\n{}\nPreserve these exact chapter timestamps in `youtube_description`.",
            build_chapters_block(&project.chapters)
        )
    };
    let lang_rule = if is_en {
        "Write all titles, descriptions, tags, captions, and Threads copy in natural English (never use em-dash '—')."
    } else {
        "Tulis semua judul, deskripsi, tag, caption, dan Threads dalam Bahasa Indonesia alami (jangan pernah pakai em-dash '—')."
    };

    let prompt = format!(
        "You are an expert YouTube & short-form content strategist.\n\
        Topic: {}\n\
        Total duration: {:.1} seconds.\n\
        {lang_rule}\n\
        {transcript_block}\n\
        {chapters_instruction}{style_block}\n\
        Return ONLY valid JSON (never use em-dash '—') with keys:\n\
        - primary_title (string, 42-62 chars, high curiosity without clickbait)\n\
        - alt_titles (array of 3 strings)\n\
        - chapters (optional array of {{\"start_sec\": number, \"title\": string}} starting at 0)\n\
        - youtube_description (string summarizing video value + full timestamped chapters list + hashtags)\n\
        - youtube_tags (array of 12-18 relevant search tags, total <= 480 chars)\n\
        - instagram_caption (string <= 1500 chars with 4-5 niche hashtags)\n\
        - tiktok_caption (string <= 300 chars with strong SEO hook + 4 hashtags)\n\
        - facebook_caption (string with discussion question)\n\
        - threads_post (string <= 480 chars conversational insight + 1 open question, no em-dash)",
        project.name,
        total_dur,
    );

    let raw_text = call_configured_llm(cfg, &prompt, true).await?;
    let cleaned = extract_json_object(&raw_text);
    let parsed: serde_json::Value = serde_json::from_str(cleaned)?;

    let sanitize = |s: &str| s.trim().replace(" — ", ", ").replace('—', ", ");

    let mut out = base.clone();
    let mut final_chapters = project.chapters.clone();
    if needs_chapters {
        let mut parsed_chaps = parsed["chapters"]
            .as_array()
            .map(|arr| sanitize_chapters(arr, total_dur))
            .unwrap_or_default();
        if parsed_chaps.len() >= 2 {
            populate_chapter_excerpts(&mut parsed_chaps, &base.srt_subtitles);
            final_chapters = parsed_chaps;
        } else {
            let offline = detect_chapters_from_srt_offline(&base.srt_subtitles, total_dur, is_en);
            if offline.len() >= 2 {
                final_chapters = offline;
            }
        }
    }
    out.chapters = if final_chapters.is_empty() {
        None
    } else {
        Some(final_chapters.clone())
    };

    if let Some(t) = parsed["primary_title"].as_str() {
        out.primary_title = sanitize(t);
    }
    let mut titles = vec![out.primary_title.clone()];
    if let Some(arr) = parsed["alt_titles"].as_array() {
        for v in arr {
            if let Some(s) = v.as_str() {
                let clean = sanitize(s);
                if !clean.is_empty() && !titles.iter().any(|x| x == &clean) {
                    titles.push(clean);
                }
            }
        }
    }
    out.title_variants = titles.iter().map(|t| score_title(t)).collect();
    out.title_variants.sort_by_key(|t| std::cmp::Reverse(t.score));

    if let Some(d) = parsed["youtube_description"].as_str() {
        let mut desc = sanitize(d);
        if final_chapters.len() >= 2 && !desc.contains("00:00") {
            let header = if is_en { "Chapters:" } else { "Daftar Bab:" };
            desc.push_str(&format!("\n\n{header}\n{}", build_chapters_block(&final_chapters)));
        }
        let footer = cfg.brand_youtube_footer.trim();
        if !footer.is_empty() && !desc.contains(footer) {
            desc.push_str("\n\n");
            desc.push_str(footer);
        }
        out.youtube_description = desc;
    }
    if let Some(arr) = parsed["youtube_tags"].as_array() {
        let mut tags: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        for raw_tag in cfg.brand_default_tags.split(',') {
            let tag = raw_tag.trim();
            if !tag.is_empty() {
                tags.push(tag.to_string());
            }
        }
        if !tags.is_empty() {
            out.youtube_tags = trim_youtube_tags(tags);
            out.youtube_tags_char_count = youtube_tags_char_count(&out.youtube_tags);
        }
    }
    if let Some(c) = parsed["instagram_caption"].as_str() {
        out.instagram_caption = sanitize(c);
    }
    if let Some(c) = parsed["tiktok_caption"].as_str() {
        out.tiktok_caption = sanitize(c);
    }
    if let Some(c) = parsed["facebook_caption"].as_str() {
        out.facebook_caption = sanitize(c);
    }
    if let Some(c) = parsed["threads_post"].as_str() {
        out.threads_post = sanitize(c).chars().take(500).collect();
    }

    Ok(out)
}
