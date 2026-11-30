/// Timed caption utilities for short-form 9:16 clips:
/// - Shifts full-episode `.SRT` timestamps into clip-relative `[0.0 .. duration]`
/// - Generates stylized `.ASS` dynamic word-by-word karaoke captions positioned strictly
///   inside the upper-safe viewing zone (above TikTok / Reels / Shorts bottom controls).

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleCue {
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
}

/// Parses standard `.SRT` text into timed `SubtitleCue` items.
pub fn parse_srt(srt: &str) -> Vec<SubtitleCue> {
    let normalized = srt.replace("\r\n", "\n");
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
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
        let text = lines[(ts_idx + 1)..]
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !text.is_empty() {
            cues.push(SubtitleCue {
                start_sec,
                end_sec,
                text,
            });
        }
    }
    cues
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
    let mut out = String::new();
    for (idx, cue) in sliced.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            idx + 1,
            format_srt_timestamp(cue.start_sec),
            format_srt_timestamp(cue.end_sec),
            cue.text
        ));
    }
    out
}

/// Converts `.SRT` subtitles into a stylized 1080x1920 `.ASS` caption file with
/// short 3-4 word lines and optional active-word highlight (`"karaoke"` | `"amber"` | `"classic"`).
pub fn srt_to_karaoke_ass(
    srt: &str,
    clip_start_sec: f64,
    clip_end_sec: f64,
    style_name: &str,
) -> String {
    let sliced = slice_cues_for_clip(&parse_srt(srt), clip_start_sec, clip_end_sec);
    // ASS uses &HAABBGGRR (BGR order!):
    // Teal #2DD4BF -> &H00BFD42D, Amber #F5B841 -> &H0041B8F5, White #F3F5F8 -> &H00F8F5F3
    let (highlight_bgr, is_karaoke) = match style_name.trim().to_ascii_lowercase().as_str() {
        "amber" => ("&H0041B8F5", true),
        "classic" => ("&H00F8F5F3", false),
        _ => ("&H00BFD42D", true),
    };

    let mut out = String::from(
        "[Script Info]\n\
         ScriptType: v4.00+\n\
         PlayResX: 1080\n\
         PlayResY: 1920\n\
         WrapStyle: 2\n\
         ScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\n\
         Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: Default,Arial,62,&H00F8F5F3,&H00F8F5F3,&H00120E0C,&H900B0F1A,-1,0,0,0,100,100,0,0,1,5,2,2,72,72,390,1\n\n\
         [Events]\n\
         Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
    );

    for cue in &sliced {
        let words: Vec<&str> = cue.text.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        // Group into crisp 4-word chunks so captions stay punchy on mobile screens.
        let chunk_size = 4usize;
        let chunks: Vec<&[&str]> = words.chunks(chunk_size).collect();
        let total_chars: usize = words.iter().map(|w| w.chars().count().max(1)).sum::<usize>().max(1);
        let cue_span = (cue.end_sec - cue.start_sec).max(0.2);

        let mut cursor_sec = cue.start_sec;
        for chunk in chunks {
            let chunk_chars: usize = chunk.iter().map(|w| w.chars().count().max(1)).sum();
            let chunk_dur = (cue_span * (chunk_chars as f64 / total_chars as f64)).max(0.15);
            let chunk_end = (cursor_sec + chunk_dur).min(cue.end_sec);

            if !is_karaoke || chunk.len() == 1 {
                let text = escape_ass_text(&chunk.join(" "));
                out.push_str(&format!(
                    "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
                    format_ass_timestamp(cursor_sec),
                    format_ass_timestamp(chunk_end),
                    text
                ));
            } else {
                // Emit one cleanly highlighted event per spoken word in the chunk.
                let mut w_cursor = cursor_sec;
                let c_chars_f = chunk_chars.max(1) as f64;
                for (active_idx, word) in chunk.iter().enumerate() {
                    let w_dur = (chunk_end - cursor_sec) * (word.chars().count().max(1) as f64 / c_chars_f);
                    let w_end = if active_idx + 1 == chunk.len() {
                        chunk_end
                    } else {
                        (w_cursor + w_dur.max(0.06)).min(chunk_end)
                    };
                    if w_end <= w_cursor {
                        continue;
                    }
                    let mut line = String::new();
                    for (j, w) in chunk.iter().enumerate() {
                        if j > 0 {
                            line.push(' ');
                        }
                        let escaped = escape_ass_text(w);
                        if j == active_idx {
                            line.push_str(&format!("{{\\c{highlight_bgr}\\fscx108\\fscy108}}{escaped}{{\\r}}"));
                        } else {
                            line.push_str(&escaped);
                        }
                    }
                    out.push_str(&format!(
                        "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
                        format_ass_timestamp(w_cursor),
                        format_ass_timestamp(w_end),
                        line
                    ));
                    w_cursor = w_end;
                }
            }

            cursor_sec = chunk_end;
        }
    }

    out
}

fn escape_ass_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\n', "\\N")
}

fn parse_srt_timestamp(raw: &str) -> Option<f64> {
    let clean = raw.split_whitespace().next()?;
    let (hms, ms_part) = clean.split_once(',').or_else(|| clean.split_once('.'))?;
    let mut parts = hms.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    let ms: f64 = ms_part.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s + ms / 1000.0)
}

fn format_srt_timestamp(sec: f64) -> String {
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
    }

    #[test]
    fn shift_srt_keeps_only_in_range_cues() {
        let srt = "1\n00:00:10,000 --> 00:00:15,000\nHalo dunia\n\n";
        let shifted = shift_srt_for_clip(srt, 10.0, 20.0);
        assert!(shifted.contains("00:00:00,000 --> 00:00:05,000"));
        assert!(shifted.contains("Halo dunia"));
    }
}
