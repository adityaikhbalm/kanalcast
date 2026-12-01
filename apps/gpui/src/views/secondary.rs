use super::helpers::{inset_card, kv_row, panel_card, tag_badge};
use crate::state::{AppStore, Locale};
use crate::theme::Palette;
use gpui::*;
use gpui_component::StyledExt;
use gpui_component::button::Button;

pub fn render_trends(store: &AppStore, p: &Palette) -> impl IntoElement {
    let is_en = store.locale == Locale::En;
    let slots = if !store.report.best_slots.is_empty() {
        &store.report.best_slots
    } else {
        &store.report.industry_best_slots
    };

    div()
        .v_flex()
        .gap_4()
        .child(
            div()
                .text_xl()
                .font_bold()
                .text_color(p.text)
                .child("Trend Radar & Format Benchmarks"),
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
                                .child(if is_en {
                                    "Recommended Local Publishing Slots"
                                } else {
                                    "Rekomendasi Jam Upload Lokal Terbaik"
                                }),
                        )
                        .child(tag_badge(
                            format!("Region: {}", store.config.trend_default_region),
                            p.accent_soft,
                            p.accent,
                            p.accent_border,
                        )),
                )
                .child(
                    div()
                        .v_flex()
                        .gap_2()
                        .children(slots.iter().take(6).map(|slot| {
                            inset_card(p)
                                .h_flex()
                                .justify_between()
                                .child(
                                    div()
                                        .v_flex()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(p.text)
                                                .child(format!(
                                                    "{} {:02}:00 ({})",
                                                    slot.weekday_label,
                                                    slot.hour_local,
                                                    slot.platform.display_name()
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .child(slot.source.clone()),
                                        ),
                                )
                                .child(tag_badge(
                                    format!("Score {:.0}", slot.score * 100.0),
                                    p.accent_soft,
                                    p.accent,
                                    p.accent_border,
                                ))
                        })),
                ),
        )
}

pub fn render_calendar(
    store_entity: &Entity<AppStore>,
    store: &AppStore,
    p: &Palette,
) -> impl IntoElement {
    let is_en = store.locale == Locale::En;
    let entity = store_entity.clone();

    div()
        .v_flex()
        .gap_4()
        .child(
            div()
                .h_flex()
                .justify_between()
                .child(
                    div()
                        .text_xl()
                        .font_bold()
                        .text_color(p.text)
                        .child(if is_en {
                            "Publishing Calendar & Queue"
                        } else {
                            "Jadwal Tayang & Antrean Publish"
                        }),
                )
                .child(
                    Button::new("cal-refresh")
                        .label(if is_en { "Reload SQLite" } else { "Muat Ulang SQLite" })
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |s, cx| {
                                s.refresh_telemetry();
                                cx.notify();
                            });
                        }),
                ),
        )
        .child(panel_card(p).child(if store.jobs.is_empty() {
            div()
                .text_sm()
                .text_color(p.text_muted)
                .child(if is_en {
                    "No scheduled jobs found in local SQLite queue."
                } else {
                    "Belum ada antrean job publish di database SQLite lokal."
                })
                .into_any_element()
        } else {
            div()
                .v_flex()
                .gap_2()
                .children(store.jobs.iter().take(25).map(|job| {
                    inset_card(p)
                        .h_flex()
                        .justify_between()
                        .child(
                            div()
                                .v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(p.text)
                                        .child(format!(
                                            "{} ({})",
                                            job.platform.display_name(),
                                            job.status.as_str()
                                        )),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .child(format!(
                                            "Scheduled: {} | ID: {}",
                                            job.scheduled_for.format("%Y-%m-%d %H:%M UTC"),
                                            job.id
                                        )),
                                ),
                        )
                        .child(tag_badge(
                            job.status.as_str().to_string(),
                            p.accent_soft,
                            p.accent,
                            p.accent_border,
                        ))
                }))
                .into_any_element()
        }))
}

pub fn render_about(store: &AppStore, p: &Palette) -> impl IntoElement {
    let is_en = store.locale == Locale::En;

    div()
        .v_flex()
        .gap_4()
        .child(
            div()
                .text_xl()
                .font_bold()
                .text_color(p.text)
                .child(if is_en {
                    "About KanalCast GPUI Spike (Uji A)"
                } else {
                    "Tentang KanalCast GPUI Spike (Uji A)"
                }),
        )
        .child(
            panel_card(p)
                .child(kv_row("App Version", env!("CARGO_PKG_VERSION"), p))
                .child(kv_row("UI Runtime", "GPUI 0.2.2 + gpui-component 0.5.1 (Direct3D GPU)", p))
                .child(kv_row("Backend Engine", "kanalcast-core (100% Pure Rust shared crate)", p))
                .child(kv_row("Video Preview Pipeline", "FFmpeg BGRA pipe -> RenderImage + window.drop_image eviction", p))
                .child(kv_row(
                    "FFmpeg Status",
                    store
                        .ffmpeg_version
                        .clone()
                        .unwrap_or_else(|| "Not found".into()),
                    p,
                ))
                .child(
                    div()
                        .mt_2()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(if is_en {
                            "Note: gpui-kit 0.12 (gpui-pre/gpui-fast) requires unstable trim_prefix_suffix unavailable on rustc 1.98.1, so Uji A runs on the stable gpui 0.2.2 + gpui-component 0.5.1 stack."
                        } else {
                            "Catatan: gpui-kit 0.12 (gpui-pre/gpui-fast) butuh fitur unstable rustc (>1.98.1), sehingga Uji A memakai stack stabil gpui 0.2.2 + gpui-component 0.5.1."
                        }),
                ),
        )
}
