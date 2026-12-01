use crate::application::AppModel;
use crate::domain::{Locale, OperationFeedback, SettingsSubTab};
use crate::ui::app::Message;
use crate::ui::theme::{
    BadgeTone, CalmPalette, badge, input_style, inset_card, kv_row, panel_card, pill_button,
    primary_button,
};
use iced::widget::{column, container, row, space, text, text_input};
use iced::{Alignment, Element, Fill};

pub fn view<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;

    let subtabs = [
        (
            SettingsSubTab::Accounts,
            if is_en { "Accounts & OAuth" } else { "Akun & OAuth" },
        ),
        (
            SettingsSubTab::AiWhisper,
            if is_en { "AI & Whisper" } else { "AI & Transkripsi" },
        ),
        (
            SettingsSubTab::Brand,
            if is_en { "Brand & Channel" } else { "Merek & Kanal" },
        ),
        (
            SettingsSubTab::Advanced,
            if is_en { "Advanced & System" } else { "Lanjutan & Sistem" },
        ),
    ];

    let header = row![
        column![
            text(if is_en {
                "Settings & Secure Credentials"
            } else {
                "Pengaturan & Kredensial Aman"
            })
            .size(22)
            .color(p.text),
            text(if is_en {
                "Validates and persists to config.toml + reads OS Keyring via kanalcast-core."
            } else {
                "Memvalidasi & menyimpan ke config.toml + membaca OS Keyring lewat kanalcast-core."
            })
            .size(13)
            .color(p.text_muted),
        ]
        .spacing(4),
        space().width(Fill),
        primary_button(
            if model.settings_draft.dirty {
                if is_en { "Save Settings*" } else { "Simpan Pengaturan*" }
            } else if is_en {
                "Save Settings"
            } else {
                "Simpan Pengaturan"
            },
            mode,
            Message::SaveSettings,
        ),
    ]
    .align_y(Alignment::Center);

    let mut tabs_row = row![].spacing(8);
    for (tab, label) in subtabs {
        tabs_row = tabs_row.push(pill_button(
            label,
            model.settings_subtab == tab,
            mode,
            Message::SelectSettingsSubTab(tab),
        ));
    }
    let tabs_bar = container(tabs_row.wrap())
        .width(Fill)
        .padding(8)
        .style(move |_| iced::widget::container::Style {
            background: Some(iced::Background::Color(p.bg_surface)),
            border: iced::Border {
                color: p.border,
                width: 1.0,
                radius: iced::border::Radius::from(10.0),
            },
            ..Default::default()
        });

    let feedback_el: Option<Element<'a, Message>> = match &model.settings_feedback {
        OperationFeedback::Idle => None,
        OperationFeedback::Busy(msg) => Some(badge(msg.clone(), BadgeTone::Amber, mode)),
        OperationFeedback::Success(msg) => Some(badge(msg.clone(), BadgeTone::Accent, mode)),
        OperationFeedback::Error(msg) => Some(badge(msg.clone(), BadgeTone::Danger, mode)),
    };

    let body = match model.settings_subtab {
        SettingsSubTab::Accounts => render_accounts(model, is_en),
        SettingsSubTab::AiWhisper => render_ai(model, is_en),
        SettingsSubTab::Brand => render_brand(model, is_en),
        SettingsSubTab::Advanced => render_advanced(model, is_en),
    };

    let mut col = column![header, tabs_bar].spacing(14).width(Fill);
    if let Some(fb) = feedback_el {
        col = col.push(fb);
    }
    col.push(body).into()
}

fn render_accounts<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let ready_count = model
        .telemetry
        .credentials
        .iter()
        .filter(|c| c.configured && c.has_token)
        .count();

    let mut list = column![
        row![
            text(if is_en {
                "Platform OAuth & Token Status (OS Keyring)"
            } else {
                "Status OAuth & Token Platform (OS Keyring)"
            })
            .size(15)
            .color(p.text),
            space().width(Fill),
            badge(
                format!("{ready_count}/{} Active", model.telemetry.credentials.len()),
                BadgeTone::Accent,
                mode,
            ),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(8);

    for cred in &model.telemetry.credentials {
        let tone = if cred.configured && cred.has_token {
            BadgeTone::Accent
        } else if cred.configured {
            BadgeTone::Amber
        } else {
            BadgeTone::Neutral
        };
        list = list.push(inset_card(
            row![
                column![
                    text(cred.platform.clone()).size(13).color(p.text),
                    text(cred.details.clone())
                        .size(11)
                        .color(p.text_muted)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(2),
                space().width(Fill),
                badge(
                    cred.token_lifecycle
                        .clone()
                        .unwrap_or_else(|| cred.mode.clone()),
                    tone,
                    mode,
                ),
            ]
            .align_y(Alignment::Center),
            mode,
            false,
        ));
    }

    panel_card(list, mode).into()
}

fn render_ai<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let cfg = &model.telemetry.config;
    let draft = &model.settings_draft;

    panel_card(
        column![
            text(if is_en {
                "LLM, Whisper & ONNX Vision Engine"
            } else {
                "Mesin AI LLM, Whisper & Vision ONNX"
            })
            .size(15)
            .color(p.text),
            kv_row("LLM Provider", cfg.llm_provider.clone(), mode),
            kv_row("LLM Model", cfg.llm_model.clone(), mode),
            kv_row("Whisper Mode", cfg.whisper_mode.clone(), mode),
            kv_row("Whisper Offline Model", cfg.whisper_offline_model.clone(), mode),
            row![
                text("ONNX Subject Mode:").size(12).color(p.text_muted),
                pill_button(
                    "auto",
                    draft.vision_subject_mode == "auto",
                    mode,
                    Message::SelectSettingsVisionMode("auto".to_string()),
                ),
                pill_button(
                    "human_animal",
                    draft.vision_subject_mode == "human_animal",
                    mode,
                    Message::SelectSettingsVisionMode("human_animal".to_string()),
                ),
                pill_button(
                    "anime_character",
                    draft.vision_subject_mode == "anime_character",
                    mode,
                    Message::SelectSettingsVisionMode("anime_character".to_string()),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap(),
            row![
                text("ONNX Model Tier:").size(12).color(p.text_muted),
                pill_button(
                    "light",
                    draft.vision_model_tier == "light",
                    mode,
                    Message::SelectSettingsVisionTier("light".to_string()),
                ),
                pill_button(
                    "medium",
                    draft.vision_model_tier == "medium",
                    mode,
                    Message::SelectSettingsVisionTier("medium".to_string()),
                ),
                pill_button(
                    "heavy",
                    draft.vision_model_tier == "heavy",
                    mode,
                    Message::SelectSettingsVisionTier("heavy".to_string()),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text("Auto-Whisper on Import:").size(12).color(p.text_muted),
                pill_button(
                    if draft.auto_whisper_on_import { "Enabled" } else { "Disabled" },
                    draft.auto_whisper_on_import,
                    mode,
                    Message::ToggleSettingsAutoWhisper,
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(8),
        mode,
    )
    .into()
}

fn render_brand<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let draft = &model.settings_draft;

    panel_card(
        column![
            row![
                text(if is_en {
                    "Channel Defaults & Timezone"
                } else {
                    "Preferensi Kanal & Zona Waktu"
                })
                .size(15)
                .color(p.text),
                space().width(Fill),
                pill_button(
                    format!("Theme: {}", mode.label()),
                    true,
                    mode,
                    Message::ToggleTheme,
                ),
            ]
            .align_y(Alignment::Center),
            row![
                text("Timezone (IANA):").size(12).color(p.text_muted),
                pill_button(
                    "WIB",
                    draft.timezone == "Asia/Jakarta",
                    mode,
                    Message::UpdateSettingsTimezone("Asia/Jakarta".into()),
                ),
                pill_button(
                    "WITA",
                    draft.timezone == "Asia/Makassar",
                    mode,
                    Message::UpdateSettingsTimezone("Asia/Makassar".into()),
                ),
                pill_button(
                    "WIT",
                    draft.timezone == "Asia/Jayapura",
                    mode,
                    Message::UpdateSettingsTimezone("Asia/Jayapura".into()),
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text_input("Asia/Jakarta", &draft.timezone)
                .on_input(Message::UpdateSettingsTimezone)
                .padding(8)
                .size(12)
                .style(input_style(mode)),
            row![
                text("Trend Default Region:").size(12).color(p.text_muted),
                for_region_pill("ID", &draft.trend_default_region, mode),
                for_region_pill("US", &draft.trend_default_region, mode),
                for_region_pill("JP", &draft.trend_default_region, mode),
                for_region_pill("KR", &draft.trend_default_region, mode),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text(if is_en { "Default Tags:" } else { "Tag Bawaan:" })
                .size(12)
                .color(p.text_muted),
            text_input("edukasi, tutorial, kreator", &draft.brand_default_tags)
                .on_input(Message::UpdateSettingsBrandTags)
                .padding(8)
                .size(12)
                .style(input_style(mode)),
        ]
        .spacing(8),
        mode,
    )
    .into()
}

fn for_region_pill<'a>(
    code: &'static str,
    active_code: &str,
    mode: crate::domain::ThemeMode,
) -> iced::widget::Button<'a, Message> {
    pill_button(
        code,
        active_code == code,
        mode,
        Message::SelectSettingsTrendRegion(code.to_string()),
    )
}

fn render_advanced<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let cfg = &model.telemetry.config;
    let draft = &model.settings_draft;

    panel_card(
        column![
            row![
                text(if is_en {
                    "Paths, FFmpeg & Runtime Telemetry"
                } else {
                    "Jalur Biner, FFmpeg & Sistem"
                })
                .size(15)
                .color(p.text),
                space().width(Fill),
                pill_button(
                    if is_en { "Refresh" } else { "Muat Ulang" },
                    false,
                    mode,
                    Message::RefreshTelemetry,
                ),
            ]
            .align_y(Alignment::Center),
            kv_row("FFmpeg Binary", cfg.ffmpeg_bin.clone(), mode),
            kv_row("FFprobe Binary", cfg.ffprobe_bin.clone(), mode),
            kv_row(
                "FFmpeg Version",
                model
                    .telemetry
                    .ffmpeg_version
                    .clone()
                    .unwrap_or_else(|| "Not detected".to_string()),
                mode,
            ),
            row![
                text("TikTok Post Mode:").size(12).color(p.text_muted),
                pill_button(
                    draft.tiktok_post_mode.clone(),
                    draft.tiktok_post_mode == "DIRECT_POST",
                    mode,
                    Message::ToggleSettingsTikTokMode,
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            kv_row(
                "Cloudflare R2 Bucket",
                if cfg.r2_bucket.is_empty() {
                    "(unset)".to_string()
                } else {
                    cfg.r2_bucket.clone()
                },
                mode,
            ),
        ]
        .spacing(8),
        mode,
    )
    .into()
}
