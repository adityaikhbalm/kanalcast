use anyhow::{Context, Result};
use gpui::RenderImage;
use image::{Frame, ImageBuffer, Rgba};
use kanalcast_core::http::kanalcast_temp_dir;
use smallvec::SmallVec;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn new_bg_command(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Scales `(src_w, src_h)` proportionally to fit inside `(max_w, max_h)` while ensuring
/// even positive pixel dimensions suitable for FFmpeg rawvideo frames.
pub fn scaled_even_dimensions(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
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
    (w, h)
}

/// Wraps an FFmpeg-emitted BGRA byte buffer directly into a GPUI `RenderImage` without
/// performing any CPU-side RGBA-to-BGRA channel swap.
pub fn build_render_image_from_bgra(
    width: u32,
    height: u32,
    bgra: Vec<u8>,
) -> Result<Arc<RenderImage>> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .context("Frame dimension overflow")?;
    anyhow::ensure!(
        bgra.len() == expected,
        "Unexpected BGRA frame byte length: got {}, expected {}",
        bgra.len(),
        expected
    );

    let buffer = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, bgra)
        .context("Failed to construct GPUI ImageBuffer from raw BGRA frame")?;
    let frame = Frame::new(buffer);
    Ok(Arc::new(RenderImage::new(SmallVec::from_elem(frame, 1))))
}

#[derive(Clone)]
pub struct VideoPlaybackFrame {
    pub seq: u64,
    pub timestamp_sec: f64,
    pub image: Arc<RenderImage>,
}

/// Bounded single-slot FFmpeg pipe decoder targeting GPUI `RenderImage` textures.
/// Keeps at most 1 active OS decode child and cancels older streams atomically via
/// a monotonic generation counter whenever seeking or pausing.
pub struct VideoFramePlayer {
    generation: Arc<AtomicU64>,
    active_child: Arc<Mutex<Option<Child>>>,
    latest_frame: Arc<Mutex<Option<VideoPlaybackFrame>>>,
    frame_seq: Arc<AtomicU64>,
}

impl Default for VideoFramePlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoFramePlayer {
    pub fn new() -> Self {
        Self {
            generation: Arc::new(AtomicU64::new(0)),
            active_child: Arc::new(Mutex::new(None)),
            latest_frame: Arc::new(Mutex::new(None)),
            frame_seq: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn stop(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.active_child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    pub fn clear_cached_frame(&self) {
        if let Ok(mut guard) = self.latest_frame.lock() {
            *guard = None;
        }
    }

    pub fn latest_frame(&self) -> Option<VideoPlaybackFrame> {
        self.latest_frame.lock().ok().and_then(|g| g.clone())
    }

    /// Decodes a single frame at `seek_sec` asynchronously in a background thread so
    /// scrubbing while paused feels instantaneous without blocking the GPUI UI thread.
    pub fn decode_frame_async(
        &self,
        ffmpeg_bin: String,
        video_path: PathBuf,
        seek_sec: f64,
        out_w: u32,
        out_h: u32,
    ) {
        self.stop();
        let gen = self.generation.load(Ordering::SeqCst);
        let gen_ref = Arc::clone(&self.generation);
        let latest_ref = Arc::clone(&self.latest_frame);
        let seq_ref = Arc::clone(&self.frame_seq);
        let child_slot = Arc::clone(&self.active_child);

        std::thread::spawn(move || {
            let Ok(mut child) = spawn_ffmpeg_bgra_pipe(
                &ffmpeg_bin,
                &video_path,
                seek_sec.max(0.0),
                out_w,
                out_h,
                None,
                true,
            ) else {
                return;
            };

            let Some(mut stdout) = child.stdout.take() else {
                let _ = child.kill();
                let _ = child.wait();
                return;
            };

            if gen_ref.load(Ordering::SeqCst) != gen {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }

            if let Ok(mut guard) = child_slot.lock() {
                *guard = Some(child);
            }

            let byte_len = (out_w as usize) * (out_h as usize) * 4;
            let mut buf = vec![0u8; byte_len];
            let read_ok = stdout.read_exact(&mut buf).is_ok();

            if let Ok(mut guard) = child_slot.lock() {
                if let Some(mut child) = guard.take() {
                    let _ = child.wait();
                }
            }

            if !read_ok || gen_ref.load(Ordering::SeqCst) != gen {
                return;
            }

            if let Ok(image) = build_render_image_from_bgra(out_w, out_h, buf) {
                let seq = seq_ref.fetch_add(1, Ordering::SeqCst) + 1;
                if let Ok(mut slot) = latest_ref.lock() {
                    *slot = Some(VideoPlaybackFrame {
                        seq,
                        timestamp_sec: seek_sec.max(0.0),
                        image,
                    });
                }
            }
        });
    }

    /// Streams raw BGRA frames at `fps` starting from `start_sec` until stopped or EOF.
    pub fn start_playback_stream(
        &self,
        ffmpeg_bin: String,
        video_path: PathBuf,
        start_sec: f64,
        out_w: u32,
        out_h: u32,
        fps: u32,
    ) {
        self.stop();
        let gen = self.generation.load(Ordering::SeqCst);
        let gen_ref = Arc::clone(&self.generation);
        let latest_ref = Arc::clone(&self.latest_frame);
        let seq_ref = Arc::clone(&self.frame_seq);
        let child_slot = Arc::clone(&self.active_child);

        std::thread::spawn(move || {
            let safe_fps = fps.clamp(1, 60);
            let Ok(mut child) = spawn_ffmpeg_bgra_pipe(
                &ffmpeg_bin,
                &video_path,
                start_sec.max(0.0),
                out_w,
                out_h,
                Some(safe_fps),
                false,
            ) else {
                return;
            };

            let Some(mut stdout) = child.stdout.take() else {
                let _ = child.kill();
                let _ = child.wait();
                return;
            };

            if gen_ref.load(Ordering::SeqCst) != gen {
                let _ = child.kill();
                let _ = child.wait();
                return;
            }

            if let Ok(mut guard) = child_slot.lock() {
                *guard = Some(child);
            }

            let frame_bytes = (out_w as usize) * (out_h as usize) * 4;
            let frame_interval = Duration::from_secs_f64(1.0 / safe_fps as f64);
            let stream_started = Instant::now();
            let mut frame_index = 0u64;

            while gen_ref.load(Ordering::SeqCst) == gen {
                let mut buf = vec![0u8; frame_bytes];
                if stdout.read_exact(&mut buf).is_err() {
                    break;
                }
                if gen_ref.load(Ordering::SeqCst) != gen {
                    break;
                }

                if let Ok(image) = build_render_image_from_bgra(out_w, out_h, buf) {
                    let timestamp_sec = start_sec.max(0.0) + (frame_index as f64 / safe_fps as f64);
                    let seq = seq_ref.fetch_add(1, Ordering::SeqCst) + 1;
                    if let Ok(mut slot) = latest_ref.lock() {
                        *slot = Some(VideoPlaybackFrame {
                            seq,
                            timestamp_sec,
                            image,
                        });
                    }
                }

                frame_index += 1;
                let target_elapsed = frame_interval.mul_f64(frame_index as f64);
                let now_elapsed = stream_started.elapsed();
                if target_elapsed > now_elapsed {
                    std::thread::sleep(target_elapsed - now_elapsed);
                }
            }

            if let Ok(mut guard) = child_slot.lock() {
                if let Some(mut c) = guard.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
        });
    }
}

impl Drop for VideoFramePlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn spawn_ffmpeg_bgra_pipe(
    ffmpeg_bin: &str,
    video_path: &Path,
    seek_sec: f64,
    out_w: u32,
    out_h: u32,
    fps: Option<u32>,
    single_frame: bool,
) -> Result<Child> {
    let mut cmd = new_bg_command(ffmpeg_bin);
    let vf = match fps {
        Some(rate) => format!("scale={out_w}:{out_h},fps={rate}"),
        None => format!("scale={out_w}:{out_h}"),
    };
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-ss",
        &format!("{seek_sec:.3}"),
        "-i",
    ])
    .arg(video_path)
    .args(["-an", "-sn", "-vf", &vf]);

    if single_frame {
        cmd.args(["-frames:v", "1"]);
    }

    cmd.args(["-f", "rawvideo", "-pix_fmt", "bgra", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    cmd.spawn()
        .with_context(|| format!("Failed to spawn ffmpeg frame pipe '{}'", ffmpeg_bin))
}

/// Generates a 10-second 1280x720 24fps H.264 animated test MP4 with audio inside
/// KanalCast's temp directory so the GPUI Studio spike can demonstrate live video
/// playback, 9:16 crop overlay, and real FFmpeg vertical rendering in one click.
pub fn generate_demo_video(ffmpeg_bin: &str) -> Result<PathBuf> {
    let out_dir = kanalcast_temp_dir().join("kanalcast_gpui_demo");
    std::fs::create_dir_all(&out_dir)?;
    let out_path = out_dir.join("demo_studio_16x9.mp4");

    let status = new_bg_command(ffmpeg_bin)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1280x720:rate=24:duration=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=10",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-shortest",
        ])
        .arg(&out_path)
        .status()
        .with_context(|| format!("Failed to run ffmpeg demo generator '{}'", ffmpeg_bin))?;

    anyhow::ensure!(status.success(), "FFmpeg demo video generation failed");
    Ok(out_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kanalcast_core::config::AppConfig;
    use kanalcast_core::media::MediaEngine;

    #[test]
    fn scaled_even_dimensions_preserves_aspect_and_alignment() {
        assert_eq!(scaled_even_dimensions(1920, 1080, 960, 540), (960, 540));
        let (w, h) = scaled_even_dimensions(1280, 720, 640, 360);
        assert_eq!((w, h), (640, 360));
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);

        let (odd_w, odd_h) = scaled_even_dimensions(1001, 501, 640, 360);
        assert_eq!(odd_w % 2, 0);
        assert_eq!(odd_h % 2, 0);
    }

    #[test]
    fn bgra_buffer_builds_render_image_without_swapping() {
        let width = 4u32;
        let height = 2u32;
        // Blue pixel in BGRA order: [B=255, G=0, R=0, A=255]
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            pixels.extend_from_slice(&[255, 0, 0, 255]);
        }

        let img = build_render_image_from_bgra(width, height, pixels)
            .expect("valid BGRA buffer should construct RenderImage");
        let bytes = img.as_bytes(0).expect("frame 0 present");
        assert_eq!(&bytes[0..4], &[255, 0, 0, 255]);
        assert!(build_render_image_from_bgra(width, height, vec![0; 3]).is_err());
    }

    #[test]
    fn decode_single_frame_real_ffmpeg_smoke_test() {
        let cfg = AppConfig::default();
        let engine = MediaEngine::from_config(&cfg);
        if engine.check_ffmpeg().is_err() {
            return;
        }

        let demo = generate_demo_video(&cfg.ffmpeg_bin).expect("generate demo MP4");
        let (w, h) = scaled_even_dimensions(1280, 720, 640, 360);
        let mut child = spawn_ffmpeg_bgra_pipe(&cfg.ffmpeg_bin, &demo, 1.0, w, h, None, true)
            .expect("spawn ffmpeg single frame pipe");
        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        stdout
            .read_exact(&mut buf)
            .expect("read exact BGRA frame bytes");
        let _ = child.wait();

        let render_img = build_render_image_from_bgra(w, h, buf).expect("build RenderImage");
        let size = render_img.size(0);
        assert_eq!(i32::from(size.width), w as i32);
        assert_eq!(i32::from(size.height), h as i32);

        let _ = std::fs::remove_file(&demo);
    }
}
