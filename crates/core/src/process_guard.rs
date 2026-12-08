use std::process::Child;
use std::sync::{Arc, OnceLock};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// RAII wrapper around `std::process::Child` that ensures spawned external binaries
/// (FFmpeg, FFprobe, whisper-cli) are terminated and reaped on drop so early returns,
/// errors, or cancellations never leave zombie processes behind.
pub struct ChildKillGuard {
    child: Option<Child>,
}

impl ChildKillGuard {
    #[must_use]
    pub fn new(child: Child) -> Self {
        Self { child: Some(child) }
    }

    pub fn as_mut(&mut self) -> Option<&mut Child> {
        self.child.as_mut()
    }

    /// Consumes the guard and waits for the child to exit cleanly without killing it.
    pub fn wait(mut self) -> std::io::Result<std::process::ExitStatus> {
        if let Some(mut child) = self.child.take() {
            child.wait()
        } else {
            Err(std::io::Error::other("child process already consumed"))
        }
    }

    /// Explicitly terminates and reaps the child immediately.
    pub fn kill_and_wait(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildKillGuard {
    fn drop(&mut self) {
        self.kill_and_wait();
    }
}

/// Process-wide bounded concurrency limits for heavy local workloads:
/// - `heavy_media`: max 1 simultaneous FFmpeg render / ONNX / Whisper heavy job
/// - `network_io`: max 2 simultaneous large media uploads or downloads
pub struct BackgroundConcurrency {
    heavy_media: Arc<Semaphore>,
    network_io: Arc<Semaphore>,
}

impl BackgroundConcurrency {
    pub fn global() -> &'static Self {
        static INSTANCE: OnceLock<BackgroundConcurrency> = OnceLock::new();
        INSTANCE.get_or_init(|| Self {
            heavy_media: Arc::new(Semaphore::new(1)),
            network_io: Arc::new(Semaphore::new(2)),
        })
    }

    pub async fn acquire_heavy_media(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.heavy_media).acquire_owned().await.ok()
    }

    pub async fn acquire_network_io(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.network_io).acquire_owned().await.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn heavy_media_semaphore_enforces_single_permit() {
        let conc = BackgroundConcurrency {
            heavy_media: Arc::new(Semaphore::new(1)),
            network_io: Arc::new(Semaphore::new(2)),
        };
        let p1 = conc.acquire_heavy_media().await.expect("first permit");
        assert!(conc.heavy_media.try_acquire().is_err());
        drop(p1);
        assert!(conc.heavy_media.try_acquire().is_ok());
    }
}
