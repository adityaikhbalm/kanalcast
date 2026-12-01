pub mod dashboard;
pub mod helpers;
pub mod secondary;
pub mod settings;
pub mod studio;

use crate::state::{AppStore, Locale, NavTab, nav_label};
use crate::theme::{Palette, sync_gpui_theme};
use gpui::*;
use gpui_component::StyledExt;
use gpui_component::scroll::ScrollableElement;
use studio::StudioView;

pub struct KanalCastApp {
    store: Entity<AppStore>,
    studio_view: Entity<StudioView>,
    _sub: Subscription,
}

impl KanalCastApp {
    pub fn new(store: Entity<AppStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let studio_view = cx.new(|cx| StudioView::new(store.clone(), window, cx));
        let _sub = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            studio_view,
            _sub,
        }
    }

    fn render_sidebar(&self, store: &AppStore, p: &Palette, cx: &App) -> Div {
        let _ = cx;
        let is_en = store.locale == Locale::En;
        let work_tabs = [
            NavTab::Dashboard,
            NavTab::Trends,
            NavTab::Studio,
            NavTab::Calendar,
        ];
        let sys_tabs = [NavTab::Settings, NavTab::About];

        div()
            .v_flex()
            .w(px(240.0))
            .flex_shrink_0()
            .h_full()
            .justify_between()
            .p(px(12.0))
            .bg(p.bg_rail)
            .border_r_1()
            .border_color(p.border)
            .child(
                div()
                    .v_flex()
                    .gap_4()
                    // Brand block
                    .child(
                        div()
                            .h_flex()
                            .gap_2()
                            .px(px(8.0))
                            .py(px(6.0))
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(7.0))
                                    .bg(p.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .font_bold()
                                    .text_color(p.accent_ink)
                                    .child("KC"),
                            )
                            .child(
                                div()
                                    .v_flex()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_bold()
                                            .text_color(p.text)
                                            .child("KanalCast"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .child(format!("v{} GPUI", env!("CARGO_PKG_VERSION"))),
                                    ),
                            ),
                    )
                    // Workspace Group
                    .child(
                        div()
                            .v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .px(px(10.0))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(p.text_muted)
                                    .child(if is_en { "Workspace" } else { "Ruang Kerja" }),
                            )
                            .children(
                                work_tabs
                                    .iter()
                                    .map(|&t| self.nav_item(t, store.active_tab == t, store.locale, p)),
                            ),
                    )
                    // System Group
                    .child(
                        div()
                            .v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .px(px(10.0))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(p.text_muted)
                                    .child(if is_en { "System" } else { "Sistem" }),
                            )
                            .children(
                                sys_tabs
                                    .iter()
                                    .map(|&t| self.nav_item(t, store.active_tab == t, store.locale, p)),
                            ),
                    ),
            )
            // Sidebar Footer: Locale + Theme + FFmpeg Pill
            .child(
                div()
                    .v_flex()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(p.border)
                    .child(
                        div()
                            .h_flex()
                            .justify_between()
                            .gap_2()
                            .child({
                                let e = self.store.clone();
                                helpers::pill_tab("rail-lang", store.locale.label(), false, p)
                                    .on_click(move |_, _, cx| {
                                        e.update(cx, |s, cx| {
                                            let next = match s.locale {
                                                Locale::Id => Locale::En,
                                                Locale::En => Locale::Id,
                                            };
                                            s.set_locale(next);
                                            cx.notify();
                                        });
                                    })
                            })
                            .child({
                                let e = self.store.clone();
                                helpers::pill_tab(
                                    "rail-theme",
                                    if store.theme_mode.is_dark() {
                                        "Dark"
                                    } else {
                                        "Light"
                                    },
                                    false,
                                    p,
                                )
                                .on_click(move |_, window, cx| {
                                    e.update(cx, |s, cx| {
                                        let next = s.toggle_theme();
                                        sync_gpui_theme(next, Some(window), cx);
                                        cx.notify();
                                    });
                                })
                            }),
                    )
                    .child(
                        div()
                            .h_flex()
                            .gap_2()
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(p.bg_inset)
                            .border_1()
                            .border_color(p.border)
                            .child(div().w(px(7.0)).h(px(7.0)).rounded(px(99.0)).bg(
                                if store.ffmpeg_version.is_some() {
                                    p.accent
                                } else {
                                    p.amber
                                },
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .child(if store.ffmpeg_version.is_some() {
                                        if is_en {
                                            "FFmpeg Active"
                                        } else {
                                            "FFmpeg Aktif"
                                        }
                                    } else if is_en {
                                        "Check FFmpeg"
                                    } else {
                                        "Cek FFmpeg"
                                    }),
                            ),
                    ),
            )
    }

    fn nav_item(&self, tab: NavTab, active: bool, locale: Locale, p: &Palette) -> Stateful<Div> {
        let e = self.store.clone();
        let (bg, fg) = if active {
            (p.accent_soft, p.accent)
        } else {
            (gpui::transparent_black(), p.text_secondary)
        };
        let border = if active {
            p.accent_border
        } else {
            gpui::transparent_black()
        };
        let hover_bg = p.bg_hover;

        div()
            .id(("rail-nav", tab as usize))
            .cursor_pointer()
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .hover(move |s| s.bg(hover_bg))
            .text_sm()
            .font_semibold()
            .text_color(fg)
            .child(nav_label(tab, locale))
            .on_click(move |_, _, cx| {
                e.update(cx, |s, cx| {
                    s.set_tab(tab);
                    cx.notify();
                });
            })
    }
}

impl Render for KanalCastApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let p = Palette::for_mode(store.theme_mode);

        let body: AnyElement = match store.active_tab {
            NavTab::Dashboard => dashboard::render_dashboard(store, &p).into_any_element(),
            NavTab::Trends => secondary::render_trends(store, &p).into_any_element(),
            NavTab::Studio => self.studio_view.clone().into_any_element(),
            NavTab::Calendar => secondary::render_calendar(&self.store, store, &p).into_any_element(),
            NavTab::Settings => settings::render_settings(&self.store, store, &p).into_any_element(),
            NavTab::About => secondary::render_about(store, &p).into_any_element(),
        };

        div()
            .h_flex()
            .size_full()
            .bg(p.bg_canvas)
            .text_color(p.text)
            .child(self.render_sidebar(store, &p, cx))
            .child(
                div()
                    .id("gpui-main-scroll")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scrollbar()
                    .p(px(20.0))
                    .child(body),
            )
    }
}
