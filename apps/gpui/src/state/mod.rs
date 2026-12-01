pub mod studio;

use crate::theme::ThemeMode;
use kanalcast_core::analytics::build_algorithm_report;
use kanalcast_core::config::{AppConfig, SecretStore, db_path};
use kanalcast_core::db::Database;
use kanalcast_core::media::MediaEngine;
use kanalcast_core::models::{AlgorithmReport, PlatformCredentialStatus, ScheduledJob};
use std::sync::Arc;
use studio::StudioState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    Id,
    En,
}

impl Locale {
    pub fn label(self) -> &'static str {
        match self {
            Self::Id => "ID",
            Self::En => "EN",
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSubTab {
    #[default]
    Accounts,
    AiWhisper,
    Brand,
    Advanced,
}

pub struct AppStore {
    pub config: AppConfig,
    pub db: Option<Arc<Database>>,
    pub media: MediaEngine,
    pub theme_mode: ThemeMode,
    pub locale: Locale,
    pub active_tab: NavTab,
    pub settings_subtab: SettingsSubTab,
    pub studio: StudioState,
    pub report: AlgorithmReport,
    pub jobs: Vec<ScheduledJob>,
    pub credentials: Vec<PlatformCredentialStatus>,
    pub ffmpeg_version: Option<String>,
}

impl AppStore {
    pub fn initialize() -> Self {
        let config = AppConfig::load().unwrap_or_default();
        let locale = if config.ui_language.eq_ignore_ascii_case("en") {
            Locale::En
        } else {
            Locale::Id
        };
        let media = MediaEngine::from_config(&config);
        let ffmpeg_version = media.check_ffmpeg().ok();

        let db = db_path()
            .ok()
            .and_then(|p| Database::open(&p).ok())
            .map(Arc::new);

        let snapshots = db
            .as_ref()
            .and_then(|d| d.latest_metrics(None).ok())
            .unwrap_or_default();
        let report = build_algorithm_report(&snapshots, &config.timezone);
        let jobs = db
            .as_ref()
            .and_then(|d| d.list_jobs(None).ok())
            .unwrap_or_default();
        let credentials = SecretStore::status_report(&config);

        let mut studio = StudioState::default();
        if let Some(first_proj) = db
            .as_ref()
            .and_then(|d| d.list_projects().ok())
            .and_then(|list| list.into_iter().next())
        {
            studio.apply_imported_project(first_proj, &config);
        }

        Self {
            config,
            db,
            media,
            theme_mode: ThemeMode::Dark,
            locale,
            active_tab: NavTab::Studio,
            settings_subtab: SettingsSubTab::Accounts,
            studio,
            report,
            jobs,
            credentials,
            ffmpeg_version,
        }
    }

    pub fn set_tab(&mut self, tab: NavTab) {
        self.active_tab = tab;
    }

    pub fn toggle_theme(&mut self) -> ThemeMode {
        self.theme_mode = self.theme_mode.toggle();
        self.theme_mode
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
        self.config.ui_language = locale.label().to_ascii_lowercase();
    }

    pub fn set_settings_subtab(&mut self, subtab: SettingsSubTab) {
        self.settings_subtab = subtab;
    }

    pub fn refresh_telemetry(&mut self) {
        self.credentials = SecretStore::status_report(&self.config);
        self.ffmpeg_version = self.media.check_ffmpeg().ok();
        if let Some(ref db) = self.db {
            if let Ok(jobs) = db.list_jobs(None) {
                self.jobs = jobs;
            }
            if let Ok(snaps) = db.latest_metrics(None) {
                self.report = build_algorithm_report(&snaps, &self.config.timezone);
            }
        }
    }
}

pub fn nav_label(tab: NavTab, locale: Locale) -> &'static str {
    match (tab, locale) {
        (NavTab::Dashboard, Locale::Id) => "Analisa & Algoritma",
        (NavTab::Dashboard, Locale::En) => "Analytics & Algorithm",
        (NavTab::Trends, Locale::Id) => "Trend Radar",
        (NavTab::Trends, Locale::En) => "Trend Radar",
        (NavTab::Studio, Locale::Id) => "Studio & Auto-Clip",
        (NavTab::Studio, Locale::En) => "Studio & Auto-Clip",
        (NavTab::Calendar, Locale::Id) => "Jadwal & Antrean",
        (NavTab::Calendar, Locale::En) => "Calendar & Queue",
        (NavTab::Settings, Locale::Id) => "Pengaturan & API",
        (NavTab::Settings, Locale::En) => "Settings & API",
        (NavTab::About, Locale::Id) => "Tentang & Update",
        (NavTab::About, Locale::En) => "About & Updates",
    }
}
