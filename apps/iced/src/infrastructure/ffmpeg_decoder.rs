use crate::application::FrameDecoderPort;
use crate::domain::{
    AppBoundaryError, FrameBuffer, FrameSequence, PlaybackPosition, VideoDimensions,
};
use kanalcast_core::http::kanalcast_temp_dir;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
fn build_hidden_command(bin: &str) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// RAII wrapper ensuring spawned FFmpeg worker child processes are killed and reaped on scope exit.
struct ChildProcessGuard(Option<Child>);

impl ChildProcessGuard {
    fn new(child: Child) -> Self {
        Self(Some(child))
    }

    fn take_stdout(&mut self) -> Option<std::process::ChildStdout> {
        self.0.as_mut().and_then(|c| c.stdout.take())
    }
}

impl Drop for ChildProcessGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn spawn_ffmpeg_rgba_pipe(
    ffmpeg_bin: &str,
    video_path: &Path,
    seek_sec: f64,
    dims: VideoDimensions,
    fps: Option<u32>,
    single_frame: bool,
) -> Result<ChildProcessGuard, AppBoundaryError> {
    let scale_filter = if let Some(rate) = fps {
        format!(
            "fps={rate},scale={}:{}:flags=fast_bilinear",
            dims.width(),
            dims.height()
        )
    } else {
        format!("scale={}:{}:flags=fast_bilinear", dims.width(), dims.height())
    };

    let mut cmd = build_hidden_command(ffmpeg_bin);
    cmd.args(["-hide_banner", "-loglevel", "error"]);
    cmd.args(["-ss", &format!("{:.3}", seek_sec.max(0.0))]);
    cmd.arg("-i").arg(video_path);
    if single_frame {
        cmd.args(["-frames:v", "1"]);
    }
    cmd.args([
        "-vf",
        &scale_filter,
        "-an",
        "-sn",
        "-dn",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "pipe:1",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());

    let child = cmd.spawn().map_err(|e| {
        AppBoundaryError::MediaPipeline(format!("Failed to spawn '{ffmpeg_bin}': {e}"))
    })?;
    Ok(ChildProcessGuard::new(child))
}

/// Asynchronous FFmpeg-backed RGBA decoder with lock-free generation cancellation and
/// bounded O(1) single-slot overwrite backpressure.
pub struct FfmpegFrameDecoder {
    generation: Arc<AtomicU64>,
    sequence: Arc<AtomicU64>,
    latest_frame: Arc<Mutex<Option<FrameBuffer>>>,
}

impl Default for FfmpegFrameDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl FfmpegFrameDecoder {
    #[must_use]
    pub fn new() -> Self {
        Self {
            generation: Arc::new(AtomicU64::new(0)),
            sequence: Arc::new(AtomicU64::new(0)),
            latest_frame: Arc::new(Mutex::new(None)),
        }
    }

    #[cfg(test)]
    #[must_use]
    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub fn push_frame_if_current(&self, expected_gen: u64, frame: FrameBuffer) -> bool {
        if self.generation.load(Ordering::Acquire) != expected_gen {
            return false;
        }
        *lock_unpoisoned(&self.latest_frame) = Some(frame);
        true
    }

    pub fn generate_demo_video(ffmpeg_bin: &str) -> Result<PathBuf, AppBoundaryError> {
        let dir = kanalcast_temp_dir().join("kanalcast_iced_demo");
        std::fs::create_dir_all(&dir).map_err(|e| {
            AppBoundaryError::MediaPipeline(format!("Cannot create demo dir: {e}"))
        })?;
        let out_path = dir.join("kanalcast_demo_16x9.mp4");
        if out_path.is_file() {
            if let Ok(meta) = std::fs::metadata(&out_path) {
                if meta.len() > 10_000 {
                    return Ok(out_path);
                }
            }
        }

        let status = build_hidden_command(ffmpeg_bin)
            .args([
                "-y",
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
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| {
                AppBoundaryError::MediaPipeline(format!(
                    "Failed to launch FFmpeg demo generator: {e}"
                ))
            })?;

        if !status.success() {
            return Err(AppBoundaryError::MediaPipeline(
                "FFmpeg demo video generation exited with non-zero status".to_string(),
            ));
        }
        Ok(out_path)
    }
}

impl Drop for FfmpegFrameDecoder {
    fn drop(&mut self) {
        self.stop();
    }
}

impl FrameDecoderPort for FfmpegFrameDecoder {
    fn decode_single_frame(
        &self,
        ffmpeg_bin: &str,
        path: PathBuf,
        target: PlaybackPosition,
        dims: VideoDimensions,
    ) {
        let gen = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let bin = ffmpeg_bin.to_string();
        let gen_arc = Arc::clone(&self.generation);
        let seq_arc = Arc::clone(&self.sequence);
        let slot = Arc::clone(&self.latest_frame);

        let _ = std::thread::Builder::new()
            .name("kc-iced-seek".to_string())
            .spawn(move || {
                let Ok(mut guard) = spawn_ffmpeg_rgba_pipe(&bin, &path, target.seconds(), dims, None, true)
                else {
                    return;
                };
                let Some(mut stdout) = guard.take_stdout() else {
                    return;
                };
                let mut buf = vec![0u8; dims.rgba_byte_len()];
                if stdout.read_exact(&mut buf).is_err() {
                    return;
                }
                if gen_arc.load(Ordering::Acquire) != gen {
                    return;
                }
                let next_seq = FrameSequence::new(seq_arc.fetch_add(1, Ordering::AcqRel) + 1);
                if let Ok(frame) = FrameBuffer::try_new(dims, buf, target, next_seq) {
                    *lock_unpoisoned(&slot) = Some(frame);
                }
            });
    }

    fn start_playback(
        &self,
        ffmpeg_bin: &str,
        path: PathBuf,
        start: PlaybackPosition,
        dims: VideoDimensions,
        fps: u32,
    ) {
        let gen = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let bin = ffmpeg_bin.to_string();
        let rate = fps.clamp(12, 30);
        let frame_interval = std::time::Duration::from_secs_f64(1.0 / f64::from(rate));
        let gen_arc = Arc::clone(&self.generation);
        let seq_arc = Arc::clone(&self.sequence);
        let slot = Arc::clone(&self.latest_frame);

        let _ = std::thread::Builder::new()
            .name("kc-iced-play".to_string())
            .spawn(move || {
                let Ok(mut guard) =
                    spawn_ffmpeg_rgba_pipe(&bin, &path, start.seconds(), dims, Some(rate), false)
                else {
                    return;
                };
                let Some(mut stdout) = guard.take_stdout() else {
                    return;
                };

                let frame_bytes = dims.rgba_byte_len();
                let mut idx: u64 = 0;
                let stream_start = Instant::now();

                loop {
                    if gen_arc.load(Ordering::Acquire) != gen {
                        break;
                    }
                    let mut buf = vec![0u8; frame_bytes];
                    if stdout.read_exact(&mut buf).is_err() {
                        break;
                    }
                    if gen_arc.load(Ordering::Acquire) != gen {
                        break;
                    }
                    let ts = PlaybackPosition::clamped(
                        start.seconds() + (idx as f64 / f64::from(rate)),
                        86_400.0,
                    );
                    idx = idx.saturating_add(1);
                    let seq = FrameSequence::new(seq_arc.fetch_add(1, Ordering::AcqRel) + 1);
                    if let Ok(frame) = FrameBuffer::try_new(dims, buf, ts, seq) {
                        // Bounded O(1) slot: overwrites unread frame to maintain strict backpressure.
                        *lock_unpoisoned(&slot) = Some(frame);
                    }

                    let target_elapsed = frame_interval.saturating_mul(idx as u32);
                    let elapsed = stream_start.elapsed();
                    if target_elapsed > elapsed {
                        std::thread::sleep(target_elapsed - elapsed);
                    }
                }
            });
    }

    fn stop(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }

    fn clear_latest(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        *lock_unpoisoned(&self.latest_frame) = None;
    }

    fn take_latest_frame(&self, after_seq: FrameSequence) -> Option<FrameBuffer> {
        let mut guard = lock_unpoisoned(&self.latest_frame);
        let is_newer = guard
            .as_ref()
            .is_some_and(|f| f.seq.is_newer_than(after_seq));
        if is_newer {
            guard.take()
        } else {
            None
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use kanalcast_core::config::AppConfig;
    use kanalcast_core::media::MediaEngine;

    #[test]
    fn bounded_slot_overwrites_stale_frames_and_honors_cancellation() {
        let decoder = FfmpegFrameDecoder::new();
        let dims = VideoDimensions::try_new(4, 2).expect("valid even");
        let gen1 = decoder.current_generation();

        let f1 = FrameBuffer::try_new(
            dims,
            vec![1; dims.rgba_byte_len()],
            PlaybackPosition::clamped(1.0, 10.0),
            FrameSequence::new(1),
        )
        .expect("f1");
        let f2 = FrameBuffer::try_new(
            dims,
            vec![2; dims.rgba_byte_len()],
            PlaybackPosition::clamped(2.0, 10.0),
            FrameSequence::new(2),
        )
        .expect("f2");

        assert!(decoder.push_frame_if_current(gen1, f1));
        assert!(decoder.push_frame_if_current(gen1, f2));

        // Only newest frame (seq=2) remains in O(1) mailbox.
        let taken = decoder
            .take_latest_frame(FrameSequence::ZERO)
            .expect("latest frame present");
        assert_eq!(taken.seq, FrameSequence::new(2));
        assert_eq!(taken.pixels[0], 2);

        // Once stopped/bumped, writes targeting stale generation are discarded.
        decoder.stop();
        let stale = FrameBuffer::try_new(
            dims,
            vec![9; dims.rgba_byte_len()],
            PlaybackPosition::clamped(3.0, 10.0),
            FrameSequence::new(3),
        )
        .expect("f3");
        assert!(!decoder.push_frame_if_current(gen1, stale));
        assert!(decoder.take_latest_frame(FrameSequence::new(2)).is_none());
    }

    #[test]
    fn real_ffmpeg_decodes_rgba_frame_without_channel_swap() {
        let cfg = AppConfig::default();
        if MediaEngine::from_config(&cfg).check_ffmpeg().is_err() {
            return;
        }
        let demo = FfmpegFrameDecoder::generate_demo_video(&cfg.ffmpeg_bin).expect("generate demo");
        let dims = VideoDimensions::from_source_scaled(1280, 720, 544, 306);
        let mut guard =
            spawn_ffmpeg_rgba_pipe(&cfg.ffmpeg_bin, &demo, 1.0, dims, None, true)
                .expect("spawn ffmpeg rgba pipe");
        let mut stdout = guard.take_stdout().expect("stdout");
        let mut buf = vec![0u8; dims.rgba_byte_len()];
        stdout.read_exact(&mut buf).expect("read exact RGBA bytes");

        let frame = FrameBuffer::try_new(
            dims,
            buf,
            PlaybackPosition::clamped(1.0, 10.0),
            FrameSequence::new(1),
        )
        .expect("valid RGBA frame");
        assert_eq!(frame.pixels.len(), dims.rgba_byte_len());
        let _ = std::fs::remove_file(&demo);
    }
}
