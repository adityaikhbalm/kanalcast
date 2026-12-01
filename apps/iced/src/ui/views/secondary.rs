use crate::application::AppModel;
use crate::domain::Locale;
use crate::ui::app::Message;
use crate::ui::theme::{BadgeTone, CalmPalette, badge, inset_card, kv_row, panel_card, pill_button};
use iced::widget::{column, row, space, text};
use iced::{Alignment, Element, Fill};

pub fn view_trends<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;
    let slots = if !model.telemetry.report.best_slots.is_empty() {
        &model.telemetry.report.best_slots
    } else {
        &model.telemetry.report.industry_best_slots
    };

    let mut col = column![
        row![
            text(if is_en {
                "Recommended Local Publishing Slots"
            } else {
                "Rekomendasi Jam Upload Lokal Terbaik"
            })
            .size(15)
            .color(p.text),
            space().width(Fill),
            badge(
                format!("Region: {}", model.telemetry.config.trend_default_region),
                BadgeTone::Accent,
                mode,
            ),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(8);

    for slot in slots.iter().take(6) {
        col = col.push(inset_card(
            row![
                column![
                    text(format!(
                        "{} {:02}:00 ({})",
                        slot.weekday_label,
                        slot.hour_local,
                        slot.platform.display_name()
                    ))
                    .size(13)
                    .color(p.text),
                    text(slot.source.clone())
                        .size(11)
                        .color(p.text_muted)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(2),
                space().width(Fill),
                badge(format!("Score {:.0}", slot.score * 100.0), BadgeTone::Accent, mode),
            ]
            .align_y(Alignment::Center),
            mode,
            false,
        ));
    }

    column![
        text("Trend Radar & Format Benchmarks").size(22).color(p.text),
        panel_card(col, mode),
    ]
    .spacing(16)
    .width(Fill)
    .into()
}

pub fn view_calendar<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;

    let mut list = column![].spacing(8);
    if model.telemetry.jobs.is_empty() {
        list = list.push(
            text(if is_en {
                "No scheduled jobs queued in local SQLite."
            } else {
                "Belum ada antrean jadwal tersimpan di SQLite lokal."
            })
            .size(12)
            .color(p.text_muted),
        );
    } else {
        for job in model.telemetry.jobs.iter().take(12) {
            list = list.push(inset_card(
                row![
                    column![
                        text(format!("{} | {}", job.platform.display_name(), job.status.as_str()))
                            .size(13)
                            .color(p.text),
                        text(format!("Scheduled: {}", job.scheduled_for.format("%Y-%m-%d %H:%M UTC")))
                            .size(11)
                            .color(p.text_muted),
                    ]
                    .spacing(2),
                    space().width(Fill),
                    badge(
                        job.error_message
                            .clone()
                            .unwrap_or_else(|| job.status.as_str().to_string()),
                        if job.error_message.is_some() {
                            BadgeTone::Danger
                        } else {
                            BadgeTone::Accent
                        },
                        mode,
                    ),
                ]
                .align_y(Alignment::Center),
                mode,
                false,
            ));
        }
    }

    column![
        row![
            text(if is_en {
                "Publishing Calendar & Queue"
            } else {
                "Jadwal Tayang & Antrean Publish"
            })
            .size(22)
            .color(p.text),
            space().width(Fill),
            pill_button(
                if is_en { "Reload SQLite" } else { "Muat Ulang SQLite" },
                false,
                mode,
                Message::RefreshTelemetry,
            ),
        ]
        .align_y(Alignment::Center),
        panel_card(list, mode),
    ]
    .spacing(16)
    .width(Fill)
    .into()
}

pub fn view_about<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;

    column![
        text(if is_en {
            "About KanalCast (Iced Native Spike - Uji B)"
        } else {
            "Tentang KanalCast (Spike Native Iced - Uji B)"
        })
        .size(22)
        .color(p.text),
        panel_card(
            column![
                kv_row("App Version", format!("v{}", env!("CARGO_PKG_VERSION")), mode),
                kv_row("UI Runtime", "Iced 0.14.0 (wgpu DX12 / Vulkan, Elm MVU)", mode),
                kv_row(
                    "Architecture",
                    "Clean Architecture + Hexagonal Ports + DDD + Typestate + Static Dispatch",
                    mode,
                ),
                kv_row(
                    "Shared Backend Engine",
                    "kanalcast-core (FFmpeg, Whisper, ONNX, SQLite, Keyring, OAuth)",
                    mode,
                ),
                kv_row("Theme Design System", "Calm Cobalt Dark & Light", mode),
                kv_row(
                    "FFmpeg Health",
                    model
                        .telemetry
                        .ffmpeg_version
                        .clone()
                        .unwrap_or_else(|| "Not detected on PATH".to_string()),
                    mode,
                ),
            ]
            .spacing(4),
            mode,
        ),
    ]
    .spacing(16)
    .width(Fill)
    .into()
}
