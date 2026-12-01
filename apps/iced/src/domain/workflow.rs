use kanalcast_core::models::{JobStatus, Platform};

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

    #[must_use]
    pub const fn short_code(self) -> &'static str {
        match self {
            Self::Dashboard => "AN",
            Self::Trends => "TR",
            Self::Studio => "ST",
            Self::Calendar => "JD",
            Self::Settings => "PG",
            Self::About => "IN",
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
pub enum StageViewMode {
    #[default]
    Source16x9,
    VerticalFeed9x16,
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
pub enum SubtitlePreset {
    #[default]
    Cobalt,
    Karaoke,
    Amber,
    Box,
    Classic,
}

impl SubtitlePreset {
    pub const ALL: [Self; 5] = [
        Self::Cobalt,
        Self::Karaoke,
        Self::Amber,
        Self::Box,
        Self::Classic,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cobalt => "cobalt",
            Self::Karaoke => "karaoke",
            Self::Amber => "amber",
            Self::Box => "box",
            Self::Classic => "classic",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cobalt => "Cobalt",
            Self::Karaoke => "Karaoke",
            Self::Amber => "Amber",
            Self::Box => "Box",
            Self::Classic => "Classic",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DashboardDataMode {
    #[default]
    Account,
    Industry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlatformFilter {
    #[default]
    All,
    YouTube,
    Instagram,
    TikTok,
    Facebook,
    Threads,
}

impl PlatformFilter {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::YouTube,
        Self::Instagram,
        Self::TikTok,
        Self::Facebook,
        Self::Threads,
    ];

    #[must_use]
    pub const fn label(self, is_en: bool) -> &'static str {
        match self {
            Self::All => {
                if is_en {
                    "All"
                } else {
                    "Semua"
                }
            }
            Self::YouTube => "YouTube",
            Self::Instagram => "IG Reels",
            Self::TikTok => "TikTok",
            Self::Facebook => "Facebook",
            Self::Threads => "Threads",
        }
    }

    #[must_use]
    pub const fn heatmap_key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::YouTube => "youtube",
            Self::Instagram => "instagram",
            Self::TikTok => "tiktok",
            Self::Facebook => "facebook",
            Self::Threads => "threads",
        }
    }

    #[must_use]
    pub const fn matches_platform(self, platform: Platform) -> bool {
        matches!(
            (self, platform),
            (Self::All, _)
                | (Self::YouTube, Platform::Youtube)
                | (Self::Instagram, Platform::Instagram)
                | (Self::TikTok, Platform::Tiktok)
                | (Self::Facebook, Platform::Facebook)
                | (Self::Threads, Platform::Threads)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarStatusFilter {
    #[default]
    All,
    Pending,
    Completed,
    Failed,
}

impl CalendarStatusFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Pending, Self::Completed, Self::Failed];

    #[must_use]
    pub const fn label(self, is_en: bool) -> &'static str {
        match (self, is_en) {
            (Self::All, true) => "All",
            (Self::All, false) => "Semua",
            (Self::Pending, true) => "Pending",
            (Self::Pending, false) => "Menunggu",
            (Self::Completed, true) => "Published",
            (Self::Completed, false) => "Selesai",
            (Self::Failed, true) => "Failed / Cancelled",
            (Self::Failed, false) => "Gagal / Batal",
        }
    }

    #[must_use]
    pub const fn matches_status(self, status: JobStatus) -> bool {
        match self {
            Self::All => true,
            Self::Pending => matches!(
                status,
                JobStatus::Draft
                    | JobStatus::ScheduledNative
                    | JobStatus::ScheduledQueue
                    | JobStatus::Publishing
            ),
            Self::Completed => matches!(status, JobStatus::Published),
            Self::Failed => matches!(status, JobStatus::Failed | JobStatus::Cancelled),
        }
    }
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn locale_theme_filters_and_nav_labels_behave_cleanly() {
        assert_eq!(Locale::Id.toggle(), Locale::En);
        assert_eq!(Locale::En.toggle(), Locale::Id);
        assert_eq!(ThemeMode::Dark.toggle(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.toggle(), ThemeMode::Dark);
        assert_eq!(NavTab::Dashboard.label(Locale::Id), "Analisa & Algoritma");
        assert_eq!(NavTab::Dashboard.label(Locale::En), "Analytics & Algorithm");
        assert!(!PlaybackStatus::Paused.is_playing());
        assert!(PlaybackStatus::Playing.is_playing());
        assert!(PlatformFilter::YouTube.matches_platform(Platform::Youtube));
        assert!(!PlatformFilter::YouTube.matches_platform(Platform::Tiktok));
        assert!(CalendarStatusFilter::Pending.matches_status(JobStatus::ScheduledQueue));
        assert!(!CalendarStatusFilter::Completed.matches_status(JobStatus::Failed));
    }
}
