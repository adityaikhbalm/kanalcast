use crate::domain::{SafeZoneGeometry, ThemeMode};
use crate::ui::theme::{CalmPalette, with_alpha};
use iced::alignment;
use iced::mouse;
use iced::widget::{canvas, text};
use iced::{Color, Pixels, Point, Rectangle, Renderer, Size, Theme};

#[derive(Debug, Clone, Copy)]
pub struct SafeZoneCanvas {
    pub geometry: SafeZoneGeometry,
    pub mode: ThemeMode,
    pub is_en: bool,
}

impl<Message> canvas::Program<Message> for SafeZoneCanvas {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry<Renderer>> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let p = CalmPalette::for_mode(self.mode);
        let w = bounds.width;
        let h = bounds.height;

        let left_x = w * self.geometry.left_frac;
        let box_w = w * self.geometry.width_frac;
        let right_x = left_x + box_w;

        let scrim = with_alpha(p.bg_canvas, 0.64);
        if self.geometry.show_side_dimmers {
            if left_x > 1.0 {
                frame.fill_rectangle(Point::ORIGIN, Size::new(left_x, h), scrim);
            }
            if right_x < w - 1.0 {
                frame.fill_rectangle(
                    Point::new(right_x, 0.0),
                    Size::new((w - right_x).max(0.0), h),
                    scrim,
                );
            }
        }

        // Subtle rule-of-thirds composition guides inside 9:16 crop
        let guide_stroke = canvas::Stroke::default()
            .with_color(with_alpha(Color::WHITE, 0.16))
            .with_width(1.0);
        for third in [1.0_f32 / 3.0, 2.0_f32 / 3.0] {
            let vx = left_x + box_w * third;
            let hy = h * third;
            frame.stroke(&canvas::Path::line(Point::new(vx, 0.0), Point::new(vx, h)), guide_stroke);
            frame.stroke(
                &canvas::Path::line(Point::new(left_x, hy), Point::new(right_x, hy)),
                guide_stroke,
            );
        }

        let top_dead_h = h * self.geometry.safe_header_frac;
        let bot_dead_h = h * self.geometry.safe_bottom_frac;
        let ui_w = box_w * self.geometry.safe_right_frac;

        frame.fill_rectangle(
            Point::new(left_x, 0.0),
            Size::new(box_w, top_dead_h),
            with_alpha(p.accent, 0.16),
        );
        frame.fill_text(canvas::Text {
            content: "9:16 Safe Header".to_string(),
            position: Point::new(left_x + box_w * 0.5, top_dead_h * 0.5),
            color: p.text,
            size: Pixels(11.0),
            align_x: text::Alignment::Center,
            align_y: alignment::Vertical::Center,
            ..canvas::Text::default()
        });

        let mid_h = (h - top_dead_h - bot_dead_h).max(0.0);
        frame.fill_rectangle(
            Point::new(right_x - ui_w, top_dead_h),
            Size::new(ui_w, mid_h),
            with_alpha(p.amber, 0.16),
        );
        frame.fill_text(canvas::Text {
            content: "UI".to_string(),
            position: Point::new(right_x - ui_w * 0.5, top_dead_h + mid_h * 0.5),
            color: p.amber,
            size: Pixels(11.0),
            align_x: text::Alignment::Center,
            align_y: alignment::Vertical::Center,
            ..canvas::Text::default()
        });

        frame.fill_rectangle(
            Point::new(left_x, h - bot_dead_h),
            Size::new(box_w, bot_dead_h),
            with_alpha(p.danger, 0.22),
        );
        frame.fill_text(canvas::Text {
            content: if self.is_en {
                "Caption & Controls Zone".to_string()
            } else {
                "Zona Mati Caption & Kontrol".to_string()
            },
            position: Point::new(left_x + box_w * 0.5, h - bot_dead_h * 0.5),
            color: p.text,
            size: Pixels(11.0),
            align_x: text::Alignment::Center,
            align_y: alignment::Vertical::Center,
            ..canvas::Text::default()
        });

        let border_stroke = canvas::Stroke::default()
            .with_color(Color { a: 0.95, ..p.accent })
            .with_width(2.0);
        frame.stroke_rectangle(
            Point::new(left_x + 1.0, 1.0),
            Size::new((box_w - 2.0).max(2.0), (h - 2.0).max(2.0)),
            border_stroke,
        );

        vec![frame.into_geometry()]
    }
}
