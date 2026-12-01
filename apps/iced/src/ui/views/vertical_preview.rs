use crate::application::AppModel;
use crate::domain::{Locale, PlatformTarget, SubtitlePreset};
use crate::ui::app::Message;
use crate::ui::theme::{BadgeTone, CalmPalette, badge, with_alpha};
use iced::border::Radius;
use iced::widget::{column, container, image, row, space, stack, text};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Fill, Length};

pub const PHONE_WIDTH: f32 = 172.0;
pub const PHONE_HEIGHT: f32 = 306.0;

pub fn view<'a>(
    model: &'a AppModel,
    cached_handle: Option<&'a image::Handle>,
    stage_width: f32,
    stage_height: f32,
) -> Element<'a, Message> {
    let mode = model.theme_mode;
    let p = CalmPalette::for_mode(mode);
    let is_en = model.locale == Locale::En;
    let studio = &model.studio;

    let video_bg: Element<'a, Message> = if let Some(handle) = cached_handle {
        image(handle.clone())
            .width(Length::Fixed(PHONE_WIDTH))
            .height(Length::Fixed(PHONE_HEIGHT))
            .content_fit(ContentFit::Cover)
            .into()
    } else {
        container(
            column![
                text("9:16 Feed").size(13).color(p.text_secondary),
                text(if is_en { "TikTok / Reels / Shorts" } else { "Pratinjau Vertikal" })
                    .size(11)
                    .color(p.text_muted),
            ]
            .spacing(4)
            .align_x(Alignment::Center),
        )
        .width(Length::Fixed(PHONE_WIDTH))
        .height(Length::Fixed(PHONE_HEIGHT))
        .center_x(Length::Fixed(PHONE_WIDTH))
        .center_y(Length::Fixed(PHONE_HEIGHT))
        .into()
    };

    let (sub_bg, sub_fg, sub_border) = match studio.subtitle_preset {
        SubtitlePreset::Cobalt => (with_alpha(p.bg_canvas, 0.78), p.accent, p.accent_border),
        SubtitlePreset::Karaoke => (
            with_alpha(p.bg_canvas, 0.80),
            Color::from_rgb(0.22, 0.85, 0.66),
            Color::from_rgba(0.22, 0.85, 0.66, 0.45),
        ),
        SubtitlePreset::Amber => (with_alpha(p.bg_canvas, 0.80), p.amber, p.amber_border),
        SubtitlePreset::Box => (with_alpha(p.accent, 0.90), p.accent_ink, p.accent),
        SubtitlePreset::Classic => (Color::TRANSPARENT, Color::WHITE, Color::TRANSPARENT),
    };

    let caption_excerpt = match studio.platform_target {
        PlatformTarget::YouTubeShorts => studio.shorts_title.as_str(),
        PlatformTarget::Instagram => studio.ig_caption.as_str(),
        PlatformTarget::TikTok => studio.tt_caption.as_str(),
        PlatformTarget::Facebook => studio.fb_title.as_str(),
        _ => studio.yt_title.as_str(),
    };
    let short_caption: String = caption_excerpt
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(44)
        .collect();

    let hud_top = row![
        text(if is_en { "Following  |  For You" } else { "Mengikuti  |  Untuk Anda" })
            .size(10)
            .color(Color::WHITE),
    ]
    .align_y(Alignment::Center);

    let subtitle_sample = if studio.burn_subtitles {
        container(
            text(if is_en {
                "KEY HOOK IN SAFE ZONE"
            } else {
                "HOOK UTAMA ZONA AMAN"
            })
            .size(10)
            .color(sub_fg),
        )
        .padding([4, 8])
        .style(move |_| container::Style {
            background: Some(Background::Color(sub_bg)),
            border: Border {
                color: sub_border,
                width: 1.0,
                radius: Radius::from(5.0),
            },
            ..Default::default()
        })
    } else {
        container(space().width(0).height(0))
    };

    let side_actions = column![
        badge("Like", BadgeTone::Danger, mode),
        badge("Chat", BadgeTone::Neutral, mode),
        badge("Save", BadgeTone::Accent, mode),
        badge("Send", BadgeTone::Neutral, mode),
    ]
    .spacing(5)
    .align_x(Alignment::Center);

    let bottom_meta = column![
        text("@kanalcast_studio").size(10).color(p.accent),
        text(if short_caption.is_empty() {
            if is_en {
                "Ready for vertical publish"
            } else {
                "Siap tayang 9:16"
            }
            .to_string()
        } else {
            short_caption
        })
        .size(10)
        .color(Color::WHITE)
        .wrapping(text::Wrapping::WordOrGlyph),
    ]
    .spacing(2);

    let hud_layer = container(
        column![
            container(hud_top).width(Fill).center_x(Fill),
            space().height(Fill),
            row![
                container(bottom_meta).width(Fill),
                side_actions,
            ]
            .spacing(6)
            .align_y(Alignment::End),
            container(subtitle_sample).width(Fill).center_x(Fill),
        ]
        .spacing(6)
        .width(Fill)
        .height(Fill),
    )
    .width(Length::Fixed(PHONE_WIDTH))
    .height(Length::Fixed(PHONE_HEIGHT))
    .padding(8)
    .style(|_| container::Style {
        background: Some(Background::Color(Color::from_rgba(0.03, 0.04, 0.06, 0.30))),
        ..Default::default()
    });

    let phone_bezel = container(
        stack![video_bg, hud_layer]
            .width(Length::Fixed(PHONE_WIDTH))
            .height(Length::Fixed(PHONE_HEIGHT)),
    )
    .clip(true)
    .style(move |_| container::Style {
        background: Some(Background::Color(Color::BLACK)),
        border: Border {
            color: p.accent_border,
            width: 2.0,
            radius: Radius::from(18.0),
        },
        ..Default::default()
    });

    container(phone_bezel)
        .width(Length::Fixed(stage_width))
        .height(Length::Fixed(stage_height))
        .center_x(Length::Fixed(stage_width))
        .center_y(Length::Fixed(stage_height))
        .into()
}
