use crate::application::AppModel;
use crate::domain::{Locale, SettingsSubTab};
use crate::ui::app::Message;
use crate::ui::theme::{BadgeTone, CalmPalette, badge, inset_card, kv_row, panel_card, pill_button};
use iced::widget::{column, container, row, space, text};
use iced::{Alignment, Element, Fill};

pub fn view<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;
    let cfg = &model.telemetry.config;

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

    let header = column![
        text(if is_en {
            "Settings & Secure Credentials"
        } else {
            "Pengaturan & Kredensial Aman"
        })
        .size(22)
        .color(p.text),
        text(if is_en {
            "Reads directly from config.toml and OS Keyring via kanalcast-core."
        } else {
            "Membaca langsung dari config.toml dan OS Keyring lewat kanalcast-core."
        })
        .size(13)
        .color(p.text_muted),
    ]
    .spacing(4);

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

    let body = match model.settings_subtab {
        SettingsSubTab::Accounts => render_accounts(model, is_en),
        SettingsSubTab::AiWhisper => render_ai(cfg, mode, is_en),
        SettingsSubTab::Brand => render_brand(model, is_en),
        SettingsSubTab::Advanced => render_advanced(model, is_en),
    };

    column![header, tabs_bar, body]
        .spacing(16)
        .width(Fill)
        .into()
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

fn render_ai<'a>(
    cfg: &kanalcast_core::AppConfig,
    mode: crate::domain::ThemeMode,
    is_en: bool,
) -> Element<'a, Message> {
    let p = CalmPalette::for_mode(mode);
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
            kv_row("ONNX Subject Mode", cfg.vision_subject_mode.clone(), mode),
            kv_row("ONNX Model Tier", cfg.vision_model_tier.clone(), mode),
            kv_row(
                "Auto-Whisper on Import",
                if cfg.auto_whisper_on_import { "Enabled" } else { "Disabled" },
                mode,
            ),
        ]
        .spacing(4),
        mode,
    )
    .into()
}

fn render_brand<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let cfg = &model.telemetry.config;

    panel_card(
        column![
            row![
                text(if is_en {
                    "Channel Defaults & Theme"
                } else {
                    "Preferensi Kanal & Tema"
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
            kv_row("UI Language", model.locale.label(), mode),
            kv_row("Audience Timezone", cfg.timezone.clone(), mode),
            kv_row("Trend Region", cfg.trend_default_region.clone(), mode),
            kv_row(
                "YouTube Category ID",
                cfg.youtube_default_category_id.clone(),
                mode,
            ),
            kv_row(
                "Brand Default Tags",
                if cfg.brand_default_tags.is_empty() {
                    "(not configured)".to_string()
                } else {
                    cfg.brand_default_tags.clone()
                },
                mode,
            ),
        ]
        .spacing(4),
        mode,
    )
    .into()
}

fn render_advanced<'a>(model: &'a AppModel, is_en: bool) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let cfg = &model.telemetry.config;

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
            kv_row("TikTok Post Mode", cfg.tiktok_post_mode.clone(), mode),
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
        .spacing(4),
        mode,
    )
    .into()
}
