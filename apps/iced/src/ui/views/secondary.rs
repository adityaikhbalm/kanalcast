use crate::application::AppModel;
use crate::domain::{CalendarStatusFilter, Locale};
use crate::ui::app::Message;
use crate::ui::theme::{BadgeTone, CalmPalette, badge, inset_card, kv_row, panel_card, pill_button};
use iced::widget::{column, row, space, text};
use iced::{Alignment, Element, Fill};
use kanalcast_core::models::JobStatus;

pub fn view_trends<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;
    let slots = if !model.telemetry.report.best_slots.is_empty() {
        &model.telemetry.report.best_slots
    } else {
        &model.telemetry.report.industry_best_slots
    };

    let regions = ["ID", "US", "JP", "KR", "GB"];
    let mut region_bar = row![
        text("Region:").size(12).color(p.text_muted),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    for r in regions {
        region_bar = region_bar.push(pill_button(
            r,
            model.trend_region == r,
            mode,
            Message::SelectTrendRegion(r.to_string()),
        ));
    }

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
            badge(format!("Region: {}", model.trend_region), BadgeTone::Accent, mode),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(8);

    for slot in slots.iter().take(8) {
        let label = format!(
            "Slot Trend: {} {:02}:00 ({})",
            slot.weekday_label,
            slot.hour_local,
            slot.platform.display_name()
        );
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
                pill_button(
                    if is_en { "Use" } else { "Pakai" },
                    false,
                    mode,
                    Message::UseSlotInStudio(label),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            mode,
            false,
        ));
    }

    column![
        text("Trend Radar & Format Benchmarks").size(22).color(p.text),
        region_bar.wrap(),
        panel_card(col, mode),
    ]
    .spacing(14)
    .width(Fill)
    .into()
}

pub fn view_calendar<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;

    let mut filter_bar = row![].spacing(8);
    for f in CalendarStatusFilter::ALL {
        filter_bar = filter_bar.push(pill_button(
            f.label(is_en),
            model.calendar_filter == f,
            mode,
            Message::SelectCalendarFilter(f),
        ));
    }

    let filtered: Vec<_> = model
        .telemetry
        .jobs
        .iter()
        .filter(|j| model.calendar_filter.matches_status(j.status))
        .take(16)
        .collect();

    let mut list = column![].spacing(8);
    if filtered.is_empty() {
        list = list.push(
            text(if is_en {
                "No scheduled jobs match this filter."
            } else {
                "Tidak ada jadwal tayang untuk filter ini."
            })
            .size(12)
            .color(p.text_muted),
        );
    } else {
        for job in filtered {
            let tone = match job.status {
                JobStatus::Failed | JobStatus::Cancelled => BadgeTone::Danger,
                JobStatus::Published => BadgeTone::Accent,
                _ => BadgeTone::Amber,
            };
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
                        tone,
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
        filter_bar.wrap(),
        panel_card(list, mode),
    ]
    .spacing(14)
    .width(Fill)
    .into()
}

pub fn view_about<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;

    column![
        text(if is_en {
            "About KanalCast (Iced Native - Opsi 3)"
        } else {
            "Tentang KanalCast (Native Iced - Opsi 3)"
        })
        .size(22)
        .color(p.text),
        panel_card(
            column![
                kv_row("App Version", format!("v{}", env!("CARGO_PKG_VERSION")), mode),
                kv_row("UI Runtime", "Iced 0.14.0 (wgpu MSAA Off, Elm MVU)", mode),
                kv_row(
                    "Architecture",
                    "Shared kanalcast-core Hexagonal Ports + DDD + Typestate + Static Dispatch",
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
