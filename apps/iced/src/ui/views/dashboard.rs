use crate::application::AppModel;
use crate::domain::{DashboardDataMode, Locale, PlatformFilter, ThemeMode};
use crate::ui::app::Message;
use crate::ui::theme::{BadgeTone, CalmPalette, badge, inset_card, panel_card, pill_button};
use iced::border::Radius;
use iced::widget::{column, container, row, space, text};
use iced::{Alignment, Background, Border, Element, Fill, Length};
use kanalcast_core::models::JobStatus;

pub fn view<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;
    let report = &model.telemetry.report;

    let total_views: u64 = report
        .platform_summaries
        .iter()
        .filter(|s| model.dashboard_platform.matches_platform(s.platform))
        .map(|s| s.total_views)
        .sum();
    let total_posts: usize = report
        .platform_summaries
        .iter()
        .filter(|s| model.dashboard_platform.matches_platform(s.platform))
        .map(|s| s.tracked_posts)
        .sum();
    let watch_hours: f64 = report
        .platform_summaries
        .iter()
        .filter(|s| model.dashboard_platform.matches_platform(s.platform))
        .map(|s| s.total_watch_hours)
        .sum();
    let queued_jobs = model
        .telemetry
        .jobs
        .iter()
        .filter(|j| {
            matches!(
                j.status,
                JobStatus::ScheduledQueue | JobStatus::ScheduledNative | JobStatus::Publishing
            )
        })
        .count();

    let header = row![
        column![
            text(if is_en {
                "Analytics & Algorithm Intelligence"
            } else {
                "Analisa & Kecerdasan Algoritma"
            })
            .size(22)
            .color(p.text),
            text(if is_en {
                "Multi-platform channel telemetry backed by SQLite & Industry Research 2025-2026."
            } else {
                "Telemetri kanal lintas platform dari SQLite & Riset Industri 2025-2026."
            })
            .size(13)
            .color(p.text_muted),
        ]
        .spacing(4),
        space().width(Fill),
        pill_button(
            if is_en { "Own Account" } else { "Akun Sendiri" },
            model.dashboard_data_mode == DashboardDataMode::Account,
            mode,
            Message::SelectDashboardDataMode(DashboardDataMode::Account),
        ),
        pill_button(
            if is_en { "Industry 2025-2026" } else { "Riset Industri" },
            model.dashboard_data_mode == DashboardDataMode::Industry,
            mode,
            Message::SelectDashboardDataMode(DashboardDataMode::Industry),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut filter_row = row![].spacing(6);
    for pf in PlatformFilter::ALL {
        filter_row = filter_row.push(pill_button(
            pf.label(is_en),
            model.dashboard_platform == pf,
            mode,
            Message::SelectDashboardPlatform(pf),
        ));
    }

    let kpi_row = row![
        kpi_card(
            if is_en { "Channel Health" } else { "Skor Kesehatan Kanal" },
            format!("{}/100", report.overall_health_score),
            format!("Mode: {}", report.data_mode),
            p.accent,
            mode,
        ),
        kpi_card(
            if is_en { "Total Views" } else { "Total Tayangan" },
            total_views.to_string(),
            format!("{total_posts} tracked posts"),
            p.text,
            mode,
        ),
        kpi_card(
            if is_en { "Watch Time" } else { "Jam Tonton" },
            format!("{watch_hours:.1} h"),
            format!("TZ: {}", report.timezone),
            p.amber,
            mode,
        ),
        kpi_card(
            if is_en { "Active Queue" } else { "Antrean Aktif" },
            queued_jobs.to_string(),
            if is_en { "Scheduled posts" } else { "Jadwal terantre" }.to_string(),
            p.accent,
            mode,
        ),
    ]
    .spacing(12)
    .width(Fill);

    let pf_key = model.dashboard_platform.heatmap_key();
    let (matrix, matrix_source): (&[Vec<f64>], String) = match model.dashboard_data_mode {
        DashboardDataMode::Industry => {
            if let Some(m) = report.industry_heatmaps.get(pf_key) {
                (
                    m.as_slice(),
                    report
                        .industry_heatmap_sources
                        .get(pf_key)
                        .cloned()
                        .unwrap_or_else(|| "Buffer / Sprout Social / Hootsuite 2025-2026".into()),
                )
            } else {
                (&report.heatmap_wib, "Local timezone fallback".to_string())
            }
        }
        DashboardDataMode::Account => {
            if let Some(m) = report.platform_heatmaps.get(pf_key) {
                (
                    m.as_slice(),
                    report
                        .platform_heatmap_sources
                        .get(pf_key)
                        .cloned()
                        .unwrap_or_else(|| "Own synced SQLite channel metrics".into()),
                )
            } else {
                (&report.heatmap_wib, "Own synced SQLite channel metrics".to_string())
            }
        }
    };

    let day_labels = if is_en {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    } else {
        ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"]
    };

    let heatmap_card = panel_card(
        column![
            row![
                column![
                    text(if is_en {
                        "7x24 Audience Activity Heatmap"
                    } else {
                        "Peta Panas Aktivitas Penonton (7x24 Jam)"
                    })
                    .size(15)
                    .color(p.text),
                    text(matrix_source).size(11).color(p.text_muted),
                ]
                .spacing(2),
                space().width(Fill),
                heatmap_legend(is_en, mode),
            ]
            .align_y(Alignment::Center),
            render_heatmap(matrix, day_labels, mode),
        ]
        .spacing(10),
        mode,
    );

    // Best Slots Row (quick actionable slots with "Gunakan di Studio")
    let slots = match model.dashboard_data_mode {
        DashboardDataMode::Account if !report.best_slots.is_empty() => &report.best_slots,
        _ => &report.industry_best_slots,
    };
    let mut best_row = row![].spacing(10).width(Fill);
    for slot in slots
        .iter()
        .filter(|s| model.dashboard_platform.matches_platform(s.platform))
        .take(3)
    {
        let summary = format!(
            "Slot optimal: {} {:02}:00 WIB ({})",
            slot.weekday_label,
            slot.hour_local,
            slot.platform.display_name()
        );
        best_row = best_row.push(panel_card(
            column![
                row![
                    badge(slot.platform.display_name(), BadgeTone::Accent, mode),
                    space().width(Fill),
                    badge(format!("{:.0}", slot.score * 100.0), BadgeTone::Amber, mode),
                ],
                text(format!("{} {:02}:00", slot.weekday_label, slot.hour_local))
                    .size(16)
                    .color(p.text),
                text(slot.source.clone())
                    .size(11)
                    .color(p.text_muted)
                    .wrapping(text::Wrapping::WordOrGlyph),
                pill_button(
                    if is_en { "Use in Studio" } else { "Gunakan di Studio" },
                    false,
                    mode,
                    Message::UseSlotInStudio(summary),
                ),
            ]
            .spacing(6),
            mode,
        ));
    }

    let mut summaries_col = column![
        text(if is_en {
            "Platform Breakdown"
        } else {
            "Ringkasan Per Platform"
        })
        .size(15)
        .color(p.text)
    ]
    .spacing(8);

    for sum in &report.platform_summaries {
        summaries_col = summaries_col.push(inset_card(
            row![
                text(sum.platform.display_name()).size(12).color(p.text),
                space().width(Fill),
                text(format!(
                    "{} posts | {} views | {:.1}% eng",
                    sum.tracked_posts, sum.total_views, sum.avg_engagement_rate
                ))
                .size(12)
                .color(p.text_secondary),
            ]
            .align_y(Alignment::Center),
            mode,
            false,
        ));
    }

    let mut diag_col = column![
        text(if is_en {
            "Algorithm Diagnostics"
        } else {
            "Temuan & Saran Algoritma"
        })
        .size(15)
        .color(p.text)
    ]
    .spacing(8);

    if report.diagnostics.is_empty() {
        diag_col = diag_col.push(
            text(if is_en {
                "No diagnostics yet."
            } else {
                "Belum ada temuan diagnostik."
            })
            .size(12)
            .color(p.text_muted),
        );
    } else {
        for diag in report.diagnostics.iter().take(4) {
            diag_col = diag_col.push(inset_card(
                column![
                    row![
                        badge(diag.severity.clone(), BadgeTone::Accent, mode),
                        text(diag.metric.clone()).size(12).color(p.text),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(diag.summary.clone())
                        .size(12)
                        .color(p.text_secondary)
                        .wrapping(text::Wrapping::WordOrGlyph),
                    text(diag.action.clone())
                        .size(12)
                        .color(p.accent)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(4),
                mode,
                false,
            ));
        }
    }

    let bottom_row = row![
        panel_card(summaries_col, mode).width(Fill),
        panel_card(diag_col, mode).width(Fill),
    ]
    .spacing(12)
    .width(Fill);

    column![header, filter_row.wrap(), kpi_row, heatmap_card, best_row, bottom_row]
        .spacing(14)
        .width(Fill)
        .into()
}

fn kpi_card<'a>(
    label: impl Into<String>,
    value: impl Into<String>,
    sub: impl Into<String>,
    value_color: iced::Color,
    mode: ThemeMode,
) -> Element<'a, Message> {
    let p = CalmPalette::for_mode(mode);
    panel_card(
        column![
            text(label.into()).size(12).color(p.text_muted),
            text(value.into()).size(22).color(value_color),
            text(sub.into()).size(11).color(p.text_secondary),
        ]
        .spacing(4),
        mode,
    )
    .width(Fill)
    .into()
}

fn heatmap_legend<'a>(is_en: bool, mode: ThemeMode) -> Element<'a, Message> {
    let p = CalmPalette::for_mode(mode);
    let mut r = row![
        text(if is_en { "Quiet" } else { "Sepi" })
            .size(10)
            .color(p.text_muted),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    for c in p.heatmap {
        r = r.push(
            container(space().width(11).height(11)).style(move |_| container::Style {
                background: Some(Background::Color(c)),
                border: Border {
                    color: iced::Color::TRANSPARENT,
                    width: 0.0,
                    radius: Radius::from(2.0),
                },
                ..Default::default()
            }),
        );
    }
    r = r.push(
        text(if is_en { "Peak" } else { "Puncak" })
            .size(10)
            .color(p.text_muted),
    );
    r.into()
}

fn render_heatmap<'a>(
    matrix: &[Vec<f64>],
    days: [&'static str; 7],
    mode: ThemeMode,
) -> Element<'a, Message> {
    let p = CalmPalette::for_mode(mode);
    if matrix.is_empty() {
        return text("0x24 matrix").size(12).color(p.text_muted).into();
    }

    let max_val = matrix
        .iter()
        .flat_map(|r| r.iter())
        .copied()
        .fold(0.0_f64, f64::max)
        .max(0.001);

    let mut hour_header = row![container(space().width(Length::Fixed(34.0))).width(34)]
        .spacing(4)
        .width(Fill);
    for h in 0..24 {
        let lbl = if h % 2 == 0 {
            format!("{h:02}")
        } else {
            String::new()
        };
        hour_header = hour_header.push(container(text(lbl).size(9).color(p.text_muted)).width(Fill));
    }

    let mut grid = column![hour_header].spacing(4);
    for (d_idx, row_vals) in matrix.iter().enumerate().take(7) {
        let mut cells = row![
            container(text(days[d_idx]).size(11).color(p.text_muted)).width(34)
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .width(Fill);

        for &val in row_vals.iter().take(24) {
            let ratio = (val / max_val).clamp(0.0, 1.0);
            let bucket = if ratio <= 0.05 {
                0
            } else if ratio <= 0.25 {
                1
            } else if ratio <= 0.50 {
                2
            } else if ratio <= 0.75 {
                3
            } else {
                4
            };
            let cell_color = p.heatmap[bucket];
            cells = cells.push(
                container(space().width(Fill).height(18))
                    .width(Fill)
                    .style(move |_| container::Style {
                        background: Some(Background::Color(cell_color)),
                        border: Border {
                            color: iced::Color::TRANSPARENT,
                            width: 0.0,
                            radius: Radius::from(3.0),
                        },
                        ..Default::default()
                    }),
            );
        }
        grid = grid.push(cells);
    }
    grid.into()
}
