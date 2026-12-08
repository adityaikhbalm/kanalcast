use std::process::Child;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[cfg(target_os = "windows")]
mod win_job {
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    struct JobHandle(isize);
    // SAFETY: Windows Job Object handles are process-global kernel objects safe to share across threads.
    unsafe impl Send for JobHandle {}
    unsafe impl Sync for JobHandle {}

    impl JobHandle {
        fn create() -> Option<Self> {
            unsafe {
                let job: HANDLE = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    CloseHandle(job);
                    return None;
                }
                Some(Self(job as isize))
            }
        }
    }

    pub(super) fn attach_child(child: &Child) {
        static GLOBAL_JOB: OnceLock<Option<JobHandle>> = OnceLock::new();
        if let Some(job) = GLOBAL_JOB.get_or_init(JobHandle::create) {
            unsafe {
                let _ = AssignProcessToJobObject(job.0 as HANDLE, child.as_raw_handle() as HANDLE);
            }
        }
    }
}

/// RAII wrapper around `std::process::Child` that ensures spawned external binaries
/// (FFmpeg, FFprobe, whisper-cli) are terminated and reaped on drop so early returns,
/// errors, or cancellations never leave zombie processes behind. On Windows, children
/// are also attached to a `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` Job Object so an abrupt
/// host crash immediately terminates any child process tree.
pub struct ChildKillGuard {
    child: Option<Child>,
}

impl ChildKillGuard {
    #[must_use]
    pub fn new(child: Child) -> Self {
        #[cfg(target_os = "windows")]
        win_job::attach_child(&child);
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

    /// Polls until the child exits or `timeout` elapses, killing and reaping the child on timeout.
    pub fn wait_with_timeout(
        mut self,
        timeout: Duration,
    ) -> std::io::Result<Option<std::process::ExitStatus>> {
        let Some(mut child) = self.child.take() else {
            return Err(std::io::Error::other("child process already consumed"));
        };
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(25));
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
