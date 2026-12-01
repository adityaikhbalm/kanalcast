use crate::theme::Palette;
use gpui::*;
use gpui_component::StyledExt;

pub fn panel_card(p: &Palette) -> Div {
    div()
        .v_flex()
        .min_w_0()
        .gap_3()
        .p(px(16.0))
        .rounded(px(12.0))
        .bg(p.bg_surface)
        .border_1()
        .border_color(p.border)
}

pub fn inset_card(p: &Palette) -> Div {
    div()
        .v_flex()
        .min_w_0()
        .gap_2()
        .p(px(12.0))
        .rounded(px(8.0))
        .bg(p.bg_inset)
        .border_1()
        .border_color(p.border)
}

pub fn tag_badge(
    text: impl Into<SharedString>,
    bg: Hsla,
    fg: Hsla,
    border: Hsla,
) -> Div {
    div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_xs()
        .font_semibold()
        .text_color(fg)
        .child(text.into())
}

pub fn pill_tab(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    p: &Palette,
) -> Stateful<Div> {
    let (bg, fg, border) = if active {
        (p.accent, p.accent_ink, p.accent)
    } else {
        (p.bg_inset, p.text_secondary, p.border)
    };
    let hover_bg = if active { p.accent_hover } else { p.bg_hover };

    div()
        .id(ElementId::Name(id.into()))
        .cursor_pointer()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .hover(move |s| s.bg(hover_bg))
        .text_xs()
        .font_semibold()
        .text_color(fg)
        .child(label.into())
}

pub fn kv_row(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    p: &Palette,
) -> Div {
    div()
        .h_flex()
        .justify_between()
        .gap_3()
        .py(px(6.0))
        .border_b_1()
        .border_color(p.border)
        .child(div().text_xs().text_color(p.text_muted).child(label.into()))
        .child(
            div()
                .text_xs()
                .font_semibold()
                .text_color(p.text)
                .child(value.into()),
        )
}
