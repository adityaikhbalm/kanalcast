use super::ai_analysis::resolve_content_is_english;
use super::llm::{call_configured_llm, extract_json_object};
use super::packaging::{format_youtube_timestamp, truncate_on_word_boundary};
use super::utterances::{
    build_utterances_from_transcript, complete_utterance_boundaries, format_utterances_for_llm,
    parse_utterance_id_val, refine_segment_with_pauses, round_centi, snap_sec_range_to_utterances,
    summarize_utterance_span, TranscriptUtterance,
};
use crate::config::AppConfig;
use crate::error::Result;
use crate::models::{
    AudioPeak, ExcludedMontageHint, ExcludedRange, MontagePlan, MontageSegment, ProjectImport,
    WordTimestamp,
};

fn segments_overlap_heavily(existing: &[MontageSegment], cand_s: f64, cand_e: f64) -> bool {
    let cand_dur = (cand_e - cand_s).max(0.1);
    existing.iter().any(|seg| {
        let ov_s = seg.start_sec.max(cand_s);
        let ov_e = seg.end_sec.min(cand_e);
        if ov_e <= ov_s {
            return false;
        }
        let ov = ov_e - ov_s;
        let min_d = (seg.end_sec - seg.start_sec).min(cand_dur).max(0.1);
        ov / min_d > 0.65
    })
}

/// Sanitizes Highlight Montage segments within `[0..total_dur]` at 0.01s precision,
/// dropping micro-clips and heavily overlapping duplicate segments.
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
        let s = round_centi(seg.start_sec.clamp(0.0, (max_d - 2.5).max(0.0)));
        let e = round_centi(seg.end_sec.clamp(s + 2.5, max_d));
        let dur = e - s;
        if dur < 2.4 || segments_overlap_heavily(&out, s, e) {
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


pub(crate) fn resolve_llm_montages_json(
    val: &serde_json::Value,
    utterances: &[TranscriptUtterance],
    silence_spans: &[(f64, f64)],
    total_dur: f64,
) -> Vec<MontagePlan> {
    let Some(arr) = val["montages"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (m_idx, item) in arr.iter().enumerate().take(4) {
        let Some(segs_arr) = item["segments"].as_array() else {
            continue;
        };
        let mut raw_segs = Vec::new();
        for seg in segs_arr {
            let resolved_bounds = if !utterances.is_empty() {
                let by_id = parse_utterance_id_val(&seg["start_id"]).map(|sid| {
                    let eid = parse_utterance_id_val(&seg["end_id"]).unwrap_or(sid);
                    (sid.saturating_sub(1), eid.saturating_sub(1))
                });
                let by_span = by_id.or_else(|| {
                    let s = seg["start_sec"].as_f64()?;
                    let e = seg["end_sec"].as_f64()?;
                    snap_sec_range_to_utterances(utterances, s, e)
                });
                by_span.map(|(si, ei)| {
                    let (csi, cei) = complete_utterance_boundaries(utterances, si, ei);
                    refine_segment_with_pauses(utterances, csi, cei, silence_spans, total_dur)
                })
            } else {
                let s = seg["start_sec"].as_f64().unwrap_or(-1.0);
                let e = seg["end_sec"].as_f64().unwrap_or(-1.0);
                if s >= 0.0 && e > s + 2.0 {
                    Some((s, e))
                } else {
                    None
                }
            };

            let Some((s, e)) = resolved_bounds else {
                continue;
            };
            if e > s + 1.8 {
                raw_segs.push(MontageSegment {
                    start_sec: s,
                    end_sec: e,
                    role: seg["role"].as_str().unwrap_or("").to_string(),
                    note: seg["note"].as_str().unwrap_or("").to_string(),
                });
            }
        }
        let mut clean_segs = sanitize_montage_segments(&raw_segs, total_dur);
        // Merge nearly-adjacent chronological segments (< 1.0s gap) so we don't create
        // jarring micro-jump-cuts when two consecutive scenes are right next to each other.
        let mut merged_segs: Vec<MontageSegment> = Vec::with_capacity(clean_segs.len());
        for seg in clean_segs.drain(..) {
            if let Some(prev) = merged_segs.last_mut() {
                let gap = seg.start_sec - prev.end_sec;
                let combined_dur = seg.end_sec - prev.start_sec;
                if (-0.25..0.02).contains(&gap) && combined_dur <= 22.0 {
                    prev.end_sec = prev.end_sec.max(seg.end_sec);
                    if !seg.note.is_empty() && !prev.note.contains(&seg.note) {
                        if prev.note.is_empty() {
                            prev.note = seg.note;
                        } else {
                            prev.note = format!("{} -> {}", prev.note, seg.note);
                        }
                    }
                    continue;
                }
            }
            merged_segs.push(seg);
        }
        clean_segs = merged_segs;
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
    out
}

fn expand_utterance_window(
    utterances: &[TranscriptUtterance],
    anchor_idx: usize,
    target_min_sec: f64,
    target_max_sec: f64,
) -> (usize, usize) {
    let n = utterances.len();
    if n == 0 {
        return (0, 0);
    }
    let mut start_idx = anchor_idx.min(n - 1);
    let mut end_idx = start_idx;

    while end_idx + 1 < n {
        let cur_dur = utterances[end_idx].end_sec - utterances[start_idx].start_sec;
        let next_dur = utterances[end_idx + 1].end_sec - utterances[start_idx].start_sec;
        let should_complete = !utterances[end_idx].ends_sentence && next_dur <= target_max_sec + 2.5;
        if (cur_dur < target_min_sec && next_dur <= target_max_sec) || should_complete {
            end_idx += 1;
        } else {
            break;
        }
    }

    if start_idx > 0
        && utterances[end_idx].end_sec - utterances[start_idx].start_sec < 3.0
        && utterances[end_idx].end_sec - utterances[start_idx - 1].start_sec <= target_max_sec
    {
        start_idx -= 1;
    }

    complete_utterance_boundaries(utterances, start_idx, end_idx)
}

/// Returns `true` when two segments overlap heavily or start almost identically.
pub(crate) fn segment_overlaps_excluded_range(s: f64, e: f64, ex: &ExcludedRange) -> bool {
    if !s.is_finite() || !e.is_finite() || !ex.start_sec.is_finite() || !ex.end_sec.is_finite() {
        return false;
    }
    let ov_s = s.max(ex.start_sec);
    let ov_e = e.min(ex.end_sec);
    if ov_e <= ov_s {
        return false;
    }
    let ov = ov_e - ov_s;
    let min_len = (e - s).min(ex.end_sec - ex.start_sec).max(0.1);
    ov / min_len >= 0.40 || (s - ex.start_sec).abs() < 4.0
}

/// Checks whether a MontagePlan repeats an excluded montage title or substantially overlaps its scenes.
pub(crate) fn montage_plan_overlaps_excluded(
    plan: &MontagePlan,
    excluded: &[ExcludedMontageHint],
) -> bool {
    if excluded.is_empty() {
        return false;
    }
    let plan_dur: f64 = plan
        .segments
        .iter()
        .map(|seg| (seg.end_sec - seg.start_sec).max(0.0))
        .sum();
    let plan_label = plan.label.trim().to_ascii_lowercase();

    for ex in excluded {
        let ex_label = ex.label.trim().to_ascii_lowercase();
        if !ex_label.is_empty() && !plan_label.is_empty() && ex_label == plan_label {
            return true;
        }
        if ex.segments.is_empty() || plan.segments.is_empty() {
            continue;
        }
        let mut overlapped_sec = 0.0_f64;
        let mut matched_segs = 0usize;
        for seg in &plan.segments {
            let seg_dur = (seg.end_sec - seg.start_sec).max(0.0);
            let mut seg_ov = 0.0_f64;
            let mut matched = false;
            for r in &ex.segments {
                let ov = (seg.end_sec.min(r.end_sec) - seg.start_sec.max(r.start_sec)).max(0.0);
                seg_ov += ov;
                if segment_overlaps_excluded_range(seg.start_sec, seg.end_sec, r) {
                    matched = true;
                }
            }
            overlapped_sec += seg_ov.min(seg_dur);
            if matched {
                matched_segs += 1;
            }
        }
        if (plan_dur > 0.0 && overlapped_sec / plan_dur >= 0.45)
            || matched_segs * 2 >= plan.segments.len()
        {
            return true;
        }
    }
    false
}

fn montage_plan_to_hint(plan: &MontagePlan) -> ExcludedMontageHint {
    ExcludedMontageHint {
        label: plan.label.clone(),
        segments: plan
            .segments
            .iter()
            .map(|s| ExcludedRange {
                start_sec: s.start_sec,
                end_sec: s.end_sec,
                label: Some(s.role.clone()),
            })
            .collect(),
    }
}

/// Deterministic offline Highlight Montage builder aligned to complete utterance boundaries
/// and refined with optional acoustic pauses.
pub fn suggest_montages_offline_detailed(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
) -> Vec<MontagePlan> {
    suggest_montages_offline_with_exclusions(
        project,
        srt_content,
        words,
        audio_peaks,
        silence_spans,
        &[],
    )
}

const VARIATION_HOOK_TERMS: &[&str] = &[
    "?", "ternyata", "rahasia", "kenapa", "mengapa", "bahaya", "fakta", "jangan",
    "kesalahan", "caranya", "tips", "penting", "why", "secret", "mistake", "never",
    "actually", "truth", "how to",
];

fn unique_montage_label(base: &str, suffix: &str, excluded: &[ExcludedMontageHint]) -> String {
    let base_conflict = excluded
        .iter()
        .any(|ex| ex.label.trim().eq_ignore_ascii_case(base));
    if !base_conflict {
        return base.to_string();
    }
    let mut n = excluded.len() + 1;
    loop {
        let candidate = format!("Variasi Montage #{n}: {suffix}");
        if !excluded
            .iter()
            .any(|ex| ex.label.trim().eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
        n += 1;
    }
}

struct VariationTemplate<'a> {
    id: &'a str,
    base_label: &'a str,
    label_suffix: &'a str,
    reason: &'a str,
    score: u8,
    transition: &'a str,
    roles: &'a [&'a str],
}

fn pick_fresh_variation_plan(
    tmpl: &VariationTemplate<'_>,
    candidates: &[(f64, f64, u16, String)],
    excluded_segs: &[ExcludedRange],
    acc_excluded: &[ExcludedMontageHint],
    total_dur: f64,
) -> Option<MontagePlan> {
    let mut chosen: Vec<(f64, f64, String)> = Vec::new();
    for (s, e, _, summary) in candidates {
        if excluded_segs
            .iter()
            .any(|r| segment_overlaps_excluded_range(*s, *e, r))
        {
            continue;
        }
        let overlaps_chosen = chosen
            .iter()
            .any(|(cs, ce, _)| *s < *ce + 1.5 && *e + 1.5 > *cs);
        if overlaps_chosen {
            continue;
        }
        chosen.push((*s, *e, summary.clone()));
        if chosen.len() >= 4 {
            break;
        }
    }
    if chosen.len() < 2 {
        return None;
    }
    chosen.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let raw_segs: Vec<MontageSegment> = chosen
        .into_iter()
        .enumerate()
        .map(|(idx, (s, e, note))| MontageSegment {
            start_sec: s,
            end_sec: e,
            role: tmpl
                .roles
                .get(idx)
                .copied()
                .unwrap_or("Scene")
                .to_string(),
            note,
        })
        .collect();
    let clean = sanitize_montage_segments(&raw_segs, total_dur);
    if clean.len() < 2 {
        return None;
    }
    let plan = MontagePlan {
        id: tmpl.id.to_string(),
        label: unique_montage_label(tmpl.base_label, tmpl.label_suffix, acc_excluded),
        reason: tmpl.reason.to_string(),
        score: Some(tmpl.score),
        transition: tmpl.transition.to_string(),
        segments: clean,
    };
    if montage_plan_overlaps_excluded(&plan, acc_excluded) {
        None
    } else {
        Some(plan)
    }
}

/// Variation-aware deterministic offline Highlight Montage builder that avoids previously
/// generated or dismissed montage plans and segment ranges.
pub fn suggest_montages_offline_with_exclusions(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
    excluded_montages: &[ExcludedMontageHint],
) -> Vec<MontagePlan> {
    suggest_montages_offline_with_exclusions_localized(
        project,
        srt_content,
        words,
        audio_peaks,
        silence_spans,
        excluded_montages,
        false,
    )
}

/// Language-aware variation-aware offline Highlight Montage builder (`en = true` emits English labels/notes).
pub fn suggest_montages_offline_with_exclusions_localized(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
    excluded_montages: &[ExcludedMontageHint],
    en: bool,
) -> Vec<MontagePlan> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(12.0);
    let utterances = build_utterances_from_transcript(srt_content, words, total_dur);

    if !excluded_montages.is_empty() && utterances.len() >= 2 {
        let mut excluded_segs: Vec<ExcludedRange> = excluded_montages
            .iter()
            .flat_map(|m| m.segments.iter().cloned())
            .filter(|r| r.start_sec.is_finite() && r.end_sec.is_finite() && r.end_sec > r.start_sec)
            .collect();
        let mut acc_excluded = excluded_montages.to_vec();

        let mut candidates: Vec<(f64, f64, u16, String)> = Vec::new();
        for anchor in 0..utterances.len() {
            let (s_idx, e_idx) = expand_utterance_window(&utterances, anchor, 6.0, 13.0);
            let (s, e) =
                refine_segment_with_pauses(&utterances, s_idx, e_idx, silence_spans, total_dur);
            if e - s < 2.5 {
                continue;
            }
            if excluded_segs
                .iter()
                .any(|r| segment_overlaps_excluded_range(s, e, r))
            {
                continue;
            }
            let combined = utterances[s_idx..=e_idx]
                .iter()
                .map(|u| u.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let lower = combined.to_ascii_lowercase();
            let hook_hits = VARIATION_HOOK_TERMS
                .iter()
                .filter(|t| lower.contains(**t))
                .count() as u16;
            let word_density = ((combined.split_whitespace().count() as f64 / (e - s).max(1.0))
                * 5.0)
                .round()
                .clamp(0.0, 20.0) as u16;
            let peak_bonus = if audio_peaks
                .iter()
                .any(|pk| pk.time_sec >= s - 1.5 && pk.time_sec <= e + 1.5)
            {
                15
            } else {
                0
            };
            let score = 50 + hook_hits * 8 + word_density + peak_bonus;
            candidates.push((
                s,
                e,
                score,
                summarize_utterance_span(&utterances, s_idx, e_idx),
            ));
        }
        candidates.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        });

        let mut plans = Vec::new();
        let story_tmpl = if en {
            VariationTemplate {
                id: "montage-var-story",
                base_label: "Montage Variation: Alternate Arc",
                label_suffix: "Alternate Arc",
                reason: "Combines unused moments into a fresh Hook-to-Climax story arc.",
                score: 87,
                transition: "cut",
                roles: &["Hook", "Core Point", "Key Fact", "Climax"],
            }
        } else {
            VariationTemplate {
                id: "montage-var-story",
                base_label: "Variasi Montage: Alur Alternatif",
                label_suffix: "Alur Alternatif",
                reason: "Merangkai momen lain yang belum dipakai ke alur Hook hingga Klimaks.",
                score: 87,
                transition: "cut",
                roles: &["Hook", "Poin Inti", "Fakta Kunci", "Klimaks"],
            }
        };
        if let Some(plan1) = pick_fresh_variation_plan(
            &story_tmpl,
            &candidates,
            &excluded_segs,
            &acc_excluded,
            total_dur,
        ) {
            for seg in &plan1.segments {
                excluded_segs.push(ExcludedRange {
                    start_sec: seg.start_sec,
                    end_sec: seg.end_sec,
                    label: Some(seg.role.clone()),
                });
            }
            acc_excluded.push(montage_plan_to_hint(&plan1));
            plans.push(plan1);
        }

        let highlights_tmpl = if en {
            VariationTemplate {
                id: "montage-var-highlights",
                base_label: "Montage Variation: Other Highlights",
                label_suffix: "Other Highlights",
                reason: "Compiles distinct scene variations with smooth crossfade transitions.",
                score: 84,
                transition: "crossfade",
                roles: &["Hook", "Highlight", "Key Fact", "Outro"],
            }
        } else {
            VariationTemplate {
                id: "montage-var-highlights",
                base_label: "Variasi Montage: Momen & Hook Lain",
                label_suffix: "Momen & Hook Lain",
                reason: "Kompilasi variasi adegan berbeda dengan transisi crossfade halus.",
                score: 84,
                transition: "crossfade",
                roles: &["Hook", "Highlight", "Fakta Kunci", "Penutup"],
            }
        };
        if let Some(plan2) = pick_fresh_variation_plan(
            &highlights_tmpl,
            &candidates,
            &excluded_segs,
            &acc_excluded,
            total_dur,
        ) {
            plans.push(plan2);
        }
        return plans;
    }

    let mut plans = Vec::new();

    if utterances.len() >= 2 {
        let n = utterances.len();
        let picks = [0, n / 3, (n * 2) / 3, n.saturating_sub(2)];
        let roles = if en {
            ["Hook", "Core Point", "Key Fact", "Climax"]
        } else {
            ["Hook", "Poin Inti", "Fakta Kunci", "Klimaks"]
        };
        let mut story_segs = Vec::new();
        let mut prev_end = -1.0_f64;

        for (k, &anchor) in picks.iter().enumerate() {
            let (s_idx, e_idx) = expand_utterance_window(&utterances, anchor, 6.0, 12.0);
            let (s, e) =
                refine_segment_with_pauses(&utterances, s_idx, e_idx, silence_spans, total_dur);
            if s < prev_end + 1.0 || segments_overlap_heavily(&story_segs, s, e) || e - s < 2.5 {
                continue;
            }
            prev_end = e;
            story_segs.push(MontageSegment {
                start_sec: s,
                end_sec: e,
                role: roles[k].to_string(),
                note: summarize_utterance_span(&utterances, s_idx, e_idx),
            });
        }
        let clean_story = sanitize_montage_segments(&story_segs, total_dur);
        if clean_story.len() >= 2 {
            plans.push(MontagePlan {
                id: "montage-story".into(),
                label: if en {
                    "Montage 1: Hook, Core & Climax".into()
                } else {
                    "Montage 1: Hook, Inti & Klimaks".into()
                },
                reason: if en {
                    "Stitches opening hook, core insight, and climax cleanly along sentence boundaries.".into()
                } else {
                    "Menggabungkan kalimat pembuka, poin inti, dan klimaks tanpa memotong ucapan.".into()
                },
                score: Some(89),
                transition: "cut".into(),
                segments: clean_story,
            });
        }

        if audio_peaks.len() >= 2 {
            let mut peak_segs = Vec::new();
            for (i, pk) in audio_peaks.iter().take(4).enumerate() {
                let target_t = (pk.time_sec - 2.5).max(0.0);
                let Some((anchor, _)) = utterances.iter().enumerate().min_by(|(_, a), (_, b)| {
                    (a.start_sec - target_t)
                        .abs()
                        .partial_cmp(&(b.start_sec - target_t).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                }) else {
                    continue;
                };
                let (s_idx, e_idx) = expand_utterance_window(&utterances, anchor, 6.0, 11.5);
                let (s, e) =
                    refine_segment_with_pauses(&utterances, s_idx, e_idx, silence_spans, total_dur);
                if segments_overlap_heavily(&peak_segs, s, e)
                    || peak_segs
                        .iter()
                        .any(|ex: &MontageSegment| (ex.start_sec - s).abs() < 4.0)
                    || e - s < 2.5
                {
                    continue;
                }
                peak_segs.push(MontageSegment {
                    start_sec: s,
                    end_sec: e,
                    role: if i == 0 {
                        if en { "Energy Hook".into() } else { "Hook Energi".into() }
                    } else if en {
                        format!("Peak #{}", i + 1)
                    } else {
                        format!("Puncak #{}", i + 1)
                    },
                    note: format!(
                        "{} {:.1} dB ({}): {}",
                        if en { "Vocal energy" } else { "Energi vokal" },
                        pk.rms_db,
                        format_youtube_timestamp(pk.time_sec),
                        utterances[s_idx].text.chars().take(48).collect::<String>()
                    ),
                });
            }
            let clean_peaks = sanitize_montage_segments(&peak_segs, total_dur);
            if clean_peaks.len() >= 2 {
                plans.push(MontagePlan {
                    id: "montage-peaks".into(),
                    label: if en {
                        "Montage 2: Audio Peak Compilation".into()
                    } else {
                        "Montage 2: Kompilasi Puncak Audio".into()
                    },
                    reason: if en {
                        "Combines highest vocal energy moments aligned to sentence breaks and pauses.".into()
                    } else {
                        "Menjahit momen intonasi tertinggi tepat pada batas kalimat dan jeda napas.".into()
                    },
                    score: Some(86),
                    transition: "crossfade".into(),
                    segments: clean_peaks,
                });
            }
        }
        if !plans.is_empty() {
            return plans;
        }
    }

    // Chapter or duration-based fallback when no transcript exists.
    let anchor_points: Vec<(f64, String, String)> = if project.chapters.len() >= 2 {
        project
            .chapters
            .iter()
            .take(4)
            .enumerate()
            .map(|(k, ch)| {
                let role = if k == 0 {
                    "Hook".to_string()
                } else if en {
                    format!("Chapter {}", k + 1)
                } else {
                    format!("Bab {}", k + 1)
                };
                (ch.start_sec, role, ch.title.clone())
            })
            .collect()
    } else if en {
        vec![
            (0.0, "Hook".into(), "Fast opener".into()),
            (
                (total_dur * 0.35).min(total_dur - 4.0),
                "Core".into(),
                "Middle section".into(),
            ),
            (
                (total_dur * 0.72).min(total_dur - 4.0),
                "Climax".into(),
                "Key takeaway".into(),
            ),
        ]
    } else {
        vec![
            (0.0, "Hook".into(), "Pembuka cepat".into()),
            (
                (total_dur * 0.35).min(total_dur - 4.0),
                "Inti".into(),
                "Bagian tengah".into(),
            ),
            (
                (total_dur * 0.72).min(total_dur - 4.0),
                "Klimaks".into(),
                "Poin utama".into(),
            ),
        ]
    };

    let mut story_segs = Vec::new();
    for (s, role, note) in anchor_points {
        let s_clamped = round_centi(s.clamp(0.0, (total_dur - 3.5).max(0.0)));
        let e_clamped = round_centi((s_clamped + 10.0).min(total_dur));
        if story_segs
            .iter()
            .any(|ex: &MontageSegment| (ex.start_sec - s_clamped).abs() < 4.0)
        {
            continue;
        }
        story_segs.push(MontageSegment {
            start_sec: s_clamped,
            end_sec: e_clamped,
            role,
            note,
        });
    }
    let clean_story = sanitize_montage_segments(&story_segs, total_dur);
    if clean_story.len() >= 2 {
        plans.push(MontagePlan {
            id: "montage-story".into(),
            label: if en {
                "Montage 1: Hook, Core & Climax".into()
            } else {
                "Montage 1: Hook, Inti & Klimaks".into()
            },
            reason: if en {
                "Combines opening hook, core insight, and climax into one vertical highlight video.".into()
            } else {
                "Menggabungkan pembuka menarik, poin tengah, dan klimaks akhir ke 1 video pendek.".into()
            },
            score: Some(89),
            transition: "cut".into(),
            segments: clean_story,
        });
    }
    if !excluded_montages.is_empty() {
        plans.retain(|p| !montage_plan_overlaps_excluded(p, excluded_montages));
    }
    plans
}

/// Deterministic offline Highlight Montage builder selecting 3-5 varied moments (Hook -> Core -> Climax).
pub fn suggest_montages_offline(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
) -> Vec<MontagePlan> {
    suggest_montages_offline_detailed(project, srt_content, None, audio_peaks, &[])
}

/// Uses AI Utterance-ID selection + Whisper word & acoustic pause snapping to propose
/// 2-3 cohesive multi-scene Highlight Montages, falling back cleanly offline if unconfigured.
pub async fn detect_ai_highlight_montages_detailed(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
    cfg: &AppConfig,
) -> Result<Vec<MontagePlan>> {
    detect_ai_highlight_montages_with_exclusions(
        project,
        srt_content,
        words,
        audio_peaks,
        silence_spans,
        &[],
        cfg,
    )
    .await
}

/// Variation-aware AI Highlight Montage planner that avoids repeating previously generated or dismissed montages.
pub async fn detect_ai_highlight_montages_with_exclusions(
    project: &ProjectImport,
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    audio_peaks: &[AudioPeak],
    silence_spans: &[(f64, f64)],
    excluded_montages: &[ExcludedMontageHint],
    cfg: &AppConfig,
) -> Result<Vec<MontagePlan>> {
    let total_dur = project
        .probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| project.chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0)
        .max(12.0);
    let utterances = build_utterances_from_transcript(srt_content, words, total_dur);
    let sampled_utterances = format_utterances_for_llm(&utterances, audio_peaks, 24_000);
    let is_en = resolve_content_is_english(cfg);
    if sampled_utterances.trim().is_empty() && project.chapters.len() < 2 {
        return Ok(suggest_montages_offline_with_exclusions_localized(
            project,
            srt_content,
            words,
            audio_peaks,
            silence_spans,
            excluded_montages,
            is_en,
        ));
    }

    let lang_hint = if resolve_content_is_english(cfg) {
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
    let avoid_hint = if excluded_montages.is_empty() {
        String::new()
    } else {
        let mut lines = Vec::new();
        for ex in excluded_montages.iter().take(8) {
            let segs = ex
                .segments
                .iter()
                .filter(|r| {
                    r.start_sec.is_finite() && r.end_sec.is_finite() && r.end_sec > r.start_sec
                })
                .map(|r| {
                    format!(
                        "{}-{}",
                        format_youtube_timestamp(r.start_sec),
                        format_youtube_timestamp(r.end_sec)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let lbl = if ex.label.trim().is_empty() {
                "Previous Montage".to_string()
            } else {
                truncate_on_word_boundary(ex.label.trim(), 48)
            };
            if segs.is_empty() {
                lines.push(format!("- {lbl}"));
            } else {
                lines.push(format!("- {lbl}: [{segs}]"));
            }
        }
        format!(
            "\nALREADY GENERATED OR DISMISSED MONTAGES (DO NOT REPEAT OR OVERLAP THESE):\n{}\nDesign FRESH Highlight Montage variations using DIFFERENT scenes, moments, and narrative angles.\n",
            lines.join("\n")
        )
    };
    let source_block = if !sampled_utterances.trim().is_empty() {
        format!(
            "Indexed spoken utterances (each `uN` is a spoken clause/sentence):\n{sampled_utterances}\n\n\
             Design 2 or 3 distinct Highlight Montage compilations.\n\
             Each montage MUST contain 3 to 5 non-overlapping scenes forming a smooth, logical story arc (Hook -> Setup/Question -> Evidence/Twist -> Climax/Payoff).\n\
             CRITICAL CUT & FLOW RULES:\n\
             - NEVER invent raw timestamps. Select ONLY exact utterance IDs (`start_id`, `end_id`, integers like 14 or \"u14\") from the list above.\n\
             - COMPLETE THOUGHTS ONLY: `start_id` MUST begin at the start of a complete sentence/question (never mid-clause), and `end_id` MUST finish at a complete sentence or clear punchline.\n\
             - SEAMLESS TRANSITIONS: Pick scenes whose ending line naturally sets up or contrasts with the opening line of the next scene so the viewer never feels an abrupt, disconnected jump.\n\
             - Keep each scene ~5 to 18 seconds (total ~28 to 58 seconds), and NEVER span across a `... (skipped) ...` gap.\n\
             - Use `\"transition\": \"crossfade\"` when jumping across distant sections of the video for smoother audio/visual flow, or `\"cut\"` for tight rapid hooks.\n\
             Return STRICT JSON ONLY:\n\
             {{\"montages\": [{{\"label\": \"Short montage title\", \"reason\": \"Why this arc flows smoothly and retains viewers\", \"score\": 94, \"transition\": \"crossfade\", \"segments\": [{{\"start_id\": \"u1\", \"end_id\": \"u3\", \"role\": \"Hook\", \"note\": \"Complete opening question\"}}]}}]}}"
        )
    } else {
        let chaps = project
            .chapters
            .iter()
            .map(|c| format!("[{:.1}s-{:.1}s] {}", c.start_sec, c.end_sec, c.title))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "Chapter timeline context:\n{chaps}\n\n\
             Design 2 or 3 distinct Highlight Montage compilations stitching 3 to 5 non-contiguous scenes (4 to 16s each, total 25 to 58s within 0..{:.1}s).\n\
             Return STRICT JSON ONLY:\n\
             {{\"montages\": [{{\"label\": \"Short montage title\", \"reason\": \"Why this arc retains viewers\", \"score\": 94, \"transition\": \"cut\", \"segments\": [{{\"start_sec\": 0.0, \"end_sec\": 9.5, \"role\": \"Hook\", \"note\": \"Strong opening hook\"}}]}}]}}",
            total_dur
        )
    };

    let prompt = format!(
        "You are an expert short-form Highlight Montage editor (YouTube Shorts, TikTok, Reels).\n\
         Video title: {}\nTotal duration: {:.1}s.\n{lang_hint}{peaks_hint}{avoid_hint}\n{source_block}",
        project.name, total_dur
    );

    if let Ok(raw) = call_configured_llm(cfg, &prompt, true).await {
        let json_str = extract_json_object(&raw);
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) {
            let resolved = resolve_llm_montages_json(&val, &utterances, silence_spans, total_dur);
            let mut acc_excluded = excluded_montages.to_vec();
            let mut fresh = Vec::new();
            for mut plan in resolved {
                if montage_plan_overlaps_excluded(&plan, &acc_excluded) {
                    continue;
                }
                plan.id = if excluded_montages.is_empty() {
                    format!("ai-montage-{}", fresh.len() + 1)
                } else {
                    format!("ai-montage-var-{}", fresh.len() + 1)
                };
                acc_excluded.push(montage_plan_to_hint(&plan));
                fresh.push(plan);
            }
            if !fresh.is_empty() {
                return Ok(fresh);
            }
        }
    }

    Ok(suggest_montages_offline_with_exclusions(
        project,
        srt_content,
        words,
        audio_peaks,
        silence_spans,
        excluded_montages,
    ))
}

/// Backward-compatible AI Highlight Montage wrapper (SRT cues + audio peaks).
pub async fn detect_ai_highlight_montages(
    project: &ProjectImport,
    srt_content: &str,
    audio_peaks: &[AudioPeak],
    cfg: &AppConfig,
) -> Result<Vec<MontagePlan>> {
    detect_ai_highlight_montages_detailed(project, srt_content, None, audio_peaks, &[], cfg).await
}
