use crate::application::AppModel;
use crate::domain::{Locale, ThemeMode};
use crate::ui::app::Message;
use crate::ui::theme::{BadgeTone, CalmPalette, badge, inset_card, panel_card};
use iced::border::Radius;
use iced::widget::{column, container, row, space, text};
use iced::{Alignment, Background, Border, Element, Fill};

pub fn view<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;
    let report = &model.telemetry.report;

    let total_views: u64 = report.platform_summaries.iter().map(|s| s.total_views).sum();
    let total_posts: usize = report
        .platform_summaries
        .iter()
        .map(|s| s.tracked_posts)
        .sum();
    let watch_hours: f64 = report
        .platform_summaries
        .iter()
        .map(|s| s.total_watch_hours)
        .sum();

    let header = column![
        text(if is_en {
            "Analytics & Algorithm Intelligence"
        } else {
            "Analisa & Kecerdasan Algoritma"
        })
        .size(22)
        .color(p.text),
        text(if is_en {
            "Multi-platform channel telemetry backed by SQLite & Industry Research benchmarks."
        } else {
            "Telemetri kanal lintas platform dari SQLite & riset jam tayang optimal."
        })
        .size(13)
        .color(p.text_muted),
    ]
    .spacing(4);

    let kpi_row = row![
        kpi_card(
            if is_en {
                "Channel Health"
            } else {
                "Skor Kesehatan Kanal"
            },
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
    ]
    .spacing(12)
    .width(Fill);

    let matrix = if !report.heatmap_wib.is_empty() {
        &report.heatmap_wib
    } else if let Some(ind) = report.industry_heatmaps.get("all") {
        ind
    } else {
        &report.heatmap_wib
    };

    let day_labels = if is_en {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    } else {
        ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"]
    };

    let heatmap_card = panel_card(
        column![
            row![
                text(if is_en {
                    "7x24 Audience Activity Heatmap"
                } else {
                    "Peta Panas Aktivitas Penonton (7x24 Jam)"
                })
                .size(15)
                .color(p.text),
                space().width(Fill),
                badge("Calm Cobalt Scale", BadgeTone::Accent, mode),
            ]
            .align_y(Alignment::Center),
            render_heatmap(matrix, day_labels, mode),
        ]
        .spacing(10),
        mode,
    );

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

    column![header, kpi_row, heatmap_card, bottom_row]
        .spacing(16)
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

    let mut grid = column![].spacing(4);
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
