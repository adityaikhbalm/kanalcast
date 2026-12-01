use crate::application::AppModel;
use crate::domain::{Locale, NavTab};
use crate::ui::app::Message;
use crate::ui::theme::{CalmPalette, nav_button, pill_button, rail_style};
use iced::border::Radius;
use iced::widget::{column, container, row, rule, space, text};
use iced::{Alignment, Background, Border, Element, Fill, Length};

pub fn view<'a>(model: &'a AppModel) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;

    let brand = row![
        container(text("KC").size(12).color(p.accent_ink))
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
            }),
        column![
            text("KanalCast").size(14).color(p.text),
            text(format!("v{} Iced", env!("CARGO_PKG_VERSION")))
                .size(11)
                .color(p.text_muted),
        ]
        .spacing(2),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let work_tabs = [
        NavTab::Dashboard,
        NavTab::Trends,
        NavTab::Studio,
        NavTab::Calendar,
    ];
    let mut work_col = column![
        container(
            text(if is_en { "Workspace" } else { "Ruang Kerja" })
                .size(11)
                .color(p.text_muted)
        )
        .padding([0, 10])
    ]
    .spacing(4);
    for tab in work_tabs {
        work_col = work_col.push(nav_button(
            tab.label(model.locale),
            model.active_tab == tab,
            mode,
            Message::SelectNav(tab),
        ));
    }

    let sys_tabs = [NavTab::Settings, NavTab::About];
    let mut sys_col = column![
        container(
            text(if is_en { "System" } else { "Sistem" })
                .size(11)
                .color(p.text_muted)
        )
        .padding([0, 10])
    ]
    .spacing(4);
    for tab in sys_tabs {
        sys_col = sys_col.push(nav_button(
            tab.label(model.locale),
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
            text(if ffmpeg_ok {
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

    let footer = column![
        rule::horizontal(1),
        row![
            pill_button(model.locale.label(), false, mode, Message::ToggleLocale),
            space().width(Fill),
            pill_button(mode.label(), false, mode, Message::ToggleTheme),
        ]
        .align_y(Alignment::Center)
        .width(Fill),
        ffmpeg_pill,
    ]
    .spacing(8);

    use iced::Color;
    container(
        column![
            column![brand, work_col, sys_col].spacing(18),
            space().height(Fill),
            footer,
        ]
        .height(Fill),
    )
    .width(Length::Fixed(240.0))
    .height(Fill)
    .padding(12)
    .style(rail_style(mode))
    .into()
}
