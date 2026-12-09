use super::packaging::suggest_clips;
use crate::config::AppConfig;
use crate::error::{KanalCastError, Result};
use crate::media::MediaEngine;
use crate::models::{ChapterMarker, ProjectImport};
use chrono::Utc;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use uuid::Uuid;

fn intro_pad_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"INTRO_HEAD_PAD_F\s*=\s*(\d+)").expect("valid static intro_pad regex"))
}

fn transition_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#""(\d+_\d+)"\s*:\s*\{[^}]*"tail_pad_f"\s*:\s*(\d+)[^}]*"hold_dark_f"\s*:\s*(\d+)[^}]*"head_pad_f"\s*:\s*(\d+)"#,
        )
        .expect("valid static transition regex")
    })
}

fn part_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^part\s+\d+\s*[-–:]\s*").expect("valid static part_prefix regex"))
}

fn explainer_parens_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s*\(3D Explainer\)").expect("valid static explainer_parens regex"))
}

/// Imports either a structured episode project (such as Raea `parts_manifest.json` + `content/` +
/// `out_final/*MASTER.mp4`) or any generic folder/video file into a unified `ProjectImport`.
pub fn import_project(path: &Path, cfg: &AppConfig) -> Result<ProjectImport> {
    crate::path_safety::reject_unsafe_local_path(path, "project import", true)
        .map_err(KanalCastError::Validation)?;
    if !path.exists() {
        return Err(KanalCastError::Validation(format!(
            "Path does not exist: {}",
            crate::http::redact_local_paths(&path.display().to_string())
        )));
    }

    let media = MediaEngine::from_config(cfg);

    if path.is_file() {
        let probe = media.probe(path).ok();
        let dur = probe.as_ref().map(|p| p.duration_sec).unwrap_or(60.0);
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled Video")
            .replace('_', " ");
        let root_dir = path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let chapters = vec![ChapterMarker {
            index: 1,
            start_sec: 0.0,
            end_sec: dur,
            title: "Pembukaan".into(),
            narration_excerpt: None,
        }];
        let recommended_clips = suggest_clips(&chapters, dur);

        return Ok(ProjectImport {
            id: Uuid::new_v4().to_string(),
            name,
            root_dir,
            master_video_path: Some(path.to_string_lossy().into_owned()),
            share_video_path: None,
            narration_text: String::new(),
            chapters,
            recommended_clips,
            probe,
            created_at: Utc::now(),
        });
    }

    // Directory mode: inspect for structured manifest, narration files, and rendered MP4s.
    let canon_root = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let manifest_path = find_first_existing_safe(
        &canon_root,
        &[
            path.join("raea_work").join("parts_manifest.json"),
            path.join("parts_manifest.json"),
        ],
    );

    let timeline_path = find_first_existing_safe(
        &canon_root,
        &[
            path.join("raea_work").join("final_timeline.py"),
            path.join("final_timeline.py"),
        ],
    );

    let master_video = find_video_by_hint(
        &canon_root,
        &[
            path.join("raea_work").join("out_final"),
            path.join("out_final"),
            path.to_path_buf(),
        ],
        "MASTER",
    );
    let share_video = find_video_by_hint(
        &canon_root,
        &[
            path.join("raea_work").join("out_final"),
            path.join("out_final"),
            path.to_path_buf(),
        ],
        "SHARE",
    );

    let (narration_text, detected_episode_name) = find_narration_text(path, &canon_root);
    let mut chapters = if let Some(ref mp) = manifest_path {
        parse_manifest_chapters(&canon_root, mp, timeline_path.as_deref())?
    } else {
        Vec::new()
    };

    // Attach narration paragraph excerpts to chapters when available.
    if !narration_text.is_empty() && !chapters.is_empty() {
        let blocks = split_narration_blocks(&narration_text, chapters.len());
        for (chap, excerpt) in chapters.iter_mut().zip(blocks) {
            chap.narration_excerpt = Some(excerpt);
        }
    }

    let primary_video = master_video.as_ref().or(share_video.as_ref());
    let probe = primary_video.and_then(|p| media.probe(p).ok());
    let total_dur = probe
        .as_ref()
        .map(|p| p.duration_sec)
        .or_else(|| chapters.last().map(|c| c.end_sec))
        .unwrap_or(60.0);

    if chapters.is_empty() {
        chapters.push(ChapterMarker {
            index: 1,
            start_sec: 0.0,
            end_sec: total_dur,
            title: "Pembukaan".into(),
            narration_excerpt: if narration_text.is_empty() {
                None
            } else {
                Some(narration_text.chars().take(240).collect())
            },
        });
    }

    let name = detected_episode_name.unwrap_or_else(|| {
        master_video
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(|s| s.replace("_MASTER", "").replace('_', " "))
            .unwrap_or_else(|| {
                path.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Episode")
                    .replace('_', " ")
            })
    });

    let recommended_clips = suggest_clips(&chapters, total_dur);

    Ok(ProjectImport {
        id: Uuid::new_v4().to_string(),
        name,
        root_dir: path.to_string_lossy().into_owned(),
        master_video_path: master_video.map(|p| p.to_string_lossy().into_owned()),
        share_video_path: share_video.map(|p| p.to_string_lossy().into_owned()),
        narration_text,
        chapters,
        recommended_clips,
        probe,
        created_at: Utc::now(),
    })
}

const MAX_PROJECT_TEXT_BYTES: u64 = 2 * 1024 * 1024;

fn is_safe_project_file(canon_root: &Path, candidate: &Path) -> bool {
    let Ok(sym) = std::fs::symlink_metadata(candidate) else {
        return false;
    };
    if sym.file_type().is_symlink() || !sym.file_type().is_file() {
        return false;
    }
    let Ok(canon_file) = std::fs::canonicalize(candidate) else {
        return false;
    };
    canon_file.starts_with(canon_root)
}

fn read_bounded_project_text(canon_root: &Path, candidate: &Path) -> Option<String> {
    if !is_safe_project_file(canon_root, candidate) {
        return None;
    }
    let meta = std::fs::metadata(candidate).ok()?;
    if meta.len() > MAX_PROJECT_TEXT_BYTES {
        return None;
    }
    std::fs::read_to_string(candidate).ok()
}

fn find_first_existing_safe(canon_root: &Path, paths: &[PathBuf]) -> Option<PathBuf> {
    paths
        .iter()
        .find(|p| is_safe_project_file(canon_root, p))
        .cloned()
}

fn find_video_by_hint(canon_root: &Path, dirs: &[PathBuf], hint: &str) -> Option<PathBuf> {
    let hint_upper = hint.to_ascii_uppercase();
    let mut fallback: Option<PathBuf> = None;
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !is_safe_project_file(canon_root, &p) {
                    continue;
                }
                if p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("mp4"))
                    .unwrap_or(false)
                {
                    let fname = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_ascii_uppercase();
                    if fname.contains(&hint_upper) {
                        return Some(p);
                    }
                    if fallback.is_none() && hint_upper == "MASTER" {
                        fallback = Some(p);
                    }
                }
            }
        }
    }
    fallback
}

fn find_narration_text(root: &Path, canon_root: &Path) -> (String, Option<String>) {
    let content_dir = root.join("content");
    let content_is_real_dir = std::fs::symlink_metadata(&content_dir)
        .map(|m| m.file_type().is_dir() && !m.file_type().is_symlink())
        .unwrap_or(false);
    let search_dirs: Vec<PathBuf> = if content_is_real_dir {
        let mut dirs = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&content_dir) {
            for e in entries.flatten() {
                let ep = e.path();
                let is_real_dir = std::fs::symlink_metadata(&ep)
                    .map(|m| m.file_type().is_dir() && !m.file_type().is_symlink())
                    .unwrap_or(false);
                if is_real_dir {
                    dirs.push(ep);
                }
            }
        }
        dirs.push(content_dir);
        dirs
    } else {
        vec![root.to_path_buf()]
    };

    for dir in search_dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("txt"))
                    .unwrap_or(false)
                {
                    if let Some(text) = read_bounded_project_text(canon_root, &p) {
                        let ep_name = dir
                            .file_name()
                            .and_then(|s| s.to_str())
                            .filter(|s| *s != "content")
                            .map(|s| s.replace('_', " "));
                        return (text, ep_name);
                    }
                }
            }
        }
    }
    (String::new(), None)
}

fn parse_manifest_chapters(
    canon_root: &Path,
    manifest_path: &Path,
    timeline_py: Option<&Path>,
) -> Result<Vec<ChapterMarker>> {
    let raw = read_bounded_project_text(canon_root, manifest_path).ok_or_else(|| {
        KanalCastError::Validation("Manifest file is unreadable, too large (>2 MB), or outside project root.".into())
    })?;
    let json: serde_json::Value = serde_json::from_str(&raw)?;
    let fps = json["fps"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(30.0);

    let parts_obj = match json["parts"].as_object() {
        Some(obj) => obj,
        None => return Ok(Vec::new()),
    };

    // Parse optional transition padding frames from final_timeline.py so timestamps stay frame-exact.
    let (intro_pad, transitions) = timeline_py
        .and_then(|p| read_bounded_project_text(canon_root, p))
        .map(|src| parse_timeline_gaps(&src))
        .unwrap_or((0, std::collections::HashMap::new()));

    let mut part_entries: Vec<(usize, &str)> = parts_obj
        .keys()
        .filter_map(|k| k.parse::<usize>().ok().map(|pid| (pid, k.as_str())))
        .collect();
    part_entries.sort_by_key(|(pid, _)| *pid);

    let mut cursor_f: u64 = 0;
    let mut chapters = Vec::new();

    for (idx, (pid, orig_key)) in part_entries.iter().enumerate() {
        let Some(part) = parts_obj.get(*orig_key) else {
            continue;
        };
        let live_frames: u64 = part["shots"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|s| s["frames"].as_u64().unwrap_or(0))
                    .fold(0u64, u64::saturating_add)
            })
            .unwrap_or(0);

        let head_pad = if idx == 0 {
            intro_pad
        } else {
            let prev_key = format!("{}_{}", part_entries[idx - 1].0, pid);
            transitions.get(&prev_key).map(|t| t.2).unwrap_or(0)
        };
        let (tail_pad, hold_dark) = if idx + 1 < part_entries.len() {
            let next_key = format!("{}_{}", pid, part_entries[idx + 1].0);
            transitions
                .get(&next_key)
                .map(|t| (t.0, t.1))
                .unwrap_or((0, 0))
        } else {
            (0, 0)
        };

        let start_sec = if idx == 0 {
            0.0
        } else {
            cursor_f.saturating_add(head_pad) as f64 / fps
        };
        let end_f = cursor_f
            .saturating_add(head_pad)
            .saturating_add(live_frames)
            .saturating_add(tail_pad);
        let end_sec = end_f as f64 / fps;

        let raw_title = part["title"]
            .as_str()
            .unwrap_or("Bagian")
            .to_string();
        let clean_title = clean_chapter_title(&raw_title);

        chapters.push(ChapterMarker {
            index: idx + 1,
            start_sec,
            end_sec,
            title: clean_title,
            narration_excerpt: None,
        });

        cursor_f = end_f.saturating_add(hold_dark);
    }

    Ok(chapters)
}

/// Parses `(tail_pad_f, hold_dark_f, head_pad_f)` from `final_timeline.py`.
fn parse_timeline_gaps(src: &str) -> (u64, std::collections::HashMap<String, (u64, u64, u64)>) {
    let intro = intro_pad_re()
        .captures(src)
        .and_then(|c| c[1].parse::<u64>().ok())
        .unwrap_or(0);

    let mut map = std::collections::HashMap::new();
    for cap in transition_re().captures_iter(src) {
        let key = cap[1].to_string();
        let tail = cap[2].parse::<u64>().unwrap_or(0);
        let hold = cap[3].parse::<u64>().unwrap_or(0);
        let head = cap[4].parse::<u64>().unwrap_or(0);
        map.insert(key, (tail, hold, head));
    }
    (intro, map)
}

fn clean_chapter_title(raw: &str) -> String {
    let stripped = part_prefix_re().replace(raw.trim(), "").to_string();
    explainer_parens_re()
        .replace_all(&stripped, "")
        .trim()
        .to_string()
}

fn split_narration_blocks(text: &str, count: usize) -> Vec<String> {
    let paragraphs: Vec<String> = text
        .split("\n\n")
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .collect();
    if paragraphs.len() >= count {
        return paragraphs.into_iter().take(count).collect();
    }
    if paragraphs.is_empty() || count == 0 {
        return Vec::new();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let chunk = (words.len() / count).max(1);
    (0..count)
        .map(|i| {
            let start = i * chunk;
            let end = if i + 1 == count {
                words.len()
            } else {
                ((i + 1) * chunk).min(words.len())
            };
            if start < words.len() {
                words[start..end].join(" ")
            } else {
                String::new()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_manifest_chapters_handles_zero_padded_part_keys_without_panicking() {
        let dir = std::env::temp_dir().join(format!("kanalcast-imp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("manifest.json");
        std::fs::write(
            &manifest,
            r#"{
              "fps": 30,
              "parts": {
                "01": { "title": "Part 1: Pembukaan", "shots": [{ "frames": 300 }] },
                "02": { "title": "Part 2: Inti", "shots": [{ "frames": 600 }] }
              }
            }"#,
        )
        .unwrap();
        let canon = std::fs::canonicalize(&dir).unwrap();
        let chapters = parse_manifest_chapters(&canon, &manifest, None).unwrap();
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title, "Pembukaan");
        assert!((chapters[1].start_sec - 10.0).abs() < 0.01);
        assert_eq!(chapters[1].title, "Inti");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
