use super::value_objects::PanOffset;
use kanalcast_core::models::{MontageSegment, VerticalCropMode};

/// Normalized `[0.0..=1.0]` 9:16 crop & safe-zone geometry overlaid on the 16:9 stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SafeZoneGeometry {
    pub left_frac: f32,
    pub top_frac: f32,
    pub width_frac: f32,
    pub height_frac: f32,
    pub safe_header_frac: f32,
    pub safe_right_frac: f32,
    pub safe_bottom_frac: f32,
    pub show_side_dimmers: bool,
}

#[must_use]
pub fn compute_safe_zone(
    crop_mode: VerticalCropMode,
    pan: PanOffset,
    src_w: u32,
    src_h: u32,
) -> SafeZoneGeometry {
    let aspect = (src_w.max(1) as f32) / (src_h.max(1) as f32);
    let target_9_16 = 9.0_f32 / 16.0_f32;
    let show_side_dimmers = !matches!(
        crop_mode,
        VerticalCropMode::PadBlur | VerticalCropMode::PadSolid
    );

    let width_frac = if show_side_dimmers {
        (target_9_16 / aspect).clamp(0.22, 1.0)
    } else {
        1.0
    };

    let max_left = (1.0 - width_frac).max(0.0);
    SafeZoneGeometry {
        left_frac: pan.normalized_unit() * max_left,
        top_frac: 0.0,
        width_frac,
        height_frac: 1.0,
        safe_header_frac: 0.11,
        safe_right_frac: 0.16,
        safe_bottom_frac: 0.24,
        show_side_dimmers,
    }
}

#[must_use]
pub fn compute_montage_duration_sec(segments: &[MontageSegment], crossfade: bool) -> f64 {
    if segments.is_empty() {
        return 0.0;
    }
    let total: f64 = segments
        .iter()
        .map(|s| (s.end_sec - s.start_sec).max(0.0))
        .sum();
    if crossfade && segments.len() > 1 {
        let overlap = (segments.len() - 1) as f64 * 0.35;
        (total - overlap).max(0.5)
    } else {
        total
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn safe_zone_tracks_pan_and_padding_modes() {
        let center = compute_safe_zone(VerticalCropMode::Crop, PanOffset::CENTER, 1920, 1080);
        assert!(center.show_side_dimmers);
        assert!(center.width_frac > 0.30 && center.width_frac < 0.35);

        let left = compute_safe_zone(VerticalCropMode::Crop, PanOffset::clamped(-1.0), 1920, 1080);
        assert!((left.left_frac - 0.0).abs() < 1e-4);

        let right = compute_safe_zone(VerticalCropMode::Crop, PanOffset::clamped(1.0), 1920, 1080);
        assert!((right.left_frac + right.width_frac - 1.0).abs() < 1e-4);

        let blur = compute_safe_zone(VerticalCropMode::PadBlur, PanOffset::clamped(0.5), 1920, 1080);
        assert!(!blur.show_side_dimmers);
        assert!((blur.width_frac - 1.0).abs() < 1e-4);
    }

    #[test]
    fn montage_duration_accounts_for_crossfade_overlap() {
        let segs = vec![
            MontageSegment {
                start_sec: 1.0,
                end_sec: 5.0,
                role: "Hook".into(),
                note: String::new(),
            },
            MontageSegment {
                start_sec: 10.0,
                end_sec: 16.0,
                role: "Payoff".into(),
                note: String::new(),
            },
        ];
        assert!((compute_montage_duration_sec(&segs, false) - 10.0).abs() < 1e-6);
        assert!((compute_montage_duration_sec(&segs, true) - 9.65).abs() < 1e-6);
    }
}
