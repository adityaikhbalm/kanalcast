use super::helpers::{inset_card, panel_card, tag_badge};
use crate::state::{AppStore, Locale};
use crate::theme::Palette;
use gpui::*;
use gpui_component::StyledExt;

const WEEKDAYS_ID: [&str; 7] = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];
const WEEKDAYS_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn render_dashboard(store: &AppStore, p: &Palette) -> impl IntoElement {
    let is_en = store.locale == Locale::En;
    let report = &store.report;

    let total_posts: usize = report
        .platform_summaries
        .iter()
        .map(|s| s.tracked_posts)
        .sum();
    let total_views: u64 = report
        .platform_summaries
        .iter()
        .map(|s| s.total_views)
        .sum();
    let total_watch_hours: f64 = report
        .platform_summaries
        .iter()
        .map(|s| s.total_watch_hours)
        .sum();

    let (heatmap, hm_source_label) = if !report.heatmap_wib.is_empty() {
        (
            &report.heatmap_wib,
            if is_en {
                "Own Channel Analytics Matrix (7x24)"
            } else {
                "Matriks Analitik Kanal Sendiri (7x24)"
            },
        )
    } else if let Some(ind) = report.industry_heatmaps.get("all") {
        (
            ind,
            if is_en {
                "Industry Posting Benchmark Heatmap (7x24)"
            } else {
                "Heatmap Benchmark Waktu Upload (7x24)"
            },
        )
    } else {
        (
            &report.heatmap_wib,
            if is_en {
                "Heatmap (No Synced Metrics Yet)"
            } else {
                "Heatmap (Belum Ada Data Metrik Tersinkron)"
            },
        )
    };

    let days = if is_en { WEEKDAYS_EN } else { WEEKDAYS_ID };

    div()
        .v_flex()
        .gap_4()
        .child(
            div()
                .v_flex()
                .gap_1()
                .child(
                    div()
                        .text_xl()
                        .font_bold()
                        .text_color(p.text)
                        .child(if is_en {
                            "Analytics & Algorithm Score"
                        } else {
                            "Analisa Konten & Algoritma"
                        }),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(p.text_muted)
                        .child(if is_en {
                            "Native GPU telemetry powered directly by kanalcast-core SQLite snapshots."
                        } else {
                            "Telemetri native GPU langsung membaca snapshot SQLite kanalcast-core."
                        }),
                ),
        )
        .child(
            div()
                .h_flex()
                .gap_3()
                .child(metric_kpi_card(
                    if is_en { "Algorithm Score" } else { "Skor Algoritma" },
                    format!("{}/100", report.overall_health_score),
                    format!("Timezone {}", report.timezone),
                    p.accent,
                    p,
                ))
                .child(metric_kpi_card(
                    if is_en { "Tracked Posts" } else { "Konten Terlacak" },
                    format!("{total_posts}"),
                    format!("{} platforms", report.platform_summaries.len()),
                    p.text,
                    p,
                ))
                .child(metric_kpi_card(
                    if is_en { "Total Views" } else { "Total Tayangan" },
                    format!("{total_views}"),
                    format!("{total_watch_hours:.1} watch hrs"),
                    p.text,
                    p,
                ))
                .child(metric_kpi_card(
                    if is_en { "Best Time Slots" } else { "Slot Terbaik" },
                    format!("{}", report.best_slots.len()),
                    format!("{} industry slots", report.industry_best_slots.len()),
                    p.amber,
                    p,
                )),
        )
        .child(
            panel_card(p)
                .child(
                    div()
                        .h_flex()
                        .justify_between()
                        .child(
                            div()
                                .text_base()
                                .font_bold()
                                .text_color(p.text)
                                .child(hm_source_label),
                        )
                        .child(tag_badge(
                            report.timezone.clone(),
                            p.accent_soft,
                            p.accent,
                            p.accent_border,
                        )),
                )
                .child(render_heatmap_grid(heatmap, &days, p)),
        )
        .child(
            panel_card(p)
                .child(
                    div()
                        .text_base()
                        .font_bold()
                        .text_color(p.text)
                        .child(if is_en {
                            "Channel Platform Summaries"
                        } else {
                            "Ringkasan Per Platform"
                        }),
                )
                .child(if report.platform_summaries.is_empty() {
                    div()
                        .text_sm()
                        .text_color(p.text_muted)
                        .child(if is_en {
                            "No synced channel metrics found in SQLite yet."
                        } else {
                            "Belum ada snapshot metrik tersinkron di SQLite lokal."
                        })
                        .into_any_element()
                } else {
                    div()
                        .h_flex()
                        .flex_wrap()
                        .gap_3()
                        .children(report.platform_summaries.iter().map(|s| {
                            inset_card(p)
                                .min_w(px(190.0))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_bold()
                                        .text_color(p.text)
                                        .child(s.platform.display_name()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.text_secondary)
                                        .child(format!(
                                            "{} posts, {} views",
                                            s.tracked_posts, s.total_views
                                        )),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.accent)
                                        .child(format!(
                                            "ER {:.1}% | Watch {:.1}%",
                                            s.avg_engagement_rate * 100.0,
                                            s.avg_view_percentage
                                        )),
                                )
                        }))
                        .into_any_element()
                }),
        )
}

fn metric_kpi_card(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    sub: impl Into<SharedString>,
    value_color: Hsla,
    p: &Palette,
) -> Div {
    panel_card(p)
        .flex_1()
        .gap_1()
        .child(div().text_xs().text_color(p.text_muted).child(label.into()))
        .child(
            div()
                .text_xl()
                .font_bold()
                .text_color(value_color)
                .child(value.into()),
        )
        .child(div().text_xs().text_color(p.text_secondary).child(sub.into()))
}

fn render_heatmap_grid(matrix: &[Vec<f64>], days: &[&str; 7], p: &Palette) -> AnyElement {
    if matrix.is_empty() {
        return div()
            .text_xs()
            .text_color(p.text_muted)
            .child("0x24 matrix")
            .into_any_element();
    }

    let max_val = matrix
        .iter()
        .flat_map(|row| row.iter())
        .copied()
        .fold(0.0_f64, f64::max)
        .max(0.001);

    div()
        .v_flex()
        .gap_1()
        .children(matrix.iter().enumerate().take(7).map(|(d_idx, row)| {
            div()
                .h_flex()
                .gap_1()
                .child(
                    div()
                        .w(px(34.0))
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(days[d_idx].to_string()),
                )
                .children(row.iter().take(24).map(|&val| {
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
                    div()
                        .flex_1()
                        .h(px(18.0))
                        .rounded(px(3.0))
                        .bg(p.heatmap[bucket])
                }))
        }))
        .into_any_element()
}
