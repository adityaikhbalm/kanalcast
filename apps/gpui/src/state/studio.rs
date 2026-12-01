use kanalcast_core::config::AppConfig;
use kanalcast_core::models::{
    ClipPreset, ClipResult, MontageSegment, ProjectImport, SeoPackage, TitleScore, VerticalCropMode,
};
use kanalcast_core::seo::{generate_seo_package, score_title};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StudioToolTab {
    #[default]
    Clips,
    Framing,
    Chapters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StudioPlatformTarget {
    #[default]
    YouTube,
    YouTubeShorts,
    Instagram,
    TikTok,
    Facebook,
    Threads,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipBuilderMode {
    #[default]
    Standalone,
    Montage,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropBoxRect {
    pub left_frac: f32,
    pub top_frac: f32,
    pub width_frac: f32,
    pub height_frac: f32,
    pub safe_right_frac: f32,
    pub safe_bottom_frac: f32,
}

#[derive(Debug, Clone)]
pub struct StudioState {
    pub project: Option<ProjectImport>,
    pub seo: Option<SeoPackage>,
    pub tool_tab: StudioToolTab,
    pub platform_target: StudioPlatformTarget,
    pub builder_mode: ClipBuilderMode,
    pub selected_preset_id: Option<String>,
    pub clip_start: f64,
    pub clip_end: f64,
    pub crop_mode: VerticalCropMode,
    pub crop_x_offset: f32,
    pub auto_track_face: bool,
    pub montage_segments: Vec<MontageSegment>,
    pub montage_crossfade: bool,
    pub yt_title: String,
    pub yt_description: String,
    pub yt_tags: String,
    pub shorts_title: String,
    pub ig_caption: String,
    pub tt_caption: String,
    pub fb_title: String,
    pub th_text: String,
    pub title_score: Option<TitleScore>,
    pub playback_sec: f64,
    pub is_playing: bool,
    pub rendered_clips: Vec<ClipResult>,
    pub busy_message: Option<String>,
    pub status_banner: Option<(bool, String)>,
}

impl Default for StudioState {
    fn default() -> Self {
        Self {
            project: None,
            seo: None,
            tool_tab: StudioToolTab::Clips,
            platform_target: StudioPlatformTarget::YouTube,
            builder_mode: ClipBuilderMode::Standalone,
            selected_preset_id: None,
            clip_start: 0.0,
            clip_end: 10.0,
            crop_mode: VerticalCropMode::Crop,
            crop_x_offset: 0.0,
            auto_track_face: false,
            montage_segments: Vec::new(),
            montage_crossfade: false,
            yt_title: String::new(),
            yt_description: String::new(),
            yt_tags: String::new(),
            shorts_title: String::new(),
            ig_caption: String::new(),
            tt_caption: String::new(),
            fb_title: String::new(),
            th_text: String::new(),
            title_score: None,
            playback_sec: 0.0,
            is_playing: false,
            rendered_clips: Vec::new(),
            busy_message: None,
            status_banner: None,
        }
    }
}

impl StudioState {
    pub fn apply_imported_project(&mut self, imported: ProjectImport, cfg: &AppConfig) {
        let pkg = generate_seo_package(&imported, cfg);
        let duration = imported
            .probe
            .as_ref()
            .map(|p| p.duration_sec)
            .unwrap_or(60.0)
            .max(2.0);

        let (start, end, preset_id) = if let Some(first) = imported.recommended_clips.first() {
            (first.start_sec, first.end_sec, Some(first.id.clone()))
        } else {
            (0.0, duration.min(30.0), None)
        };

        let (cs, ce) = clamp_clip_range(start, end, duration);
        self.clip_start = cs;
        self.clip_end = ce;
        self.playback_sec = cs;
        self.selected_preset_id = preset_id;
        self.is_playing = false;

        self.montage_segments = imported
            .recommended_clips
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, c)| MontageSegment {
                start_sec: c.start_sec,
                end_sec: c.end_sec,
                role: format!("Scene {}", i + 1),
                note: c.label.clone(),
            })
            .collect();

        let title = pkg.primary_title.clone();
        self.yt_description = pkg.youtube_description.clone();
        self.yt_tags = pkg.youtube_tags.join(", ");
        self.shorts_title = format!("{} #Shorts", pkg.primary_title);
        self.ig_caption = pkg.instagram_caption.clone();
        self.tt_caption = pkg.tiktok_caption.clone();
        self.fb_title = pkg.facebook_caption.clone();
        self.th_text = pkg.threads_post.clone();
        update_yt_title_and_score(self, title);

        self.seo = Some(pkg);
        self.project = Some(imported);
    }

    pub fn select_preset(&mut self, preset: &ClipPreset) {
        let max_dur = self
            .project
            .as_ref()
            .and_then(|p| p.probe.as_ref())
            .map(|p| p.duration_sec)
            .unwrap_or(preset.end_sec.max(30.0));
        let (cs, ce) = clamp_clip_range(preset.start_sec, preset.end_sec, max_dur);
        self.selected_preset_id = Some(preset.id.clone());
        self.clip_start = cs;
        self.clip_end = ce;
        self.playback_sec = cs;
        self.crop_mode = preset.crop_mode;
        self.crop_x_offset = apply_crop_pan(preset.crop_x_offset);
    }

    pub fn build_active_preset(&self) -> ClipPreset {
        ClipPreset {
            id: self
                .selected_preset_id
                .clone()
                .unwrap_or_else(|| "gpui-custom".to_string()),
            label: "GPUI 9:16 Klip".to_string(),
            start_sec: self.clip_start,
            end_sec: self.clip_end,
            crop_mode: self.crop_mode,
            crop_x_offset: self.crop_x_offset,
            auto_track_face: self.auto_track_face,
            burn_subtitles: false,
            montage_segments: if self.builder_mode == ClipBuilderMode::Montage
                && self.montage_segments.len() >= 2
            {
                Some(self.montage_segments.clone())
            } else {
                None
            },
            montage_transition: if self.builder_mode == ClipBuilderMode::Montage {
                Some(if self.montage_crossfade {
                    "crossfade".to_string()
                } else {
                    "cut".to_string()
                })
            } else {
                None
            },
            ..ClipPreset::default()
        }
    }
}

/// Computes normalized `[0.0..=1.0]` overlay geometry inside a 16:9 stage container so the
/// GPUI preview matches `VideoClipPreview.svelte`'s 9:16 crop & safe zones accurately.
pub fn compute_crop_box_rect(
    crop_mode: VerticalCropMode,
    crop_x_offset: f32,
    src_w: u32,
    src_h: u32,
) -> CropBoxRect {
    let aspect = (src_w.max(1) as f32) / (src_h.max(1) as f32);
    let target_9_16 = 9.0_f32 / 16.0_f32;
    let width_frac = if matches!(crop_mode, VerticalCropMode::PadBlur | VerticalCropMode::PadSolid)
    {
        1.0
    } else {
        (target_9_16 / aspect).clamp(0.22, 1.0)
    };
    let pan = (apply_crop_pan(crop_x_offset) + 1.0) * 0.5;
    let max_left = (1.0 - width_frac).max(0.0);
    CropBoxRect {
        left_frac: pan * max_left,
        top_frac: 0.0,
        width_frac,
        height_frac: 1.0,
        safe_right_frac: 0.16,
        safe_bottom_frac: 0.24,
    }
}

pub fn clamp_clip_range(start_sec: f64, end_sec: f64, max_duration: f64) -> (f64, f64) {
    let max_d = max_duration.max(2.0);
    let start = start_sec.clamp(0.0, (max_d - 1.0).max(0.0));
    let end = end_sec.clamp((start + 1.0).min(max_d), max_d);
    (start, end)
}

pub fn apply_crop_pan(pan_x: f32) -> f32 {
    if !pan_x.is_finite() {
        0.0
    } else {
        pan_x.clamp(-1.0, 1.0)
    }
}

pub fn compute_montage_total_sec(segments: &[MontageSegment], crossfade: bool) -> f64 {
    if segments.is_empty() {
        return 0.0;
    }
    let sum: f64 = segments
        .iter()
        .map(|s| (s.end_sec - s.start_sec).max(0.0))
        .sum();
    if crossfade && segments.len() > 1 {
        let overlap = (segments.len() - 1) as f64 * 0.35;
        (sum - overlap).max(0.5)
    } else {
        sum
    }
}

pub fn update_yt_title_and_score(studio: &mut StudioState, next_title: String) {
    let audit = if next_title.trim().is_empty() {
        None
    } else {
        Some(score_title(&next_title))
    };
    studio.yt_title = next_title;
    studio.title_score = audit;
}

pub fn format_mm_ss(sec: f64) -> String {
    let total = sec.max(0.0).floor() as u64;
    let mins = total / 60;
    let secs = total % 60;
    format!("{mins:02}:{secs:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_box_rect_stays_within_bounds_across_pan_extremes() {
        let center = compute_crop_box_rect(VerticalCropMode::Crop, 0.0, 1920, 1080);
        assert!(center.width_frac > 0.30 && center.width_frac < 0.35);
        assert!(center.left_frac > 0.30);

        let left = compute_crop_box_rect(VerticalCropMode::Crop, -1.0, 1920, 1080);
        assert!((left.left_frac - 0.0).abs() < 1e-4);

        let right = compute_crop_box_rect(VerticalCropMode::Crop, 1.0, 1920, 1080);
        assert!((right.left_frac + right.width_frac - 1.0).abs() < 1e-4);

        let pad = compute_crop_box_rect(VerticalCropMode::PadBlur, 0.5, 1920, 1080);
        assert!((pad.width_frac - 1.0).abs() < 1e-4);
    }

    #[test]
    fn clamp_range_and_montage_duration_are_accurate() {
        let (s, e) = clamp_clip_range(-5.0, 200.0, 45.0);
        assert_eq!((s, e), (0.0, 45.0));

        let segs = vec![
            MontageSegment {
                start_sec: 1.0,
                end_sec: 5.0,
                role: "Hook".into(),
                note: String::new(),
            },
            MontageSegment {
                start_sec: 12.0,
                end_sec: 18.0,
                role: "Body".into(),
                note: String::new(),
            },
        ];
        assert!((compute_montage_total_sec(&segs, false) - 10.0).abs() < 1e-6);
        assert!((compute_montage_total_sec(&segs, true) - 9.65).abs() < 1e-6);
    }

    #[test]
    fn update_title_recomputes_core_ctr_score() {
        let mut studio = StudioState::default();
        update_yt_title_and_score(
            &mut studio,
            "Apa yang Terjadi pada Otak Jika Tidak Tidur 24 Jam?".into(),
        );
        let score = studio.title_score.as_ref().expect("score computed");
        assert!(score.score >= 85);

        update_yt_title_and_score(&mut studio, String::new());
        assert!(studio.title_score.is_none());
    }
}
