use super::error::DomainError;
use std::sync::Arc;

/// Validated normalized horizontal crop pan offset guaranteed finite and within `[-1.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PanOffset(f32);

impl PanOffset {
    pub const CENTER: Self = Self(0.0);

    pub fn try_new(value: f32) -> Result<Self, DomainError> {
        if !value.is_finite() {
            return Err(DomainError::NonFinitePanOffset);
        }
        Ok(Self(value.clamp(-1.0, 1.0)))
    }

    #[must_use]
    pub fn clamped(value: f32) -> Self {
        Self::try_new(value).unwrap_or(Self::CENTER)
    }

    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }

    /// Maps `[-1.0, 1.0]` to `[0.0, 1.0]` for layout calculations.
    #[must_use]
    pub fn normalized_unit(self) -> f32 {
        (self.0 + 1.0) * 0.5
    }
}

/// Video frame dimensions guaranteed positive (`>= 2`) and even for rawvideo FFmpeg pipelines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoDimensions {
    width: u32,
    height: u32,
}

impl VideoDimensions {
    pub fn try_new(width: u32, height: u32) -> Result<Self, DomainError> {
        if width < 2 || height < 2 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(DomainError::InvalidDimensions { width, height });
        }
        Ok(Self { width, height })
    }

    /// Proportionally scales source dimensions into `max_w x max_h` while keeping even alignment.
    #[must_use]
    pub fn from_source_scaled(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> Self {
        let sw = src_w.max(2) as f64;
        let sh = src_h.max(2) as f64;
        let mw = max_w.max(2) as f64;
        let mh = max_h.max(2) as f64;
        let scale = (mw / sw).min(mh / sh).min(1.0);
        let mut w = ((sw * scale).round() as u32).max(2);
        let mut h = ((sh * scale).round() as u32).max(2);
        if !w.is_multiple_of(2) {
            w = w.saturating_sub(1).max(2);
        }
        if !h.is_multiple_of(2) {
            h = h.saturating_sub(1).max(2);
        }
        Self::try_new(w, h).unwrap_or(Self {
            width: 2,
            height: 2,
        })
    }

    #[must_use]
    pub const fn width(self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(self) -> u32 {
        self.height
    }

    #[must_use]
    pub const fn rgba_byte_len(self) -> usize {
        (self.width as usize)
            .saturating_mul(self.height as usize)
            .saturating_mul(4)
    }
}

/// Validated non-empty clip range (`0.0 <= start_sec < end_sec`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipRange {
    start_sec: f64,
    end_sec: f64,
}

impl ClipRange {
    pub fn try_new(start_sec: f64, end_sec: f64) -> Result<Self, DomainError> {
        let valid = start_sec.is_finite()
            && end_sec.is_finite()
            && start_sec >= 0.0
            && end_sec > start_sec;
        if !valid {
            return Err(DomainError::InvalidClipRange {
                start_ms: (start_sec.max(0.0) * 1000.0) as u64,
                end_ms: (end_sec.max(0.0) * 1000.0) as u64,
            });
        }
        Ok(Self { start_sec, end_sec })
    }

    #[must_use]
    pub fn clamped(start_sec: f64, end_sec: f64, max_duration_sec: f64) -> Self {
        let max_d = if max_duration_sec.is_finite() {
            max_duration_sec.max(2.0)
        } else {
            30.0
        };
        let s = if start_sec.is_finite() {
            start_sec.clamp(0.0, (max_d - 1.0).max(0.0))
        } else {
            0.0
        };
        let e = if end_sec.is_finite() {
            end_sec.clamp((s + 1.0).min(max_d), max_d)
        } else {
            max_d
        };
        Self {
            start_sec: s,
            end_sec: e,
        }
    }

    #[must_use]
    pub const fn start_sec(self) -> f64 {
        self.start_sec
    }

    #[must_use]
    pub const fn end_sec(self) -> f64 {
        self.end_sec
    }

    #[must_use]
    pub fn duration_sec(self) -> f64 {
        (self.end_sec - self.start_sec).max(0.0)
    }
}

/// Playback playhead timestamp guaranteed finite and non-negative.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PlaybackPosition(f64);

impl PlaybackPosition {
    pub const ZERO: Self = Self(0.0);

    #[must_use]
    pub fn clamped(seconds: f64, max_duration_sec: f64) -> Self {
        let max_d = if max_duration_sec.is_finite() {
            max_duration_sec.max(1.0)
        } else {
            10.0
        };
        let clean = if seconds.is_finite() {
            seconds.clamp(0.0, max_d)
        } else {
            0.0
        };
        Self(clean)
    }

    #[must_use]
    pub const fn seconds(self) -> f64 {
        self.0
    }

    #[must_use]
    pub fn step_by(self, delta_sec: f64, max_duration_sec: f64) -> Self {
        Self::clamped(self.0 + delta_sec, max_duration_sec)
    }

    #[must_use]
    pub fn to_permille(self, max_duration_sec: f64) -> f32 {
        let max_d = max_duration_sec.max(1.0);
        ((self.0 / max_d) * 1000.0).clamp(0.0, 1000.0) as f32
    }

    #[must_use]
    pub fn from_permille(permille: f32, max_duration_sec: f64) -> Self {
        let max_d = max_duration_sec.max(1.0);
        let pct = f64::from(permille.clamp(0.0, 1000.0)) / 1000.0;
        Self::clamped(pct * max_d, max_d)
    }

    #[must_use]
    pub fn format_mm_ss(self) -> String {
        let total = self.0.max(0.0).floor() as u64;
        let mins = total / 60;
        let secs = total % 60;
        format!("{mins:02}:{secs:02}")
    }
}

/// Monotonically increasing identifier for decoded video frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct FrameSequence(u64);

impl FrameSequence {
    pub const ZERO: Self = Self(0);

    #[must_use]
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    #[must_use]
    pub const fn is_newer_than(self, other: Self) -> bool {
        self.0 > other.0
    }
}

/// Zero-copy shareable RGBA video frame buffer (`Arc<[u8]>` avoids deep pixel clones on UI updates).
#[derive(Debug, Clone)]
pub struct FrameBuffer {
    pub dims: VideoDimensions,
    pub pixels: Arc<[u8]>,
    pub timestamp: PlaybackPosition,
    pub seq: FrameSequence,
}

impl FrameBuffer {
    pub fn try_new(
        dims: VideoDimensions,
        rgba_pixels: Vec<u8>,
        timestamp: PlaybackPosition,
        seq: FrameSequence,
    ) -> Result<Self, DomainError> {
        let expected = dims.rgba_byte_len();
        if rgba_pixels.len() != expected {
            return Err(DomainError::InvalidRgbaBuffer {
                expected,
                actual: rgba_pixels.len(),
            });
        }
        Ok(Self {
            dims,
            pixels: Arc::from(rgba_pixels),
            timestamp,
            seq,
        })
    }
}

/// Validated non-empty YouTube title bounded to YouTube's 100-character limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YouTubeTitle(String);

impl YouTubeTitle {
    pub const MAX_CHARS: usize = 100;

    pub fn try_new(raw: impl AsRef<str>) -> Result<Self, DomainError> {
        let trimmed = raw.as_ref().trim();
        if trimmed.is_empty() {
            return Err(DomainError::EmptyTitle);
        }
        let char_count = trimmed.chars().count();
        if char_count > Self::MAX_CHARS {
            return Err(DomainError::TitleTooLong {
                len: char_count,
                max: Self::MAX_CHARS,
            });
        }
        Ok(Self(trimmed.to_string()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn char_len(&self) -> usize {
        self.0.chars().count()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn pan_offset_rejects_non_finite_and_clamps_bounds() {
        assert_eq!(PanOffset::try_new(f32::NAN), Err(DomainError::NonFinitePanOffset));
        assert_eq!(
            PanOffset::try_new(f32::INFINITY),
            Err(DomainError::NonFinitePanOffset)
        );
        assert_eq!(PanOffset::clamped(-2.5).value(), -1.0);
        assert_eq!(PanOffset::clamped(4.2).normalized_unit(), 1.0);
    }

    #[test]
    fn video_dimensions_enforce_positive_even_alignment() {
        assert!(VideoDimensions::try_new(641, 360).is_err());
        assert!(VideoDimensions::try_new(0, 360).is_err());
        let scaled = VideoDimensions::from_source_scaled(1001, 501, 544, 306);
        assert_eq!(scaled.width() % 2, 0);
        assert_eq!(scaled.height() % 2, 0);
        assert!(scaled.width() <= 544 && scaled.height() <= 306);
    }

    #[test]
    fn clip_range_and_frame_buffer_enforce_invariants() {
        assert!(ClipRange::try_new(10.0, 5.0).is_err());
        let clamped = ClipRange::clamped(-3.0, 200.0, 45.0);
        assert_eq!((clamped.start_sec(), clamped.end_sec()), (0.0, 45.0));

        let dims = VideoDimensions::try_new(4, 2).expect("valid even dims");
        assert!(
            FrameBuffer::try_new(dims, vec![0; 10], PlaybackPosition::ZERO, FrameSequence::ZERO)
                .is_err()
        );
        let ok = FrameBuffer::try_new(
            dims,
            vec![255; dims.rgba_byte_len()],
            PlaybackPosition::clamped(1.5, 10.0),
            FrameSequence::new(1),
        );
        assert!(ok.is_ok());
    }

    #[test]
    fn playback_position_permille_step_and_mm_ss() {
        let pos = PlaybackPosition::from_permille(500.0, 120.0);
        assert!((pos.seconds() - 60.0).abs() < 1e-6);
        assert_eq!(pos.format_mm_ss(), "01:00");
        assert!((pos.to_permille(120.0) - 500.0).abs() < 1e-4);

        let stepped = pos.step_by(90.0, 120.0);
        assert!((stepped.seconds() - 120.0).abs() < 1e-6);
        assert_eq!(stepped.step_by(-200.0, 120.0).seconds(), 0.0);
    }

    #[test]
    fn youtube_title_validates_empty_and_length_bound() {
        assert_eq!(YouTubeTitle::try_new("   "), Err(DomainError::EmptyTitle));
        let too_long = "x".repeat(YouTubeTitle::MAX_CHARS + 1);
        assert_eq!(
            YouTubeTitle::try_new(too_long),
            Err(DomainError::TitleTooLong {
                len: 101,
                max: YouTubeTitle::MAX_CHARS
            })
        );
        let ok = YouTubeTitle::try_new("  Judul Video Viral 2026  ").expect("valid title");
        assert_eq!(ok.as_str(), "Judul Video Viral 2026");
        assert_eq!(ok.char_len(), 22);
    }
}
