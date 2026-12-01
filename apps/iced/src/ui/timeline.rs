use crate::domain::ThemeMode;
use crate::ui::app::Message;
use crate::ui::theme::{CalmPalette, with_alpha};
use iced::border::Radius;
use iced::mouse;
use iced::widget::canvas;
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};
use kanalcast_core::models::MontageSegment;

#[derive(Debug, Clone)]
pub struct TimelineCanvas {
    pub duration_sec: f64,
    pub playhead_sec: f64,
    pub clip_start_sec: f64,
    pub clip_end_sec: f64,
    pub is_montage: bool,
    pub montage_segments: Vec<MontageSegment>,
    pub chapter_starts: Vec<f64>,
    pub mode: ThemeMode,
}

impl canvas::Program<Message> for TimelineCanvas {
    type State = ();

    fn update(
        &self,
        _state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if let canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            if let Some(pos) = cursor.position_in(bounds) {
                let frac = (pos.x / bounds.width.max(1.0)).clamp(0.0, 1.0);
                return Some(canvas::Action::publish(Message::ScrubPermille(frac * 1000.0)));
            }
        }
        None
    }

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
        let w = bounds.width.max(1.0);
        let h = bounds.height.max(1.0);
        let dur = self.duration_sec.max(1.0);

        let bar_y = (h - 14.0).max(0.0) * 0.5;
        let bar_h = 14.0_f32.min(h);

        // Background track
        let track = canvas::Path::rounded_rectangle(
            Point::new(0.0, bar_y),
            Size::new(w, bar_h),
            Radius::from(4.0),
        );
        frame.fill(&track, p.bg_inset);
        frame.stroke(
            &track,
            canvas::Stroke::default()
                .with_color(p.border)
                .with_width(1.0),
        );

        // Either highlight montage scenes (amber/cobalt) or active In..Out clip window
        if self.is_montage && !self.montage_segments.is_empty() {
            for (idx, seg) in self.montage_segments.iter().enumerate() {
                let s_frac = (seg.start_sec / dur).clamp(0.0, 1.0) as f32;
                let e_frac = (seg.end_sec / dur).clamp(s_frac as f64, 1.0) as f32;
                let sx = s_frac * w;
                let sw = ((e_frac - s_frac) * w).max(4.0);
                let seg_color = if idx % 2 == 0 {
                    with_alpha(p.accent, 0.55)
                } else {
                    with_alpha(p.amber, 0.55)
                };
                frame.fill_rectangle(Point::new(sx, bar_y + 2.0), Size::new(sw, bar_h - 4.0), seg_color);
            }
        } else {
            let s_frac = (self.clip_start_sec / dur).clamp(0.0, 1.0) as f32;
            let e_frac = (self.clip_end_sec / dur).clamp(f64::from(s_frac), 1.0) as f32;
            let sx = s_frac * w;
            let sw = ((e_frac - s_frac) * w).max(4.0);
            frame.fill_rectangle(
                Point::new(sx, bar_y + 2.0),
                Size::new(sw, bar_h - 4.0),
                with_alpha(p.accent, 0.35),
            );
            frame.stroke_rectangle(
                Point::new(sx, bar_y + 1.0),
                Size::new(sw, bar_h - 2.0),
                canvas::Stroke::default()
                    .with_color(p.accent)
                    .with_width(1.5),
            );
        }

        // Chapter ticks
        for &ch_sec in &self.chapter_starts {
            let x = ((ch_sec / dur).clamp(0.0, 1.0) as f32) * w;
            frame.fill_rectangle(
                Point::new(x - 1.0, bar_y - 3.0),
                Size::new(2.0, bar_h + 6.0),
                with_alpha(p.amber, 0.85),
            );
        }

        // Active playhead cursor
        let px = ((self.playhead_sec / dur).clamp(0.0, 1.0) as f32) * (w - 3.0);
        frame.fill_rectangle(
            Point::new(px, 1.0),
            Size::new(3.0, h - 2.0),
            Color::WHITE,
        );
        frame.fill_rectangle(
            Point::new(px, 0.0),
            Size::new(3.0, 5.0),
            p.accent,
        );

        vec![frame.into_geometry()]
    }
}
