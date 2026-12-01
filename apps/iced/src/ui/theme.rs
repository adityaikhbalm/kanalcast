use crate::domain::ThemeMode;
use iced::border::Radius;
use iced::theme::Palette as IcedPalette;
use iced::widget::{button, container, progress_bar, row, slider, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Fill, Padding, Theme};

pub const fn hex(code: u32) -> Color {
    Color::from_rgb(
        ((code >> 16) & 0xFF) as f32 / 255.0,
        ((code >> 8) & 0xFF) as f32 / 255.0,
        (code & 0xFF) as f32 / 255.0,
    )
}

pub const fn with_alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

/// Exact Calm Cobalt design tokens mirroring `apps/desktop/src/app.css` and `apps/gpui`.
#[derive(Debug, Clone, Copy)]
pub struct CalmPalette {
    pub bg_canvas: Color,
    pub bg_rail: Color,
    pub bg_surface: Color,
    pub bg_elevated: Color,
    pub bg_hover: Color,
    pub bg_inset: Color,
    pub border: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_ink: Color,
    pub accent_soft: Color,
    pub accent_border: Color,
    pub amber: Color,
    pub amber_soft: Color,
    pub amber_border: Color,
    pub danger: Color,
    pub danger_soft: Color,
    pub danger_border: Color,
    pub heatmap: [Color; 5],
}

impl CalmPalette {
    #[must_use]
    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    #[must_use]
    pub const fn dark() -> Self {
        let accent = hex(0x5ca4f6);
        let amber = hex(0xe8b14a);
        let danger = hex(0xf27777);
        Self {
            bg_canvas: hex(0x101318),
            bg_rail: hex(0x13171e),
            bg_surface: hex(0x171b23),
            bg_elevated: hex(0x1f242f),
            bg_hover: hex(0x262d3b),
            bg_inset: hex(0x12151c),
            border: hex(0x2d3443),
            text: hex(0xe8ecf2),
            text_secondary: hex(0xb4bcc9),
            text_muted: hex(0x8f99ab),
            accent,
            accent_hover: hex(0x7cb8fa),
            accent_ink: hex(0x061221),
            accent_soft: with_alpha(accent, 0.14),
            accent_border: with_alpha(accent, 0.38),
            amber,
            amber_soft: with_alpha(amber, 0.14),
            amber_border: with_alpha(amber, 0.36),
            danger,
            danger_soft: with_alpha(danger, 0.14),
            danger_border: with_alpha(danger, 0.42),
            heatmap: [
                hex(0x1d222d),
                hex(0x1e324d),
                hex(0x224b7d),
                hex(0x3371b8),
                hex(0x5ca4f6),
            ],
        }
    }

    #[must_use]
    pub const fn light() -> Self {
        let accent = hex(0x1b63b8);
        let amber = hex(0xb57410);
        let danger = hex(0xc93a3a);
        Self {
            bg_canvas: hex(0xeceff4),
            bg_rail: hex(0xe5e9f0),
            bg_surface: hex(0xf7f8fa),
            bg_elevated: hex(0xffffff),
            bg_hover: hex(0xe7ecf3),
            bg_inset: hex(0xeef1f6),
            border: hex(0xcfd6e2),
            text: hex(0x151a22),
            text_secondary: hex(0x394252),
            text_muted: hex(0x525d70),
            accent,
            accent_hover: hex(0x155099),
            accent_ink: hex(0xffffff),
            accent_soft: with_alpha(accent, 0.11),
            accent_border: with_alpha(accent, 0.34),
            amber,
            amber_soft: with_alpha(amber, 0.12),
            amber_border: with_alpha(amber, 0.36),
            danger,
            danger_soft: with_alpha(danger, 0.12),
            danger_border: with_alpha(danger, 0.36),
            heatmap: [
                hex(0xdfe4ed),
                hex(0xc3d5ec),
                hex(0x90b6e4),
                hex(0x4b87d1),
                hex(0x1b63b8),
            ],
        }
    }
}

#[must_use]
pub fn iced_theme(mode: ThemeMode) -> Theme {
    let p = CalmPalette::for_mode(mode);
    Theme::custom(
        if mode.is_dark() {
            "KanalCast Calm Cobalt Dark"
        } else {
            "KanalCast Calm Cobalt Light"
        },
        IcedPalette {
            background: p.bg_canvas,
            text: p.text,
            primary: p.accent,
            success: p.accent,
            warning: p.amber,
            danger: p.danger,
        },
    )
}

pub fn canvas_style(mode: ThemeMode) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let p = CalmPalette::for_mode(mode);
        container::Style {
            text_color: Some(p.text),
            background: Some(Background::Color(p.bg_canvas)),
            ..Default::default()
        }
    }
}

pub fn rail_style(mode: ThemeMode) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let p = CalmPalette::for_mode(mode);
        container::Style {
            text_color: Some(p.text),
            background: Some(Background::Color(p.bg_rail)),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: Radius::from(0.0),
            },
            ..Default::default()
        }
    }
}

pub fn panel_card_style(mode: ThemeMode) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let p = CalmPalette::for_mode(mode);
        container::Style {
            text_color: Some(p.text),
            background: Some(Background::Color(p.bg_surface)),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: Radius::from(12.0),
            },
            ..Default::default()
        }
    }
}

pub fn inset_card_style(mode: ThemeMode, active: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let p = CalmPalette::for_mode(mode);
        container::Style {
            text_color: Some(p.text),
            background: Some(Background::Color(if active {
                p.accent_soft
            } else {
                p.bg_inset
            })),
            border: Border {
                color: if active { p.accent } else { p.border },
                width: 1.0,
                radius: Radius::from(8.0),
            },
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum BadgeTone {
    Accent,
    Amber,
    Danger,
    Neutral,
}

pub fn badge<'a, Message: 'a>(
    label: impl Into<String>,
    tone: BadgeTone,
    mode: ThemeMode,
) -> Element<'a, Message> {
    let p = CalmPalette::for_mode(mode);
    let (bg, fg, border_color) = match tone {
        BadgeTone::Accent => (p.accent_soft, p.accent, p.accent_border),
        BadgeTone::Amber => (p.amber_soft, p.amber, p.amber_border),
        BadgeTone::Danger => (p.danger_soft, p.danger, p.danger_border),
        BadgeTone::Neutral => (p.bg_inset, p.text_secondary, p.border),
    };

    container(text(label.into()).size(11).color(fg))
        .padding(Padding {
            top: 3.0,
            bottom: 3.0,
            left: 8.0,
            right: 8.0,
        })
        .style(move |_| container::Style {
            text_color: Some(fg),
            background: Some(Background::Color(bg)),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(999.0),
            },
            ..Default::default()
        })
        .into()
}

pub fn pill_button<'a, Message: Clone + 'a>(
    label: impl Into<String>,
    active: bool,
    mode: ThemeMode,
    on_press: Message,
) -> button::Button<'a, Message> {
    button(text(label.into()).size(12))
        .padding([6, 10])
        .on_press(on_press)
        .style(move |_, status| {
            let p = CalmPalette::for_mode(mode);
            let (bg, fg, border) = if active {
                let bg = match status {
                    button::Status::Hovered | button::Status::Pressed => p.accent_hover,
                    _ => p.accent,
                };
                (bg, p.accent_ink, p.accent)
            } else {
                let bg = match status {
                    button::Status::Hovered | button::Status::Pressed => p.bg_hover,
                    _ => p.bg_inset,
                };
                (bg, p.text_secondary, p.border)
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: fg,
                border: Border {
                    color: border,
                    width: 1.0,
                    radius: Radius::from(6.0),
                },
                ..Default::default()
            }
        })
}

pub fn primary_button<'a, Message: Clone + 'a>(
    label: impl Into<String>,
    mode: ThemeMode,
    on_press: Message,
) -> button::Button<'a, Message> {
    button(text(label.into()).size(12))
        .padding([7, 12])
        .on_press(on_press)
        .style(move |_, status| {
            let p = CalmPalette::for_mode(mode);
            let bg = match status {
                button::Status::Hovered | button::Status::Pressed => p.accent_hover,
                _ => p.accent,
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: p.accent_ink,
                border: Border {
                    color: p.accent,
                    width: 1.0,
                    radius: Radius::from(7.0),
                },
                ..Default::default()
            }
        })
}

pub fn warning_button<'a, Message: Clone + 'a>(
    label: impl Into<String>,
    mode: ThemeMode,
    on_press: Message,
) -> button::Button<'a, Message> {
    button(text(label.into()).size(12))
        .padding([7, 12])
        .on_press(on_press)
        .style(move |_, status| {
            let p = CalmPalette::for_mode(mode);
            let bg = match status {
                button::Status::Hovered | button::Status::Pressed => p.bg_elevated,
                _ => p.amber_soft,
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: p.amber,
                border: Border {
                    color: p.amber_border,
                    width: 1.0,
                    radius: Radius::from(7.0),
                },
                ..Default::default()
            }
        })
}

pub fn nav_button<'a, Message: Clone + 'a>(
    label: impl Into<String>,
    active: bool,
    mode: ThemeMode,
    on_press: Message,
) -> button::Button<'a, Message> {
    button(text(label.into()).size(13))
        .width(Fill)
        .padding([8, 10])
        .on_press(on_press)
        .style(move |_, status| {
            let p = CalmPalette::for_mode(mode);
            let (bg, fg, border) = if active {
                (p.accent_soft, p.accent, p.accent_border)
            } else {
                let bg = match status {
                    button::Status::Hovered | button::Status::Pressed => p.bg_hover,
                    _ => Color::TRANSPARENT,
                };
                (bg, p.text_secondary, Color::TRANSPARENT)
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: fg,
                border: Border {
                    color: border,
                    width: 1.0,
                    radius: Radius::from(8.0),
                },
                ..Default::default()
            }
        })
}

pub fn preset_card_button<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    active: bool,
    mode: ThemeMode,
    on_press: Message,
) -> button::Button<'a, Message> {
    button(content)
        .width(Fill)
        .padding(10)
        .on_press(on_press)
        .style(move |_, status| {
            let p = CalmPalette::for_mode(mode);
            let bg = if active {
                p.accent_soft
            } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                p.bg_hover
            } else {
                p.bg_inset
            };
            button::Style {
                background: Some(Background::Color(bg)),
                text_color: p.text,
                border: Border {
                    color: if active { p.accent } else { p.border },
                    width: 1.0,
                    radius: Radius::from(8.0),
                },
                ..Default::default()
            }
        })
}

pub fn input_style(mode: ThemeMode) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let p = CalmPalette::for_mode(mode);
        let border_color = match status {
            text_input::Status::Focused { .. } => p.accent,
            text_input::Status::Hovered => p.text_muted,
            _ => p.border,
        };
        text_input::Style {
            background: Background::Color(p.bg_inset),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(7.0),
            },
            icon: p.text_muted,
            placeholder: p.text_muted,
            value: p.text,
            selection: p.accent_soft,
        }
    }
}

pub fn slider_style(mode: ThemeMode) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_, status| {
        let p = CalmPalette::for_mode(mode);
        let accent = match status {
            slider::Status::Hovered | slider::Status::Dragged => p.accent_hover,
            slider::Status::Active => p.accent,
        };
        slider::Style {
            rail: slider::Rail {
                backgrounds: (Background::Color(accent), Background::Color(p.bg_hover)),
                width: 4.0,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: Radius::from(2.0),
                },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle { radius: 6.5 },
                background: Background::Color(accent),
                border_width: 1.5,
                border_color: p.bg_canvas,
            },
        }
    }
}

pub fn progress_bar_style(
    mode: ThemeMode,
    danger: bool,
) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_| {
        let p = CalmPalette::for_mode(mode);
        progress_bar::Style {
            background: Background::Color(p.bg_inset),
            bar: Background::Color(if danger { p.danger } else { p.accent }),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: Radius::from(999.0),
            },
        }
    }
}

pub fn panel_card<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    mode: ThemeMode,
) -> container::Container<'a, Message> {
    container(content)
        .width(Fill)
        .padding(16)
        .style(panel_card_style(mode))
}

pub fn inset_card<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    mode: ThemeMode,
    active: bool,
) -> container::Container<'a, Message> {
    container(content)
        .width(Fill)
        .padding(12)
        .style(inset_card_style(mode, active))
}

pub fn kv_row<'a, Message: 'a>(
    label: impl Into<String>,
    value: impl Into<String>,
    mode: ThemeMode,
) -> Element<'a, Message> {
    let p = CalmPalette::for_mode(mode);
    row![
        text(label.into()).size(12).color(p.text_muted),
        text(value.into())
            .size(12)
            .color(p.text)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Fill)
    .into()
}
