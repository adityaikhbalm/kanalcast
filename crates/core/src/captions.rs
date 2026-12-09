//! Timed caption & safe-zone overlay utilities for short-form 9:16 clips:
//! - Shifts full-episode `.SRT` timestamps into clip-relative `[0.0 .. duration]`
//! - Remaps timestamps smoothly across jump-cut silence removal segments (`TimeRemapper`)
//! - Generates stylized 1080x1920 `.ASS` word-by-word karaoke captions using exact Whisper
//!   word-level timestamps (with graceful proportional fallback when cues are manually edited)
//! - Renders optional 3-second opening Hook Title Banner and closing Outro CTA strictly inside
//!   YouTube Shorts / Instagram Reels / TikTok safe zones (`MarginR >= 135`, `MarginV >= 420`).

use crate::models::WordTimestamp;

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleCue {
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
}

/// Maps original clip-relative timestamps `[0..orig_dur]` onto the compressed jump-cut timeline
/// produced when silent pauses are removed.
#[derive(Debug, Clone, Default)]
pub struct TimeRemapper {
    /// Kept speech segments `(orig_start, orig_end, new_start)` in chronological order.
    segments: Vec<(f64, f64, f64)>,
    total_out_sec: f64,
}

impl TimeRemapper {
    pub fn identity(duration_sec: f64) -> Self {
        let dur = duration_sec.max(0.05);
        Self {
            segments: vec![(0.0, dur, 0.0)],
            total_out_sec: dur,
        }
    }

    pub fn from_kept_segments(kept: &[(f64, f64)]) -> Self {
        let mut segments = Vec::with_capacity(kept.len());
        let mut cursor = 0.0;
        for &(s, e) in kept {
            if e > s + 0.02 {
                segments.push((s, e, cursor));
                cursor += e - s;
            }
        }
        Self {
            segments,
            total_out_sec: cursor,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn output_duration(&self) -> f64 {
        self.total_out_sec
    }

    /// Maps an original clip-relative timestamp onto the remapped output timeline.
    pub fn map_time(&self, t: f64) -> f64 {
        if self.segments.is_empty() {
            return t.max(0.0);
        }
        for &(s, e, out_s) in &self.segments {
            if t <= s {
                return out_s;
            }
            if t <= e {
                return out_s + (t - s);
            }
        }
        self.total_out_sec
    }

    /// Maps an interval `[start, end]`, returning `None` if it fell entirely inside removed silence.
    pub fn map_span(&self, start: f64, end: f64) -> Option<(f64, f64)> {
        if end <= start {
            return None;
        }
        let s = self.map_time(start);
        let e = self.map_time(end);
        if e - s >= 0.05 {
            Some((s, e))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub struct AssRenderOptions {
    pub style_name: String,
    pub font_name: String,
    pub font_size: u16,
    pub position: String,
    pub max_words: u8,
    pub karaoke: bool,
    pub burn_subtitles: bool,
    pub hook_banner_text: Option<String>,
    pub hook_banner_sec: f32,
    pub outro_cta_text: Option<String>,
}

impl Default for AssRenderOptions {
    fn default() -> Self {
        Self {
            style_name: "cobalt".into(),
            font_name: "Segoe UI".into(),
            font_size: 60,
            position: "bottom_safe".into(),
            max_words: 4,
            karaoke: true,
            burn_subtitles: true,
            hook_banner_text: None,
            hook_banner_sec: 3.2,
            outro_cta_text: None,
        }
    }
}

fn strip_inline_subtitle_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Parses standard `.SRT` (or `.VTT`) text into timed `SubtitleCue` items.
pub fn parse_srt(srt: &str) -> Vec<SubtitleCue> {
    let normalized = srt
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for raw_line in normalized.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if !current.is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
        } else {
            current.push(trimmed);
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }

    let mut cues = Vec::new();
    for lines in blocks {
        let Some(ts_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let Some((a, b)) = lines[ts_idx].split_once("-->") else {
            continue;
        };
        let Some(start_sec) = parse_srt_timestamp(a.trim()) else {
            continue;
        };
        let Some(end_sec) = parse_srt_timestamp(b.trim()) else {
            continue;
        };
        if end_sec <= start_sec {
            continue;
        }
        let joined = lines[(ts_idx + 1)..].join(" ");
        let cleaned = strip_inline_subtitle_tags(&joined)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !cleaned.is_empty() {
            cues.push(SubtitleCue {
                start_sec,
                end_sec,
                text: cleaned,
            });
        }
    }
    cues
}

/// Formats timed cues back into clean `.SRT`.
pub fn format_cues_to_srt(cues: &[SubtitleCue]) -> String {
    let mut out = String::new();
    for (idx, cue) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            idx + 1,
            format_srt_timestamp(cue.start_sec),
            format_srt_timestamp(cue.end_sec),
            cue.text.trim()
        ));
    }
    out
}

/// Filters and shifts `.SRT` cues to clip-relative time `[0, end_sec - start_sec]`.
pub fn slice_cues_for_clip(
    cues: &[SubtitleCue],
    clip_start_sec: f64,
    clip_end_sec: f64,
) -> Vec<SubtitleCue> {
    let clip_dur = (clip_end_sec - clip_start_sec).max(0.1);
    let mut out = Vec::new();
    for cue in cues {
        if cue.end_sec <= clip_start_sec || cue.start_sec >= clip_end_sec {
            continue;
        }
        let s = (cue.start_sec - clip_start_sec).max(0.0);
        let e = (cue.end_sec - clip_start_sec).min(clip_dur);
        if e - s >= 0.08 {
            out.push(SubtitleCue {
                start_sec: s,
                end_sec: e,
                text: cue.text.clone(),
            });
        }
    }
    out
}

/// Shifts `.SRT` cues to clip-relative time and outputs clean `.SRT`.
pub fn shift_srt_for_clip(srt: &str, clip_start_sec: f64, clip_end_sec: f64) -> String {
    let sliced = slice_cues_for_clip(&parse_srt(srt), clip_start_sec, clip_end_sec);
    format_cues_to_srt(&sliced)
}

/// Shifts `.SRT` cues to clip-relative time AND remaps across optional silence-removal jump-cuts.
pub fn shift_srt_with_remapper(
    srt: &str,
    clip_start_sec: f64,
    clip_end_sec: f64,
    remapper: Option<&TimeRemapper>,
) -> String {
    let sliced = slice_cues_for_clip(&parse_srt(srt), clip_start_sec, clip_end_sec);
    let remapped: Vec<SubtitleCue> = if let Some(rm) = remapper {
        sliced
            .into_iter()
            .filter_map(|c| {
                rm.map_span(c.start_sec, c.end_sec)
                    .map(|(s, e)| SubtitleCue {
                        start_sec: s,
                        end_sec: e,
                        text: c.text,
                    })
            })
            .collect()
    } else {
        sliced
    };
    format_cues_to_srt(&remapped)
}

/// Computes `(out_start_sec, usable_span_sec)` for each stitched Highlight Montage segment.
pub fn montage_output_layout(segments: &[(f64, f64)], crossfade_sec: f64) -> (Vec<(f64, f64)>, f64) {
    let n = segments.len();
    if n == 0 {
        return (Vec::new(), 0.0);
    }
    let mut layout = Vec::with_capacity(n);
    let mut cursor = 0.0_f64;
    for (idx, &(s, e)) in segments.iter().enumerate() {
        let dur = (e - s).max(0.1);
        layout.push((cursor, dur));
        let fade_after = if idx + 1 < n {
            let next_dur = (segments[idx + 1].1 - segments[idx + 1].0).max(0.1);
            crossfade_sec.clamp(0.0, dur.min(next_dur) * 0.45)
        } else {
            0.0
        };
        cursor += dur - fade_after;
    }
    (layout, cursor.max(0.1))
}

/// Shifts `.SRT` cues across multiple ordered (or out-of-order) Highlight Montage segments.
pub fn shift_srt_for_segments(
    srt: &str,
    segments: &[(f64, f64)],
    crossfade_sec: f64,
) -> String {
    let parsed = parse_srt(srt);
    let (layout, _) = montage_output_layout(segments, crossfade_sec);
    let mut out = Vec::new();
    for (idx, &(seg_s, seg_e)) in segments.iter().enumerate() {
        let (out_offset, _) = layout[idx];
        let is_last = idx + 1 == segments.len();
        let seg_dur = (seg_e - seg_s).max(0.1);
        let safe_end = if is_last {
            seg_e
        } else {
            (seg_e - crossfade_sec.clamp(0.0, seg_dur * 0.45)).max(seg_s + 0.1)
        };
        for mut cue in slice_cues_for_clip(&parsed, seg_s, safe_end) {
            cue.start_sec += out_offset;
            cue.end_sec += out_offset;
            out.push(cue);
        }
    }
    format_cues_to_srt(&out)
}

/// Legacy signature kept for backward compatibility.
pub fn srt_to_karaoke_ass(
    srt: &str,
    clip_start_sec: f64,
    clip_end_sec: f64,
    style_name: &str,
) -> String {
    let opts = AssRenderOptions {
        style_name: style_name.to_string(),
        ..AssRenderOptions::default()
    };
    let (ass, _) = build_clip_ass(Some(srt), None, clip_start_sec, clip_end_sec, None, &opts);
    ass
}

fn sanitize_ass_font(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-')
        .take(40)
        .collect();
    if clean.is_empty() {
        "Segoe UI".to_string()
    } else {
        clean
    }
}

fn normalize_word_token(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Attempts to align a cue's words against Whisper word-level timestamps in the same time window.
/// Returns `Some(vec_of_word_spans)` only when word count & tokens closely match, so manually
/// edited captions in the Inline Subtitle Editor fall back cleanly to proportional timing.
fn match_cue_words(
    cue_words: &[&str],
    cue_start_abs: f64,
    cue_end_abs: f64,
    clip_start_sec: f64,
    clip_end_sec: f64,
    all_words: &[WordTimestamp],
) -> Option<Vec<(f64, f64)>> {
    if cue_words.is_empty() || all_words.is_empty() {
        return None;
    }
    let pad = 0.25;
    let candidates: Vec<&WordTimestamp> = all_words
        .iter()
        .filter(|w| w.end_sec >= cue_start_abs - pad && w.start_sec <= cue_end_abs + pad)
        .collect();
    if candidates.is_empty() {
        return None;
    }

    let mut matched = Vec::with_capacity(cue_words.len());
    let mut cursor = 0usize;
    let mut exact_hits = 0usize;
    let mut non_empty_count = 0usize;
    let clip_dur = (clip_end_sec - clip_start_sec).max(0.1);
    let safe_max_s = (clip_dur - 0.05).max(0.0);

    for word in cue_words {
        let norm = normalize_word_token(word);
        if norm.is_empty() {
            let (fallback_s, fallback_e) = matched
                .last()
                .map(|&(_prev_s, prev_e): &(f64, f64)| {
                    (prev_e.min(safe_max_s), (prev_e + 0.05).min(clip_dur))
                })
                .unwrap_or((0.0, 0.05_f64.min(clip_dur)));
            matched.push((fallback_s, fallback_e.max(fallback_s + 0.05).min(clip_dur.max(fallback_s + 0.05))));
            continue;
        }
        non_empty_count += 1;
        let mut found_idx = None;
        for (offset, cand) in candidates.iter().enumerate().skip(cursor).take(5) {
            let cn = normalize_word_token(&cand.word);
            let long_overlap =
                norm.len() >= 3 && cn.len() >= 3 && (cn.contains(&norm) || norm.contains(&cn));
            if !cn.is_empty() && (cn == norm || long_overlap) {
                found_idx = Some(offset);
                break;
            }
        }
        let idx = found_idx?;
        let w = candidates[idx];
        let s = (w.start_sec - clip_start_sec).clamp(0.0, safe_max_s);
        let e = (w.end_sec - clip_start_sec).clamp(s + 0.05, clip_dur.max(s + 0.05));
        matched.push((s, e));
        cursor = idx + 1;
        exact_hits += 1;
    }

    if exact_hits == non_empty_count && exact_hits > 0 {
        Some(matched)
    } else {
        None
    }
}

/// Builds a complete 1080x1920 `.ASS` overlay script containing:
/// - Optional kinetic karaoke or classic subtitles (with word-level timestamp sync when available)
/// - Optional 3-second opening Hook Title Banner (top safe-zone, fade-in/out)
/// - Optional closing Outro CTA overlay (final 2.4 seconds)
///
/// Returns `(ass_script, used_word_level_sync)`.
pub fn build_clip_ass(
    srt_opt: Option<&str>,
    words_opt: Option<&[WordTimestamp]>,
    clip_start_sec: f64,
    clip_end_sec: f64,
    remapper: Option<&TimeRemapper>,
    opts: &AssRenderOptions,
) -> (String, bool) {
    let raw_dur = (clip_end_sec - clip_start_sec).max(0.1);
    let effective_dur = remapper
        .filter(|r| !r.is_empty())
        .map(|r| r.output_duration())
        .unwrap_or(raw_dur)
        .max(0.1);
    build_ass_core(
        srt_opt,
        words_opt,
        &[(clip_start_sec, clip_end_sec, 0.0)],
        effective_dur,
        remapper,
        opts,
    )
}

/// Builds synced 1080x1920 `.ASS` karaoke/classic subtitles and banners across stitched Highlight Montage segments.
pub fn build_clip_ass_for_segments(
    srt_opt: Option<&str>,
    words_opt: Option<&[WordTimestamp]>,
    segments: &[(f64, f64)],
    crossfade_sec: f64,
    opts: &AssRenderOptions,
) -> (String, bool) {
    let (layout, total_dur) = montage_output_layout(segments, crossfade_sec);
    let mut slices = Vec::with_capacity(segments.len());
    for (idx, &(s, e)) in segments.iter().enumerate() {
        let is_last = idx + 1 == segments.len();
        let dur = (e - s).max(0.1);
        let safe_end = if is_last {
            e
        } else {
            (e - crossfade_sec.clamp(0.0, dur * 0.45)).max(s + 0.1)
        };
        slices.push((s, safe_end, layout[idx].0));
    }
    build_ass_core(srt_opt, words_opt, &slices, total_dur, None, opts)
}

fn build_ass_core(
    srt_opt: Option<&str>,
    words_opt: Option<&[WordTimestamp]>,
    slices: &[(f64, f64, f64)],
    effective_dur: f64,
    remapper: Option<&TimeRemapper>,
    opts: &AssRenderOptions,
) -> (String, bool) {
    let font = sanitize_ass_font(&opts.font_name);
    let font_size = opts.font_size.clamp(36, 92);
    let max_words = (opts.max_words.clamp(1, 6)) as usize;

    // ASS colors use &HAABBGGRR (BGR order!):
    // Cobalt #5CA4F6 -> &H00F6A45C
    // Teal   #2DD4BF -> &H00BFD42D
    // Amber  #F5B841 -> &H0041B8F5
    // White  #F3F5F8 -> &H00F8F5F3
    let style_key = opts.style_name.trim().to_ascii_lowercase();
    let (highlight_bgr, is_karaoke, border_style, outline_w, outline_col, back_col) =
        match style_key.as_str() {
            "amber" => ("&H0041B8F5", opts.karaoke, 1, 5, "&H00120E0C", "&H900B0F1A"),
            "karaoke" | "teal" => ("&H00BFD42D", opts.karaoke, 1, 5, "&H00120E0C", "&H900B0F1A"),
            "box" => ("&H0041B8F5", opts.karaoke, 3, 12, "&H40101318", "&H40101318"),
            "classic" => ("&H00F8F5F3", false, 1, 5, "&H00120E0C", "&H900B0F1A"),
            // Default "cobalt": Studio Graphite & Calm Cobalt
            _ => ("&H00F6A45C", opts.karaoke, 1, 5, "&H00120E0C", "&H900B0F1A"),
        };

    // Safe zone alignment:
    // MarginL=80, MarginR=135 clears the right-side Like/Comment/Share rail on Shorts/Reels/TikTok.
    // bottom_safe uses MarginV=420 (strictly above 320-510px bottom UI dead-zone).
    let pos_norm = opts.position.trim().to_ascii_lowercase();
    let (alignment, margin_v) = match pos_norm.as_str() {
        "middle" | "center" => (5, 0),
        "upper_mid" | "upper" => (2, 680),
        _ => (2, 420),
    };
    let (outro_align, outro_mv) = if matches!(pos_norm.as_str(), "middle" | "center") {
        (2, 260)
    } else {
        (5, 0)
    };

    let mut out = format!(
        "[Script Info]\n\
         ScriptType: v4.00+\n\
         PlayResX: 1080\n\
         PlayResY: 1920\n\
         WrapStyle: 0\n\
         ScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\n\
         Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: Default,{font},{font_size},&H00F8F5F3,&H00F8F5F3,{outline_col},{back_col},-1,0,0,0,100,100,0,0,{border_style},{outline_w},2,{alignment},80,135,{margin_v},1\n\
         Style: HookBanner,{font},52,&H00F8F5F3,&H00F8F5F3,&H00181310,&H28181310,-1,0,0,0,100,100,0,0,3,14,0,8,90,135,230,1\n\
         Style: OutroCta,{font},50,&H0041B8F5,&H00F8F5F3,&H00181310,&H28181310,-1,0,0,0,100,100,0,0,3,14,0,{outro_align},90,135,{outro_mv},1\n\n\
         [Events]\n\
         Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    );

    let mut used_word_level = false;

    // 1. Subtitles
    if opts.burn_subtitles {
        if let Some(srt) = srt_opt {
            let parsed_cues = parse_srt(srt);
            let all_words = words_opt.unwrap_or(&[]);

            for &(clip_start_sec, clip_end_sec, out_offset_sec) in slices {
                let slice_dur = (clip_end_sec - clip_start_sec).max(0.1);
                for raw_cue in &parsed_cues {
                    if raw_cue.end_sec <= clip_start_sec || raw_cue.start_sec >= clip_end_sec {
                        continue;
                    }
                    let words: Vec<&str> = raw_cue.text.split_whitespace().collect();
                    if words.is_empty() {
                        continue;
                    }

                    let rel_start = (raw_cue.start_sec - clip_start_sec).max(0.0);
                    let rel_end = (raw_cue.end_sec - clip_start_sec).min(slice_dur);
                    if rel_end - rel_start < 0.08 {
                        continue;
                    }

                    // Try exact word-level timestamps first; fall back smoothly if edited or missing.
                    let matched_word_spans = match_cue_words(
                        &words,
                        raw_cue.start_sec,
                        raw_cue.end_sec,
                        clip_start_sec,
                        clip_end_sec,
                        all_words,
                    );
                    if matched_word_spans.is_some() {
                        used_word_level = true;
                    }

                    let total_chars: usize = words
                        .iter()
                        .map(|w| w.chars().count().max(1))
                        .sum::<usize>()
                        .max(1);
                    let cue_span = (rel_end - rel_start).max(0.2);

                    let mut word_offset = 0usize;
                    let mut cursor_sec = rel_start;

                    for chunk in words.chunks(max_words) {
                        let chunk_len = chunk.len();
                        let (chunk_start_raw, chunk_end_raw) =
                            if let Some(ref spans) = matched_word_spans {
                                let first = spans[word_offset].0;
                                let last = spans[word_offset + chunk_len - 1].1;
                                (first, last.max(first + 0.12))
                            } else {
                                let chunk_chars: usize =
                                    chunk.iter().map(|w| w.chars().count().max(1)).sum();
                                let chunk_dur =
                                    (cue_span * (chunk_chars as f64 / total_chars as f64)).max(0.15);
                                let s = cursor_sec;
                                let e = (s + chunk_dur).min(rel_end);
                                cursor_sec = e;
                                (s, e)
                            };

                        if !is_karaoke {
                            let mapped = match remapper {
                                Some(rm) => rm.map_span(chunk_start_raw, chunk_end_raw),
                                None => Some((chunk_start_raw, chunk_end_raw)),
                            };
                            if let Some((ms, me)) = mapped {
                                if me > ms + 0.01 {
                                    let text = escape_ass_text(&chunk.join(" "));
                                    out.push_str(&format!(
                                        "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
                                        format_ass_timestamp(ms + out_offset_sec),
                                        format_ass_timestamp(me + out_offset_sec),
                                        text
                                    ));
                                }
                            }
                        } else {
                            let chunk_chars_f = chunk
                                .iter()
                                .map(|w| w.chars().count().max(1))
                                .sum::<usize>()
                                .max(1) as f64;
                            let mut w_cursor = chunk_start_raw;

                            for (active_idx, word) in chunk.iter().enumerate() {
                                let (ws_raw, we_raw) = if let Some(ref spans) = matched_word_spans {
                                    let (s0, e0) = spans[word_offset + active_idx];
                                    let we = if active_idx + 1 < chunk_len {
                                        let next_s = spans[word_offset + active_idx + 1].0;
                                        if next_s > s0 + 0.02 {
                                            e0.max(s0 + 0.05).min(next_s)
                                        } else {
                                            // Prevent overlapping Dialogue spans in libass when adjacent words are tight.
                                            next_s.max(s0)
                                        }
                                    } else {
                                        e0.max(s0 + 0.05)
                                    };
                                    (s0, we)
                                } else {
                                    let w_dur = (chunk_end_raw - chunk_start_raw)
                                        * (word.chars().count().max(1) as f64 / chunk_chars_f);
                                    let we = if active_idx + 1 == chunk_len {
                                        chunk_end_raw
                                    } else {
                                        (w_cursor + w_dur.max(0.06)).min(chunk_end_raw)
                                    };
                                    let pair = (w_cursor, we);
                                    w_cursor = we;
                                    pair
                                };

                                let mapped = match remapper {
                                    Some(rm) => rm.map_span(ws_raw, we_raw),
                                    None if we_raw > ws_raw => Some((ws_raw, we_raw)),
                                    None => None,
                                };

                                if let Some((ms, me)) = mapped {
                                    let mut line = String::new();
                                    for (j, w) in chunk.iter().enumerate() {
                                        if j > 0 {
                                            line.push(' ');
                                        }
                                        let escaped = escape_ass_text(w);
                                        if j == active_idx {
                                            line.push_str(&format!(
                                                "{{\\c{highlight_bgr}\\fscx109\\fscy109}}{escaped}{{\\r}}"
                                            ));
                                        } else {
                                            line.push_str(&escaped);
                                        }
                                    }
                                    out.push_str(&format!(
                                        "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
                                        format_ass_timestamp(ms + out_offset_sec),
                                        format_ass_timestamp(me + out_offset_sec),
                                        line
                                    ));
                                }
                            }
                        }

                        word_offset += chunk_len;
                    }
                }
            }
        }
    }

    // 2. Optional 3-Second Opening Hook Banner (top safe zone, layer 1)
    if let Some(ref raw_hook) = opts.hook_banner_text {
        let trimmed = raw_hook.trim();
        if !trimmed.is_empty() {
            let safe_hook_sec = if opts.hook_banner_sec.is_finite() {
                opts.hook_banner_sec
            } else {
                3.0
            };
            let hook_end = (safe_hook_sec.clamp(1.0, 8.0) as f64).min(effective_dur);
            let wrapped = wrap_overlay_text(trimmed, 28);
            let escaped = escape_ass_text(&wrapped);
            out.push_str(&format!(
                "Dialogue: 1,{},{},HookBanner,,0,0,0,,{{\\fad(180,260)}}{}\n",
                format_ass_timestamp(0.0),
                format_ass_timestamp(hook_end),
                escaped
            ));
        }
    }

    // 3. Optional Closing Outro CTA Overlay (final ~2.4 seconds, layer 1)
    if let Some(ref raw_cta) = opts.outro_cta_text {
        let trimmed = raw_cta.trim();
        if !trimmed.is_empty() && effective_dur >= 2.0 {
            let cta_dur = 2.4_f64.min(effective_dur * 0.45);
            let cta_start = (effective_dur - cta_dur).max(0.0);
            let wrapped = wrap_overlay_text(trimmed, 28);
            let escaped = escape_ass_text(&wrapped);
            out.push_str(&format!(
                "Dialogue: 1,{},{},OutroCta,,0,0,0,,{{\\fad(220,250)}}{}\n",
                format_ass_timestamp(cta_start),
                format_ass_timestamp(effective_dur),
                escaped
            ));
        }
    }

    (out, used_word_level)
}

fn wrap_overlay_text(text: &str, max_chars: usize) -> String {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > max_chars {
            lines.push(current);
            current = word.to_string();
        } else {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines.into_iter().take(3).collect::<Vec<_>>().join("\n")
}

fn escape_ass_text(text: &str) -> String {
    text.replace('\\', "\\\u{200B}")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\n', "\\N")
}

fn parse_srt_timestamp(raw: &str) -> Option<f64> {
    let clean = raw.split_whitespace().next()?;
    let (hms, ms_part) = clean.split_once(',').or_else(|| clean.split_once('.'))?;
    let parts: Vec<&str> = hms.split(':').collect();
    let (h, m, s) = match parts.as_slice() {
        [hh, mm, ss] => (
            hh.parse::<u64>().ok()?,
            mm.parse::<u64>().ok()?,
            ss.parse::<u64>().ok()?,
        ),
        [mm, ss] => (0u64, mm.parse::<u64>().ok()?, ss.parse::<u64>().ok()?),
        _ => return None,
    };
    if m >= 60 || s >= 60 {
        return None;
    }
    let digits: String = ms_part.chars().take_while(|c| c.is_ascii_digit()).collect();
    let ms: u64 = match digits.len() {
        0 => return None,
        1 => digits.parse::<u64>().ok()?.checked_mul(100)?,
        2 => digits.parse::<u64>().ok()?.checked_mul(10)?,
        _ => digits[..3].parse::<u64>().ok()?,
    };
    let total_secs = h
        .checked_mul(3600)?
        .checked_add(m.checked_mul(60)?)?
        .checked_add(s)?;
    let val = total_secs as f64 + (ms as f64) / 1000.0;
    if val.is_finite() {
        Some(val)
    } else {
        None
    }
}

pub fn format_srt_timestamp(sec: f64) -> String {
    let total_ms = (sec.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

fn format_ass_timestamp(sec: f64) -> String {
    let total_cs = (sec.max(0.0) * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn karaoke_ass_shifts_timestamps_and_highlights_words() {
        let srt = "\
1
00:00:05,000 --> 00:00:08,000
Sebelum klip dimulai

2
00:00:20,000 --> 00:00:24,000
Rahasia orbit satelit tidak jatuh

3
00:01:05,000 --> 00:01:10,000
Sesudah klip selesai
";
        let ass = srt_to_karaoke_ass(srt, 18.0, 30.0, "karaoke");
        assert!(ass.contains("PlayResX: 1080"));
        assert!(ass.contains("PlayResY: 1920"));
        assert!(!ass.contains("Sebelum klip"));
        assert!(!ass.contains("Sesudah klip"));
        assert!(ass.contains("0:00:02.00"));
        assert!(ass.contains("\\c&H00BFD42D"));
        assert!(ass.contains("Rahasia"));
        assert!(ass.contains(",80,135,420,1"));
    }

    #[test]
    fn word_level_timestamps_and_remapper_stay_in_sync() {
        let srt = "1\n00:00:00,000 --> 00:00:06,000\nHalo dunia kreatif\n\n";
        let words = vec![
            WordTimestamp { word: "Halo".into(), start_sec: 0.2, end_sec: 0.8 },
            WordTimestamp { word: "dunia".into(), start_sec: 0.9, end_sec: 1.5 },
            // Silence gap between 2.0 and 4.0 removed by jump-cut!
            WordTimestamp { word: "kreatif".into(), start_sec: 4.5, end_sec: 5.5 },
        ];
        // Kept speech: [0.0..2.0] and [4.0..6.0] -> total output 4.0s
        let rm = TimeRemapper::from_kept_segments(&[(0.0, 2.0), (4.0, 6.0)]);
        assert!((rm.output_duration() - 4.0).abs() < 0.01);
        assert!((rm.map_time(4.5) - 2.5).abs() < 0.01);

        let opts = AssRenderOptions {
            style_name: "cobalt".into(),
            hook_banner_text: Some("Jangan Lewatkan Fakta Ini!".into()),
            outro_cta_text: Some("Tonton video lengkapnya!".into()),
            ..AssRenderOptions::default()
        };
        let (ass, used_words) = build_clip_ass(Some(srt), Some(&words), 0.0, 6.0, Some(&rm), &opts);
        assert!(used_words);
        assert!(ass.contains("HookBanner"));
        assert!(ass.contains("Jangan Lewatkan"));
        assert!(ass.contains("OutroCta"));
        assert!(ass.contains("0:00:02.50"));
        assert!(ass.contains("\\c&H00F6A45C"));
    }

    #[test]
    fn shift_srt_keeps_only_in_range_cues() {
        let srt = "1\n00:00:10,000 --> 00:00:15,000\nHalo dunia\n\n";
        let shifted = shift_srt_for_clip(srt, 10.0, 20.0);
        assert!(shifted.contains("00:00:00,000 --> 00:00:05,000"));
        assert!(shifted.contains("Halo dunia"));
    }

    #[test]
    fn montage_segments_remap_out_of_order_cues_and_karaoke_monotonically() {
        let srt = "\
1
00:00:02,000 --> 00:00:05,000
Awalan scene pertama

2
00:00:31,000 --> 00:00:34,000
Klimaks hook utama

3
00:00:15,000 --> 00:00:18,000
Penjelasan inti tengah
";
        // Out-of-order Hook-first montage: [30..35] -> [14..19] -> [1..6] with 0.2s crossfade
        let segs = vec![(30.0, 35.0), (14.0, 19.0), (1.0, 6.0)];
        let shifted = shift_srt_for_segments(srt, &segs, 0.2);
        let cues = parse_srt(&shifted);
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[0].text, "Klimaks hook utama");
        assert!((cues[0].start_sec - 1.0).abs() < 0.05);
        assert_eq!(cues[1].text, "Penjelasan inti tengah");
        assert!((cues[1].start_sec - 5.8).abs() < 0.05);
        assert_eq!(cues[2].text, "Awalan scene pertama");
        assert!((cues[2].start_sec - 10.6).abs() < 0.05);

        let words = vec![
            WordTimestamp { word: "Klimaks".into(), start_sec: 31.1, end_sec: 31.8 },
            WordTimestamp { word: "hook".into(), start_sec: 31.9, end_sec: 32.5 },
            WordTimestamp { word: "utama".into(), start_sec: 32.6, end_sec: 33.4 },
        ];
        let (ass, used_words) =
            build_clip_ass_for_segments(Some(srt), Some(&words), &segs, 0.2, &AssRenderOptions::default());
        assert!(used_words);
        assert!(ass.contains("Klimaks"));
        assert!(ass.contains("0:00:01.10"));
    }

    #[test]
    fn match_cue_words_near_clip_end_never_panics_and_parses_vtt_bom_tags() {
        let vtt = "\u{feff}WEBVTT\n\n00:01.5 --> 00:05.25\n<i>Halo</i> <b>dunia</b> - hebat!\n\n";
        let cues = parse_srt(vtt);
        assert_eq!(cues.len(), 1);
        assert!((cues[0].start_sec - 1.5).abs() < 0.01);
        assert!((cues[0].end_sec - 5.25).abs() < 0.01);
        assert_eq!(cues[0].text, "Halo dunia - hebat!");

        // Place last word within the last 10 ms of the clip (previously panicked on clamp(s + 0.05, clip_dur)).
        let words = vec![
            WordTimestamp { word: "Halo".into(), start_sec: 1.5, end_sec: 2.0 },
            WordTimestamp { word: "dunia".into(), start_sec: 2.1, end_sec: 2.7 },
            WordTimestamp { word: "hebat!".into(), start_sec: 4.98, end_sec: 5.20 },
        ];
        let (ass, used_words) = build_clip_ass(
            Some("1\n00:00:01,500 --> 00:00:05,200\nHalo dunia - hebat!\n\n"),
            Some(&words),
            1.5,
            5.0,
            None,
            &AssRenderOptions::default(),
        );
        assert!(used_words);
        assert!(ass.contains("WrapStyle: 0"));
        assert!(ass.contains("hebat!"));
    }

    #[test]
    fn single_word_karaoke_and_backslash_escape_stay_valid() {
        let srt = "1\n00:00:00,000 --> 00:00:02,000\nC:\\New\\nTest\n\n";
        let opts = AssRenderOptions {
            karaoke: true,
            max_words: 1,
            style_name: "cobalt".into(),
            ..AssRenderOptions::default()
        };
        let (ass, _) = build_clip_ass(Some(srt), None, 0.0, 2.0, None, &opts);
        // Single-word karaoke must still emit active word highlight override.
        assert!(ass.contains("\\c&H00F6A45C\\fscx109\\fscy109"));
        // Literal backslashes must not form ASS control sequences like \N or \n.
        assert!(ass.contains("C:\\\u{200B}New\\\u{200B}nTest"));
    }

    #[test]
    fn srt_timestamp_rejects_nan_negative_and_out_of_range_and_nan_hook_is_safe() {
        assert!(parse_srt_timestamp("NaN:00:00,000").is_none());
        assert!(parse_srt_timestamp("-01:00:00,000").is_none());
        assert!(parse_srt_timestamp("00:65:00,000").is_none());
        assert!(parse_srt_timestamp("inf:00:00,000").is_none());
        assert_eq!(parse_srt_timestamp("01:02:03,450"), Some(3723.45));

        let opts = AssRenderOptions {
            hook_banner_text: Some("Opening Hook".into()),
            hook_banner_sec: f32::NAN,
            ..AssRenderOptions::default()
        };
        let (ass, _) = build_clip_ass(None, None, 0.0, 10.0, None, &opts);
        assert!(ass.contains("Dialogue: 1,0:00:00.00,0:00:03.00,HookBanner"));
    }

    #[test]
    fn tight_adjacent_karaoke_words_never_overlap() {
        let srt = "1\n00:00:00,000 --> 00:00:01,000\nSatu dua tiga\n\n";
        let words = vec![
            WordTimestamp { word: "Satu".into(), start_sec: 0.10, end_sec: 0.11 },
            WordTimestamp { word: "dua".into(), start_sec: 0.11, end_sec: 0.40 },
            WordTimestamp { word: "tiga".into(), start_sec: 0.41, end_sec: 0.80 },
        ];
        let (ass, used) = build_clip_ass(
            Some(srt),
            Some(&words),
            0.0,
            1.0,
            None,
            &AssRenderOptions {
                karaoke: true,
                ..AssRenderOptions::default()
            },
        );
        assert!(used);
        let dialogues: Vec<(&str, &str)> = ass
            .lines()
            .filter_map(|l| l.strip_prefix("Dialogue: 0,"))
            .filter_map(|rest| {
                let mut parts = rest.split(',');
                Some((parts.next()?, parts.next()?))
            })
            .collect();
        for pair in dialogues.windows(2) {
            assert!(pair[0].1 <= pair[1].0, "overlapping karaoke dialogue: {:?}", pair);
        }
    }
}
