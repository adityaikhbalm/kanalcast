use super::error::DomainError;
use super::value_objects::{ClipRange, PanOffset};
use kanalcast_core::models::{ClipPreset, MontageSegment, VerticalCropMode};
use std::marker::PhantomData;
use std::path::PathBuf;

/// Typestate marker: render configuration created from UI/application state before invariant checks.
#[derive(Debug, Clone, Copy)]
pub struct Draft;

/// Typestate marker: render configuration statically proven valid for FFmpeg execution.
#[derive(Debug, Clone, Copy)]
pub struct Validated;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    Id,
    En,
}

impl Locale {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Id => "ID",
            Self::En => "EN",
        }
    }

    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Id => Self::En,
            Self::En => Self::Id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    #[must_use]
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavTab {
    Dashboard,
    Trends,
    #[default]
    Studio,
    Calendar,
    Settings,
    About,
}

impl NavTab {
    #[must_use]
    pub const fn label(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::Dashboard, Locale::Id) => "Analisa & Algoritma",
            (Self::Dashboard, Locale::En) => "Analytics & Algorithm",
            (Self::Trends, Locale::Id | Locale::En) => "Trend Radar",
            (Self::Studio, Locale::Id | Locale::En) => "Studio & Auto-Clip",
            (Self::Calendar, Locale::Id) => "Jadwal & Antrean",
            (Self::Calendar, Locale::En) => "Calendar & Queue",
            (Self::Settings, Locale::Id) => "Pengaturan & API",
            (Self::Settings, Locale::En) => "Settings & API",
            (Self::About, Locale::Id) => "Tentang & Update",
            (Self::About, Locale::En) => "About & Updates",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSubTab {
    #[default]
    Accounts,
    AiWhisper,
    Brand,
    Advanced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StudioToolTab {
    #[default]
    Clips,
    Framing,
    Chapters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipBuilderMode {
    #[default]
    Standalone,
    Montage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlatformTarget {
    #[default]
    YouTube,
    YouTubeShorts,
    Instagram,
    TikTok,
    Facebook,
    Threads,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackStatus {
    #[default]
    Idle,
    Paused,
    Playing,
}

impl PlaybackStatus {
    #[must_use]
    pub const fn is_playing(self) -> bool {
        matches!(self, Self::Playing)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum OperationFeedback {
    #[default]
    Idle,
    Busy(String),
    Success(String),
    Error(String),
}

/// Compile-time checked render request separating unvalidated UI drafts from executable jobs.
#[derive(Debug, Clone)]
pub struct RenderJob<State> {
    source_path: PathBuf,
    preset_id: String,
    range: ClipRange,
    crop_mode: VerticalCropMode,
    pan: PanOffset,
    auto_track_face: bool,
    builder_mode: ClipBuilderMode,
    montage_segments: Vec<MontageSegment>,
    montage_crossfade: bool,
    _state: PhantomData<State>,
}

impl RenderJob<Draft> {
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        source_path: PathBuf,
        preset_id: String,
        range: ClipRange,
        crop_mode: VerticalCropMode,
        pan: PanOffset,
        auto_track_face: bool,
        builder_mode: ClipBuilderMode,
        montage_segments: Vec<MontageSegment>,
        montage_crossfade: bool,
    ) -> Self {
        Self {
            source_path,
            preset_id,
            range,
            crop_mode,
            pan,
            auto_track_face,
            builder_mode,
            montage_segments,
            montage_crossfade,
            _state: PhantomData,
        }
    }

    pub fn validate(self) -> Result<RenderJob<Validated>, DomainError> {
        if self.source_path.as_os_str().is_empty() {
            return Err(DomainError::EmptyVideoPath);
        }
        ClipRange::try_new(self.range.start_sec(), self.range.end_sec())?;
        if self.builder_mode == ClipBuilderMode::Montage && self.montage_segments.len() < 2 {
            return Err(DomainError::InsufficientMontageSegments {
                required: 2,
                actual: self.montage_segments.len(),
            });
        }
        Ok(RenderJob {
            source_path: self.source_path,
            preset_id: self.preset_id,
            range: self.range,
            crop_mode: self.crop_mode,
            pan: self.pan,
            auto_track_face: self.auto_track_face,
            builder_mode: self.builder_mode,
            montage_segments: self.montage_segments,
            montage_crossfade: self.montage_crossfade,
            _state: PhantomData,
        })
    }
}

impl RenderJob<Validated> {
    #[must_use]
    pub fn into_preset_and_path(self) -> (PathBuf, ClipPreset) {
        let montage_segments = if self.builder_mode == ClipBuilderMode::Montage {
            Some(self.montage_segments)
        } else {
            None
        };
        let montage_transition = if self.builder_mode == ClipBuilderMode::Montage {
            Some(if self.montage_crossfade {
                "crossfade".to_string()
            } else {
                "cut".to_string()
            })
        } else {
            None
        };
        let preset = ClipPreset {
            id: self.preset_id,
            label: "Iced 9:16 Klip".to_string(),
            start_sec: self.range.start_sec(),
            end_sec: self.range.end_sec(),
            crop_mode: self.crop_mode,
            crop_x_offset: self.pan.value(),
            auto_track_face: self.auto_track_face,
            burn_subtitles: false,
            montage_segments,
            montage_transition,
            ..ClipPreset::default()
        };
        (self.source_path, preset)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn typestate_render_job_rejects_empty_path_or_incomplete_montage() {
        let range = ClipRange::try_new(0.0, 15.0).expect("valid range");
        let empty = RenderJob::new(
            PathBuf::new(),
            "id".into(),
            range,
            VerticalCropMode::Crop,
            PanOffset::CENTER,
            false,
            ClipBuilderMode::Standalone,
            Vec::new(),
            true,
        );
        assert_eq!(empty.validate().unwrap_err(), DomainError::EmptyVideoPath);

        let short_montage = RenderJob::new(
            PathBuf::from("video.mp4"),
            "m".into(),
            range,
            VerticalCropMode::Crop,
            PanOffset::CENTER,
            true,
            ClipBuilderMode::Montage,
            vec![MontageSegment {
                start_sec: 0.0,
                end_sec: 4.0,
                role: "Hook".into(),
                note: String::new(),
            }],
            true,
        );
        assert_eq!(
            short_montage.validate().unwrap_err(),
            DomainError::InsufficientMontageSegments {
                required: 2,
                actual: 1
            }
        );
    }

    #[test]
    fn validated_render_job_produces_complete_core_preset() {
        let range = ClipRange::try_new(4.0, 22.0).expect("valid range");
        let draft = RenderJob::new(
            PathBuf::from("clip.mp4"),
            "preset-1".into(),
            range,
            VerticalCropMode::SplitTopFace,
            PanOffset::clamped(0.4),
            true,
            ClipBuilderMode::Standalone,
            Vec::new(),
            false,
        );
        let validated = draft.validate().expect("valid job");
        let (path, preset) = validated.into_preset_and_path();
        assert_eq!(path, PathBuf::from("clip.mp4"));
        assert_eq!(preset.crop_mode, VerticalCropMode::SplitTopFace);
        assert!((preset.crop_x_offset - 0.4).abs() < 1e-6);
        assert!(preset.auto_track_face);
    }

    #[test]
    fn locale_theme_and_nav_labels_toggle_cleanly() {
        assert_eq!(Locale::Id.toggle(), Locale::En);
        assert_eq!(Locale::En.toggle(), Locale::Id);
        assert_eq!(ThemeMode::Dark.toggle(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.toggle(), ThemeMode::Dark);
        assert_eq!(NavTab::Dashboard.label(Locale::Id), "Analisa & Algoritma");
        assert_eq!(NavTab::Dashboard.label(Locale::En), "Analytics & Algorithm");
        assert!(!PlaybackStatus::Paused.is_playing());
        assert!(PlaybackStatus::Playing.is_playing());
    }
}
