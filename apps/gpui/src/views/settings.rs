use super::helpers::{inset_card, kv_row, panel_card, pill_tab, tag_badge};
use crate::state::{AppStore, Locale, SettingsSubTab};
use crate::theme::{Palette, ThemeMode, sync_gpui_theme};
use gpui::*;
use gpui_component::button::Button;
use gpui_component::{Sizable, StyledExt};

pub fn render_settings(
    store_entity: &Entity<AppStore>,
    store: &AppStore,
    p: &Palette,
) -> impl IntoElement {
    let is_en = store.locale == Locale::En;
    let cfg = &store.config;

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
                            "Settings & Secure Credentials"
                        } else {
                            "Pengaturan & Kredensial Aman"
                        }),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(p.text_muted)
                        .child(if is_en {
                            "Reads directly from config.toml and OS Keyring via kanalcast-core."
                        } else {
                            "Membaca langsung dari config.toml dan OS Keyring lewat kanalcast-core."
                        }),
                ),
        )
        .child(
            div()
                .h_flex()
                .gap_2()
                .p(px(6.0))
                .rounded(px(10.0))
                .bg(p.bg_surface)
                .border_1()
                .border_color(p.border)
                .children(subtabs.iter().map(|&(tab, label)| {
                    let entity = store_entity.clone();
                    pill_tab(format!("settings-subtab-{label}"), label, store.settings_subtab == tab, p)
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |s, cx| {
                                s.set_settings_subtab(tab);
                                cx.notify();
                            });
                        })
                })),
        )
        .child(match store.settings_subtab {
            SettingsSubTab::Accounts => render_accounts_tab(store, p, is_en).into_any_element(),
            SettingsSubTab::AiWhisper => render_ai_tab(cfg, p, is_en).into_any_element(),
            SettingsSubTab::Brand => render_brand_tab(store_entity, store, p, is_en).into_any_element(),
            SettingsSubTab::Advanced => render_advanced_tab(store_entity, store, p, is_en).into_any_element(),
        })
}

fn render_accounts_tab(store: &AppStore, p: &Palette, is_en: bool) -> Div {
    let ready_count = store
        .credentials
        .iter()
        .filter(|c| c.configured && c.has_token)
        .count();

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
                            "Connected Accounts (OS Keyring)"
                        } else {
                            "Koneksi Akun (OS Keyring)"
                        }),
                )
                .child(tag_badge(
                    format!("{ready_count}/{} ready", store.credentials.len()),
                    p.accent_soft,
                    p.accent,
                    p.accent_border,
                )),
        )
        .child(
            div()
                .h_flex()
                .flex_wrap()
                .gap_3()
                .children(store.credentials.iter().map(|cred| {
                    let (badge_bg, badge_fg, badge_border, status_text) =
                        if cred.configured && cred.has_token {
                            (
                                p.accent_soft,
                                p.accent,
                                p.accent_border,
                                if is_en { "Ready" } else { "Siap" },
                            )
                        } else if cred.configured || cred.has_token {
                            (
                                p.amber_soft,
                                p.amber,
                                p.amber_border,
                                if is_en { "Partial" } else { "Perlu OAuth/ID" },
                            )
                        } else {
                            (
                                p.bg_surface,
                                p.text_muted,
                                p.border,
                                if is_en { "Unconfigured" } else { "Belum Diatur" },
                            )
                        };

                    inset_card(p)
                        .w(px(230.0))
                        .child(
                            div()
                                .h_flex()
                                .justify_between()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_bold()
                                        .text_color(p.text)
                                        .child(cred.platform.clone()),
                                )
                                .child(tag_badge(status_text, badge_bg, badge_fg, badge_border)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_secondary)
                                .child(cred.mode.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child(cred.details.clone()),
                        )
                })),
        )
}

fn render_ai_tab(cfg: &kanalcast_core::config::AppConfig, p: &Palette, is_en: bool) -> Div {
    div()
        .h_flex()
        .gap_4()
        .items_start()
        .child(
            panel_card(p)
                .flex_1()
                .child(
                    div()
                        .text_base()
                        .font_bold()
                        .text_color(p.text)
                        .child("AI LLM & SEO Optimizer"),
                )
                .child(kv_row("Provider", cfg.llm_provider.clone(), p))
                .child(kv_row("Model", cfg.llm_model.clone(), p))
                .child(kv_row(
                    "Base URL",
                    if cfg.llm_base_url.trim().is_empty() {
                        "Default provider endpoint".to_string()
                    } else {
                        cfg.llm_base_url.clone()
                    },
                    p,
                ))
                .child(kv_row(
                    if is_en { "Default Region" } else { "Wilayah Trend" },
                    cfg.trend_default_region.clone(),
                    p,
                )),
        )
        .child(
            panel_card(p)
                .flex_1()
                .child(
                    div()
                        .text_base()
                        .font_bold()
                        .text_color(p.text)
                        .child("Whisper & ONNX AI Vision"),
                )
                .child(kv_row("Whisper Mode", cfg.whisper_mode.clone(), p))
                .child(kv_row(
                    "Whisper Offline Model",
                    cfg.whisper_offline_model.clone(),
                    p,
                ))
                .child(kv_row("Vision Subject Mode", cfg.vision_subject_mode.clone(), p))
                .child(kv_row("Vision Tier", cfg.vision_model_tier.clone(), p))
                .child(kv_row(
                    "Auto-Whisper on Import",
                    if cfg.auto_whisper_on_import { "Enabled" } else { "Disabled" },
                    p,
                )),
        )
}

fn render_brand_tab(
    store_entity: &Entity<AppStore>,
    store: &AppStore,
    p: &Palette,
    is_en: bool,
) -> Div {
    let cfg = &store.config;
    let e1 = store_entity.clone();
    let e2 = store_entity.clone();
    let e3 = store_entity.clone();
    let e4 = store_entity.clone();

    panel_card(p)
        .child(
            div()
                .text_base()
                .font_bold()
                .text_color(p.text)
                .child(if is_en {
                    "Appearance, Language & Brand Identity"
                } else {
                    "Tampilan, Bahasa & Identitas Brand"
                }),
        )
        .child(
            div()
                .h_flex()
                .gap_3()
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(if is_en { "Theme Mode:" } else { "Mode Tema:" }),
                )
                .child(
                    pill_tab("set-theme-dark", "Dark", store.theme_mode == ThemeMode::Dark, p)
                        .on_click(move |_, window, cx| {
                            e1.update(cx, |s, cx| {
                                s.theme_mode = ThemeMode::Dark;
                                sync_gpui_theme(ThemeMode::Dark, Some(window), cx);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    pill_tab("set-theme-light", "Light", store.theme_mode == ThemeMode::Light, p)
                        .on_click(move |_, window, cx| {
                            e2.update(cx, |s, cx| {
                                s.theme_mode = ThemeMode::Light;
                                sync_gpui_theme(ThemeMode::Light, Some(window), cx);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    div()
                        .ml_4()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(if is_en { "UI Copy:" } else { "Bahasa:" }),
                )
                .child(
                    pill_tab("set-lang-id", "ID", store.locale == Locale::Id, p).on_click(
                        move |_, _, cx| {
                            e3.update(cx, |s, cx| {
                                s.set_locale(Locale::Id);
                                cx.notify();
                            });
                        },
                    ),
                )
                .child(
                    pill_tab("set-lang-en", "EN", store.locale == Locale::En, p).on_click(
                        move |_, _, cx| {
                            e4.update(cx, |s, cx| {
                                s.set_locale(Locale::En);
                                cx.notify();
                            });
                        },
                    ),
                ),
        )
        .child(kv_row("Default Language", cfg.default_language.clone(), p))
        .child(kv_row("Timezone", cfg.timezone.clone(), p))
        .child(kv_row("Default Tags", cfg.brand_default_tags.clone(), p))
        .child(kv_row("Short CTA", cfg.brand_short_cta.clone(), p))
}

fn render_advanced_tab(
    store_entity: &Entity<AppStore>,
    store: &AppStore,
    p: &Palette,
    is_en: bool,
) -> Div {
    let cfg = &store.config;
    let entity = store_entity.clone();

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
                        .child("FFmpeg, R2 Storage & System Paths"),
                )
                .child(
                    Button::new("refresh-telemetry")
                        .small()
                        .label(if is_en { "Refresh Telemetry" } else { "Segarkan Status" })
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |s, cx| {
                                s.refresh_telemetry();
                                cx.notify();
                            });
                        }),
                ),
        )
        .child(kv_row(
            "FFmpeg Check",
            store
                .ffmpeg_version
                .clone()
                .unwrap_or_else(|| "Not detected".into()),
            p,
        ))
        .child(kv_row("FFmpeg Bin", cfg.ffmpeg_bin.clone(), p))
        .child(kv_row("FFprobe Bin", cfg.ffprobe_bin.clone(), p))
        .child(kv_row("R2 Account ID", cfg.r2_account_id.clone(), p))
        .child(kv_row("R2 Bucket", cfg.r2_bucket.clone(), p))
}
