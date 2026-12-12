use crate::captions::parse_srt;
use crate::models::{AudioPeak, WordTimestamp};
use std::collections::BTreeSet;

/// Complete grammatical or acoustically separated utterance block used for Highlight Montage selection.
#[derive(Debug, Clone, PartialEq)]
pub struct TranscriptUtterance {
    pub id: usize,
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
    pub ends_sentence: bool,
}

pub(super) fn round_centi(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

fn trim_closing_wrappers(token: &str) -> &str {
    token.trim().trim_end_matches(['"', '\'', ')', ']', '}', '»'])
}

fn ends_with_sentence_punct(token: &str) -> bool {
    let core = trim_closing_wrappers(token);
    if core.is_empty() || core.ends_with("..") {
        return false;
    }
    if core.ends_with('?') || core.ends_with('!') {
        return true;
    }
    if !core.ends_with('.') {
        return false;
    }
    let lower = core.to_ascii_lowercase();
    const ABBREVIATIONS: &[&str] = &[
        "dr.", "mr.", "mrs.", "ms.", "prof.", "no.", "rp.", "vs.", "etc.", "dst.", "dll.", "tgl.",
        "hr.", "hlm.", "st.", "jr.", "sr.", "inc.", "ltd.", "pt.", "cv.",
    ];
    if ABBREVIATIONS.contains(&lower.as_str()) {
        return false;
    }
    let before_dot = &lower[..lower.len() - 1];
    // Avoid treating single-letter initials ("A.") as sentence ends.
    !(before_dot.len() == 1 && before_dot.chars().all(|c| c.is_ascii_alphabetic()))
}

fn ends_with_clause_punct(token: &str) -> bool {
    let core = trim_closing_wrappers(token);
    core.ends_with([',', ';', ':'])
}

fn is_dangling_connector(text: &str) -> bool {
    let Some(first) = text.split_whitespace().next() else {
        return false;
    };
    let clean: String = first
        .trim_matches(|c: char| !c.is_alphabetic())
        .to_ascii_lowercase();
    matches!(
        clean.as_str(),
        "dan"
            | "tapi"
            | "tetapi"
            | "atau"
            | "karena"
            | "sebab"
            | "sehingga"
            | "yang"
            | "lalu"
            | "kemudian"
            | "and"
            | "but"
            | "or"
            | "because"
            | "so"
            | "then"
    )
}

fn words_to_utterances(words: &[WordTimestamp], total_dur: f64) -> Vec<TranscriptUtterance> {
    let max_d = total_dur.max(0.5);
    let mut clean: Vec<WordTimestamp> = words
        .iter()
        .filter_map(|w| {
            let trimmed = w.word.trim();
            if trimmed.is_empty() || !w.start_sec.is_finite() || !w.end_sec.is_finite() {
                return None;
            }
            let s = w.start_sec.clamp(0.0, max_d);
            let e = w.end_sec.clamp(s + 0.02, max_d.max(s + 0.02));
            Some(WordTimestamp {
                word: trimmed.to_string(),
                start_sec: s,
                end_sec: e,
            })
        })
        .collect();
    if clean.is_empty() {
        return Vec::new();
    }
    clean.sort_by(|a, b| {
        a.start_sec
            .partial_cmp(&b.start_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut utterances = Vec::new();
    let mut chunk_start = 0usize;
    let mut idx = 0usize;
    while idx < clean.len() {
        let is_last = idx + 1 == clean.len();
        let next_gap = if !is_last {
            (clean[idx + 1].start_sec - clean[idx].end_sec).max(0.0)
        } else {
            f64::INFINITY
        };
        let cur_words = idx - chunk_start + 1;
        let cur_dur = clean[idx].end_sec - clean[chunk_start].start_sec;
        let last_tok = &clean[idx].word;
        let is_sentence = ends_with_sentence_punct(last_tok);
        let is_clause = ends_with_clause_punct(last_tok);

        let split_at = if is_last || is_sentence || next_gap >= 0.42 {
            Some((idx, is_sentence || next_gap >= 0.42))
        } else if (cur_words >= 16 || cur_dur >= 7.5) && (is_clause || next_gap >= 0.22) {
            Some((idx, false))
        } else if cur_words >= 32 || cur_dur >= 13.5 {
            // Hard cap: split on widest trailing gap or clause punctuation instead of blindly slicing.
            let half = chunk_start + (cur_words / 2).max(1);
            let mut best_j = idx;
            let mut best_score = -1.0_f64;
            for j in half..idx {
                let g = (clean[j + 1].start_sec - clean[j].end_sec).max(0.0);
                let punct_bonus = if ends_with_clause_punct(&clean[j].word) {
                    0.5
                } else {
                    0.0
                };
                if g + punct_bonus > best_score {
                    best_score = g + punct_bonus;
                    best_j = j;
                }
            }
            Some((best_j, ends_with_sentence_punct(&clean[best_j].word)))
        } else {
            None
        };

        if let Some((end_j, ended_cleanly)) = split_at {
            let text = clean[chunk_start..=end_j]
                .iter()
                .map(|w| w.word.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            utterances.push(TranscriptUtterance {
                id: utterances.len() + 1,
                start_sec: round_centi(clean[chunk_start].start_sec),
                end_sec: round_centi(clean[end_j].end_sec),
                text,
                ends_sentence: ended_cleanly,
            });
            chunk_start = end_j + 1;
            idx = chunk_start;
        } else {
            idx += 1;
        }
    }

    utterances
}

fn srt_to_utterances(srt_content: &str, total_dur: f64) -> Vec<TranscriptUtterance> {
    let max_d = total_dur.max(0.5);
    let cues = parse_srt(srt_content);
    if cues.is_empty() {
        return Vec::new();
    }

    let mut merged: Vec<(f64, f64, String)> = Vec::new();
    for cue in cues {
        let s = cue.start_sec.clamp(0.0, max_d);
        let e = cue.end_sec.clamp(s + 0.05, max_d.max(s + 0.05));
        let clean = cue.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if clean.is_empty() {
            continue;
        }
        if let Some((prev_s, prev_e, prev_text)) = merged.last_mut() {
            let prev_complete = ends_with_sentence_punct(prev_text);
            let gap = s - *prev_e;
            let combined_words =
                prev_text.split_whitespace().count() + clean.split_whitespace().count();
            if !prev_complete && gap < 0.48 && (e - *prev_s) <= 12.0 && combined_words <= 32 {
                prev_text.push(' ');
                prev_text.push_str(&clean);
                *prev_e = e.max(*prev_e);
                continue;
            }
        }
        merged.push((s, e, clean));
    }

    merged
        .into_iter()
        .enumerate()
        .map(|(i, (s, e, text))| {
            let ends_sentence = ends_with_sentence_punct(&text);
            TranscriptUtterance {
                id: i + 1,
                start_sec: round_centi(s),
                end_sec: round_centi(e),
                text,
                ends_sentence,
            }
        })
        .collect()
}

/// Builds indexed complete utterances from Whisper word timestamps (preferred) or `.SRT` cues.
pub fn build_utterances_from_transcript(
    srt_content: &str,
    words: Option<&[WordTimestamp]>,
    total_dur: f64,
) -> Vec<TranscriptUtterance> {
    if let Some(w) = words {
        let valid_count = w
            .iter()
            .filter(|x| {
                x.start_sec.is_finite()
                    && x.end_sec.is_finite()
                    && x.end_sec > x.start_sec
                    && !x.word.trim().is_empty()
            })
            .count();
        if valid_count >= 2 {
            let from_words = words_to_utterances(w, total_dur);
            if !from_words.is_empty() {
                return from_words;
            }
        }
    }
    srt_to_utterances(srt_content, total_dur)
}

fn format_utterance_line(u: &TranscriptUtterance) -> String {
    format!("u{} [{:.1}-{:.1}s] {}", u.id, u.start_sec, u.end_sec, u.text)
}

/// Formats indexed utterances for LLM prompts using contiguous multi-sentence windows when over budget.
pub fn format_utterances_for_llm(
    utterances: &[TranscriptUtterance],
    audio_peaks: &[AudioPeak],
    max_chars: usize,
) -> String {
    if utterances.is_empty() || max_chars == 0 {
        return String::new();
    }

    let lines: Vec<String> = utterances.iter().map(format_utterance_line).collect();
    let total_chars: usize = lines.iter().map(|l| l.len()).sum::<usize>() + lines.len().saturating_sub(1);
    if total_chars <= max_chars {
        return lines.join("\n");
    }

    let n = utterances.len();
    let mut windows: Vec<(usize, usize)> = Vec::new();
    let push_window = |list: &mut Vec<(usize, usize)>, center: usize| {
        let s = center.saturating_sub(2);
        let e = (center + 2).min(n - 1);
        list.push((s, e));
    };

    windows.push((0, 4.min(n - 1)));
    windows.push((n.saturating_sub(5), n - 1));

    for pk in audio_peaks.iter().take(6) {
        if let Some((idx, _)) = utterances.iter().enumerate().min_by(|(_, a), (_, b)| {
            let da = ((a.start_sec + a.end_sec) * 0.5 - pk.time_sec).abs();
            let db = ((b.start_sec + b.end_sec) * 0.5 - pk.time_sec).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        }) {
            push_window(&mut windows, idx);
        }
    }

    if n > 10 {
        for slot in 1..6 {
            let center = (slot * n) / 6;
            push_window(&mut windows, center.min(n - 1));
        }
    }

    windows.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in windows {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 + 2 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }

    let mut selected_indices = BTreeSet::new();
    let marker = "... (skipped) ...";
    // Always preserve opening and closing windows first, then add remaining windows within budget.
    let mut used_chars = 0usize;
    let mut ordered_windows: Vec<(usize, usize)> = Vec::new();
    if let Some(&first) = merged.first() {
        ordered_windows.push(first);
    }
    if merged.len() >= 2 {
        if let Some(&last) = merged.last() {
            ordered_windows.push(last);
        }
    }
    for &w in merged.iter().skip(1).take(merged.len().saturating_sub(2)) {
        ordered_windows.push(w);
    }

    for (ws, we) in ordered_windows {
        for (idx, line) in lines.iter().enumerate().take(we + 1).skip(ws) {
            let line_cost = line.len() + marker.len() + 2;
            if used_chars + line_cost > max_chars && !selected_indices.is_empty() {
                break;
            }
            if selected_indices.insert(idx) {
                used_chars += line.len() + 1;
            }
        }
    }

    let mut out = String::new();
    let mut prev_idx: Option<usize> = None;
    for idx in selected_indices {
        if let Some(p) = prev_idx {
            if idx > p + 1 && out.len() + marker.len() + lines[idx].len() + 2 <= max_chars {
                out.push('\n');
                out.push_str(marker);
            }
        }
        if !out.is_empty() {
            if out.chars().count() + lines[idx].chars().count() + 1 > max_chars {
                break;
            }
            out.push('\n');
        }
        out.push_str(&lines[idx]);
        prev_idx = Some(idx);
    }
    out
}


/// Adjusts an utterance range `[start_idx..=end_idx]` using adjacent acoustic silence spans
/// and breath padding (`~100ms` lead-in, `~150ms` decay), strictly avoiding neighboring speech.
pub(super) fn refine_segment_with_pauses(
    utterances: &[TranscriptUtterance],
    start_idx: usize,
    end_idx: usize,
    silence_spans: &[(f64, f64)],
    total_dur: f64,
) -> (f64, f64) {
    let raw_start = utterances[start_idx].start_sec;
    let raw_end = utterances[end_idx].end_sec;

    let lead_idx = silence_spans.partition_point(|&(_, se)| se < raw_start - 0.30);
    let lead_sil = silence_spans[lead_idx..]
        .iter()
        .copied()
        .take_while(|&(ss, _)| ss <= raw_start + 0.08)
        .filter(|&(ss, se)| se >= raw_start - 0.30 && se >= ss)
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut refined_start = match lead_sil {
        Some((ss, se)) => (se - 0.14).max(ss + 0.02),
        None => raw_start - 0.12,
    };
    refined_start = refined_start.max(0.0);
    if start_idx > 0 {
        let prev_end = utterances[start_idx - 1].end_sec;
        refined_start = refined_start.max((prev_end + 0.03).min(raw_start));
    }

    let tail_idx = silence_spans.partition_point(|&(ss, _)| ss < raw_end - 0.08);
    let tail_sil = silence_spans[tail_idx..]
        .iter()
        .copied()
        .take_while(|&(ss, _)| ss <= raw_end + 0.45)
        .filter(|&(ss, se)| se >= ss)
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut refined_end = match tail_sil {
        Some((ss, se)) => (ss + 0.20).min(se - 0.02),
        None => raw_end + 0.18,
    };
    refined_end = refined_end.min(total_dur.max(raw_end));
    if end_idx + 1 < utterances.len() {
        let next_start = utterances[end_idx + 1].start_sec;
        refined_end = refined_end.min((next_start - 0.03).max(raw_end));
    }

    if refined_end <= refined_start + 0.1 {
        (round_centi(raw_start), round_centi(raw_end))
    } else {
        (round_centi(refined_start), round_centi(refined_end))
    }
}

pub(super) fn parse_utterance_id_val(val: &serde_json::Value) -> Option<usize> {
    if let Some(n) = val.as_u64() {
        return usize::try_from(n).ok().filter(|&x| x >= 1);
    }
    let s = val.as_str()?.trim();
    let stripped = s
        .strip_prefix('u')
        .or_else(|| s.strip_prefix('U'))
        .unwrap_or(s)
        .trim();
    stripped.parse::<usize>().ok().filter(|&x| x >= 1)
}

pub(super) fn snap_sec_range_to_utterances(
    utterances: &[TranscriptUtterance],
    s: f64,
    e: f64,
) -> Option<(usize, usize)> {
    if utterances.is_empty() || !s.is_finite() || !e.is_finite() || e <= s {
        return None;
    }
    let overlapping: Vec<usize> = utterances
        .iter()
        .enumerate()
        .filter(|(_, u)| u.end_sec > s + 0.15 && u.start_sec < e - 0.15)
        .map(|(i, _)| i)
        .collect();
    if let (Some(&first), Some(&last)) = (overlapping.first(), overlapping.last()) {
        return Some((first, last));
    }
    let center = (s + e) * 0.5;
    let nearest = utterances
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let da = ((a.start_sec + a.end_sec) * 0.5 - center).abs();
            let db = ((b.start_sec + b.end_sec) * 0.5 - center).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)?;
    Some((nearest, nearest))
}

pub(super) fn complete_utterance_boundaries(
    utterances: &[TranscriptUtterance],
    mut start_idx: usize,
    mut end_idx: usize,
) -> (usize, usize) {
    if utterances.is_empty() {
        return (0, 0);
    }
    if end_idx < start_idx {
        std::mem::swap(&mut start_idx, &mut end_idx);
    }
    let last_idx = utterances.len() - 1;
    start_idx = start_idx.min(last_idx);
    end_idx = end_idx.min(last_idx);

    // Prevent ending mid-sentence when the next utterance directly continues it,
    // including dramatic mid-clause pauses (up to ~0.85s, or ~1.1s after a comma/colon).
    let mut steps = 0usize;
    while steps < 4 && end_idx < last_idx && !utterances[end_idx].ends_sentence {
        let gap = utterances[end_idx + 1].start_sec - utterances[end_idx].end_sec;
        let max_gap = if ends_with_clause_punct(&utterances[end_idx].text) {
            1.10
        } else {
            0.85
        };
        if gap >= max_gap {
            break;
        }
        let next_dur = utterances[end_idx + 1].end_sec - utterances[start_idx].start_sec;
        if next_dur > 20.0 {
            break;
        }
        end_idx += 1;
        steps += 1;
    }

    // Avoid starting mid-sentence: if the prior utterance did not end a sentence and is tightly
    // linked (or current utterance starts with a connector), walk back up to 2 utterances to a
    // clean sentence start, or advance forward if pulling back would exceed duration budget.
    let mut back_steps = 0usize;
    while back_steps < 2 && start_idx > 0 && !utterances[start_idx - 1].ends_sentence {
        let gap = utterances[start_idx].start_sec - utterances[start_idx - 1].end_sec;
        let tightly_linked = gap < 0.55 || (gap < 0.85 && is_dangling_connector(&utterances[start_idx].text));
        if !tightly_linked {
            break;
        }
        let pulled_dur = utterances[end_idx].end_sec - utterances[start_idx - 1].start_sec;
        if pulled_dur <= 20.0 {
            start_idx -= 1;
            back_steps += 1;
        } else {
            break;
        }
    }
    if start_idx > 0 && !utterances[start_idx - 1].ends_sentence {
        let gap = utterances[start_idx].start_sec - utterances[start_idx - 1].end_sec;
        if (gap < 0.45 || is_dangling_connector(&utterances[start_idx].text))
            && end_idx > start_idx
            && (utterances[end_idx].end_sec - utterances[start_idx + 1].start_sec) >= 3.0
        {
            start_idx += 1;
        }
    }

    (start_idx, end_idx)
}

pub(super) fn summarize_utterance_span(utterances: &[TranscriptUtterance], s_idx: usize, e_idx: usize) -> String {
    let joined = utterances[s_idx..=e_idx]
        .iter()
        .map(|u| u.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    joined.chars().take(72).collect()
}
