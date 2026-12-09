use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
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

    /// Polls until the child exits, `timeout` elapses, or `cancel_flag` triggers, killing and
    /// reaping the child cleanly on timeout, cancel, or `try_wait` error.
    pub fn wait_with_timeout_and_cancel(
        mut self,
        timeout: Duration,
        cancel_flag: Option<&AtomicBool>,
    ) -> std::io::Result<Option<ExitStatus>> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(flag) = cancel_flag {
                if flag.load(Ordering::Relaxed) {
                    self.kill_and_wait();
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::Interrupted,
                        "cancelled by user",
                    ));
                }
            }
            let status_opt = match self.child.as_mut() {
                Some(child) => child.try_wait()?,
                None => return Err(std::io::Error::other("child process already consumed")),
            };
            if let Some(status) = status_opt {
                // Already reaped; clear so Drop does not double-wait.
                self.child = None;
                return Ok(Some(status));
            }
            if Instant::now() >= deadline {
                self.kill_and_wait();
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Polls until the child exits or `timeout` elapses, killing and reaping the child on timeout.
    pub fn wait_with_timeout(
        self,
        timeout: Duration,
    ) -> std::io::Result<Option<ExitStatus>> {
        self.wait_with_timeout_and_cancel(timeout, None)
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

/// Result of a guarded subprocess execution with bounded stdout/stderr buffers.
pub struct BoundedCommandOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
}

fn drain_bounded_stream<R: Read>(mut reader: R, max_bytes: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if kept.len() < max_bytes {
                    let take = (max_bytes - kept.len()).min(n);
                    kept.extend_from_slice(&chunk[..take]);
                }
                // Continue draining remaining bytes so the child process never deadlocks on a full pipe.
            }
        }
    }
    kept
}

/// Spawns `cmd` under `ChildKillGuard` (Win32 Job Object + kill-on-drop), drains stdout & stderr
/// concurrently with hard byte ceilings, and enforces `timeout` and optional `cancel_flag`.
pub fn run_command_bounded_output(
    cmd: &mut Command,
    timeout: Duration,
    max_stdout_bytes: usize,
    max_stderr_bytes: usize,
    cancel_flag: Option<&AtomicBool>,
) -> std::io::Result<BoundedCommandOutput> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut guard = ChildKillGuard::new(cmd.spawn()?);
    let stdout_pipe = guard.as_mut().and_then(|c| c.stdout.take());
    let stderr_pipe = guard.as_mut().and_then(|c| c.stderr.take());

    let stdout_handle = std::thread::spawn(move || {
        stdout_pipe
            .map(|r| drain_bounded_stream(r, max_stdout_bytes))
            .unwrap_or_default()
    });
    let stderr_handle = std::thread::spawn(move || {
        stderr_pipe
            .map(|r| drain_bounded_stream(r, max_stderr_bytes))
            .unwrap_or_default()
    });

    let wait_res = guard.wait_with_timeout_and_cancel(timeout, cancel_flag);
    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    match wait_res? {
        Some(status) => Ok(BoundedCommandOutput {
            status,
            stdout,
            stderr,
            timed_out: false,
        }),
        None => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("subprocess timed out after {}s", timeout.as_secs()),
        )),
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

    pub fn try_acquire_heavy_media(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.heavy_media).try_acquire_owned().ok()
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
