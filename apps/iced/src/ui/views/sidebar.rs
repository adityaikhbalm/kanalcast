use crate::application::AppModel;
use crate::domain::{Locale, NavTab};
use crate::ui::app::Message;
use crate::ui::theme::{BadgeTone, CalmPalette, badge, nav_button, pill_button, rail_style};
use iced::border::Radius;
use iced::widget::{button, column, container, row, rule, space, text};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length};
use kanalcast_core::models::JobStatus;

pub fn view<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;
    let collapsed = model.sidebar_collapsed;

    let collapse_btn = button(text(if collapsed { ">>" } else { "<<" }).size(11))
        .padding([4, 7])
        .on_press(Message::ToggleSidebar)
        .style(move |_, status| {
            let bg = if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                p.bg_hover
            } else {
                p.bg_inset
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: p.text_secondary,
                border: Border {
                    color: p.border,
                    width: 1.0,
                    radius: Radius::from(6.0),
                },
                ..Default::default()
            }
        });

    let brand_icon = container(text("KC").size(12).color(p.accent_ink))
        .width(28)
        .height(28)
        .center_x(28)
        .center_y(28)
        .style(move |_| container::Style {
            background: Some(Background::Color(p.accent)),
            border: Border {
                color: p.accent,
                width: 0.0,
                radius: Radius::from(7.0),
            },
            ..Default::default()
        });

    let brand = if collapsed {
        column![brand_icon, collapse_btn]
            .spacing(8)
            .align_x(Alignment::Center)
    } else {
        column![row![
            brand_icon,
            column![
                text("KanalCast").size(14).color(p.text),
                text(format!("v{} Iced", env!("CARGO_PKG_VERSION")))
                    .size(11)
                    .color(p.text_muted),
            ]
            .spacing(2),
            space().width(Fill),
            collapse_btn,
        ]
        .spacing(10)
        .align_y(Alignment::Center)]
    };

    let pending_jobs = model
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

    let work_tabs = [
        NavTab::Dashboard,
        NavTab::Trends,
        NavTab::Studio,
        NavTab::Calendar,
    ];
    let mut work_col = column![].spacing(4);
    if !collapsed {
        work_col = work_col.push(
            container(
                text(if is_en { "Workspace" } else { "Ruang Kerja" })
                    .size(11)
                    .color(p.text_muted),
            )
            .padding([0, 10]),
        );
    }
    for tab in work_tabs {
        if collapsed {
            work_col = work_col.push(nav_button(
                tab.short_code(),
                model.active_tab == tab,
                mode,
                Message::SelectNav(tab),
            ));
        } else if tab == NavTab::Calendar && pending_jobs > 0 {
            let label = format!("{}  ({pending_jobs})", tab.label(model.locale));
            work_col = work_col.push(nav_button(
                label,
                model.active_tab == tab,
                mode,
                Message::SelectNav(tab),
            ));
        } else {
            work_col = work_col.push(nav_button(
                tab.label(model.locale),
                model.active_tab == tab,
                mode,
                Message::SelectNav(tab),
            ));
        }
    }

    let sys_tabs = [NavTab::Settings, NavTab::About];
    let mut sys_col = column![].spacing(4);
    if !collapsed {
        sys_col = sys_col.push(
            container(
                text(if is_en { "System" } else { "Sistem" })
                    .size(11)
                    .color(p.text_muted),
            )
            .padding([0, 10]),
        );
    }
    for tab in sys_tabs {
        sys_col = sys_col.push(nav_button(
            if collapsed {
                tab.short_code()
            } else {
                tab.label(model.locale)
            },
            model.active_tab == tab,
            mode,
            Message::SelectNav(tab),
        ));
    }

    let ffmpeg_ok = model.telemetry.ffmpeg_version.is_some();
    let ffmpeg_pill = container(
        row![
            container(space().width(7).height(7)).style(move |_| container::Style {
                background: Some(Background::Color(if ffmpeg_ok {
                    p.accent
                } else {
                    p.amber
                })),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: Radius::from(99.0),
                },
                ..Default::default()
            }),
            text(if collapsed {
                if ffmpeg_ok { "OK" } else { "!" }
            } else if ffmpeg_ok {
                if is_en {
                    "FFmpeg Active"
                } else {
                    "FFmpeg Aktif"
                }
            } else if is_en {
                "Check FFmpeg"
            } else {
                "Cek FFmpeg"
            })
            .size(11)
            .color(p.text_secondary),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding([7, 10])
    .style(move |_| container::Style {
        background: Some(Background::Color(p.bg_inset)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: Radius::from(8.0),
        },
        ..Default::default()
    });

    let footer = if collapsed {
        column![
            rule::horizontal(1),
            pill_button(model.locale.label(), false, mode, Message::ToggleLocale),
            pill_button(
                if mode.is_dark() { "D" } else { "L" },
                false,
                mode,
                Message::ToggleTheme,
            ),
            ffmpeg_pill,
        ]
        .spacing(6)
        .align_x(Alignment::Center)
    } else {
        column![
            rule::horizontal(1),
            row![
                pill_button(model.locale.label(), false, mode, Message::ToggleLocale),
                space().width(Fill),
                pill_button(mode.label(), false, mode, Message::ToggleTheme),
            ]
            .align_y(Alignment::Center)
            .width(Fill),
            ffmpeg_pill,
            badge(
                format!("TZ: {}", model.telemetry.config.timezone),
                BadgeTone::Neutral,
                mode,
            ),
        ]
        .spacing(8)
    };

    let rail_width = if collapsed { 74.0 } else { 244.0 };
    container(
        column![
            column![brand, work_col, sys_col].spacing(18),
            space().height(Fill),
            footer,
        ]
        .height(Fill),
    )
    .width(Length::Fixed(rail_width))
    .height(Fill)
    .padding(12)
    .style(rail_style(mode))
    .into()
}
