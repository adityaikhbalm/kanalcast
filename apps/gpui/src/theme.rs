use gpui::{App, Hsla, Window, rgb};
use gpui_component::theme::{Theme, ThemeMode as ComponentThemeMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// Exact Calm Cobalt design tokens mirroring `apps/desktop/src/app.css`.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg_canvas: Hsla,
    pub bg_rail: Hsla,
    pub bg_surface: Hsla,
    pub bg_elevated: Hsla,
    pub bg_hover: Hsla,
    pub bg_inset: Hsla,
    pub border: Hsla,
    #[allow(dead_code)]
    pub border_strong: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_ink: Hsla,
    pub accent_soft: Hsla,
    pub accent_border: Hsla,
    pub amber: Hsla,
    #[allow(dead_code)]
    pub amber_ink: Hsla,
    pub amber_soft: Hsla,
    pub amber_border: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub danger_border: Hsla,
    pub heatmap: [Hsla; 5],
}

fn hex(code: u32) -> Hsla {
    rgb(code).into()
}

fn hex_alpha(code: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(code).into();
    color.a = alpha.clamp(0.0, 1.0);
    color
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg_canvas: hex(0x101318),
            bg_rail: hex(0x13171e),
            bg_surface: hex(0x171b23),
            bg_elevated: hex(0x1f242f),
            bg_hover: hex(0x262d3b),
            bg_inset: hex(0x12151c),
            border: hex(0x2d3443),
            border_strong: hex(0x667185),
            text: hex(0xe8ecf2),
            text_secondary: hex(0xb4bcc9),
            text_muted: hex(0x8f99ab),
            accent: hex(0x5ca4f6),
            accent_hover: hex(0x7cb8fa),
            accent_ink: hex(0x061221),
            accent_soft: hex_alpha(0x5ca4f6, 0.14),
            accent_border: hex_alpha(0x5ca4f6, 0.38),
            amber: hex(0xe8b14a),
            amber_ink: hex(0x181103),
            amber_soft: hex_alpha(0xe8b14a, 0.14),
            amber_border: hex_alpha(0xe8b14a, 0.36),
            danger: hex(0xf27777),
            danger_soft: hex_alpha(0xf27777, 0.14),
            danger_border: hex_alpha(0xf27777, 0.42),
            heatmap: [
                hex(0x1d222d),
                hex(0x1e324d),
                hex(0x224b7d),
                hex(0x3371b8),
                hex(0x5ca4f6),
            ],
        }
    }

    pub fn light() -> Self {
        Self {
            bg_canvas: hex(0xeceff4),
            bg_rail: hex(0xe5e9f0),
            bg_surface: hex(0xf7f8fa),
            bg_elevated: hex(0xffffff),
            bg_hover: hex(0xe7ecf3),
            bg_inset: hex(0xeef1f6),
            border: hex(0xcfd6e2),
            border_strong: hex(0x6f7a8e),
            text: hex(0x151a22),
            text_secondary: hex(0x394252),
            text_muted: hex(0x525d70),
            accent: hex(0x1b63b8),
            accent_hover: hex(0x155099),
            accent_ink: hex(0xffffff),
            accent_soft: hex_alpha(0x1b63b8, 0.11),
            accent_border: hex_alpha(0x1b63b8, 0.34),
            amber: hex(0x8c5608),
            amber_ink: hex(0xffffff),
            amber_soft: hex_alpha(0x8c5608, 0.10),
            amber_border: hex_alpha(0x8c5608, 0.32),
            danger: hex(0xb91c1c),
            danger_soft: hex_alpha(0xb91c1c, 0.09),
            danger_border: hex_alpha(0xb91c1c, 0.32),
            heatmap: [
                hex(0xe3e8f0),
                hex(0xc4d9f4),
                hex(0x89b6eb),
                hex(0x4688d6),
                hex(0x1b63b8),
            ],
        }
    }

    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }
}

/// Synchronizes `gpui-component`'s global theme tokens with KanalCast's Calm Cobalt palette.
pub fn sync_gpui_theme(mode: ThemeMode, window: Option<&mut Window>, cx: &mut App) {
    let comp_mode = if mode.is_dark() {
        ComponentThemeMode::Dark
    } else {
        ComponentThemeMode::Light
    };
    Theme::change(comp_mode, window, cx);

    let p = Palette::for_mode(mode);
    let theme = Theme::global_mut(cx);
    theme.font_family = "Segoe UI".into();
    theme.mono_font_family = "Consolas".into();
    theme.radius = gpui::px(8.0);
    theme.radius_lg = gpui::px(12.0);
    theme.colors.background = p.bg_canvas;
    theme.colors.foreground = p.text;
    theme.colors.border = p.border;
    theme.colors.input = p.border;
    theme.colors.ring = p.accent;
    theme.colors.primary = p.accent;
    theme.colors.primary_hover = p.accent_hover;
    theme.colors.primary_active = p.accent;
    theme.colors.primary_foreground = p.accent_ink;
    theme.colors.secondary = p.bg_elevated;
    theme.colors.secondary_hover = p.bg_hover;
    theme.colors.secondary_active = p.bg_inset;
    theme.colors.secondary_foreground = p.text;
    theme.colors.accent = p.accent_soft;
    theme.colors.accent_foreground = p.accent;
    theme.colors.muted = p.bg_inset;
    theme.colors.muted_foreground = p.text_muted;
    theme.colors.sidebar = p.bg_rail;
    theme.colors.sidebar_border = p.border;
    theme.colors.sidebar_foreground = p.text;
    theme.colors.sidebar_primary = p.accent;
    theme.colors.sidebar_primary_foreground = p.accent_ink;
    theme.colors.slider_bar = p.accent;
    theme.colors.slider_thumb = p.accent;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_and_light_palettes_have_distinct_backgrounds() {
        let dark = Palette::dark();
        let light = Palette::light();
        assert_ne!(dark.bg_canvas, light.bg_canvas);
        assert_ne!(dark.accent, light.accent);
        assert_eq!(ThemeMode::Dark.toggle(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.toggle(), ThemeMode::Dark);
    }
}
