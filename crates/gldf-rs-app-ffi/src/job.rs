//! Long work on Rust threads: progress, phase, cancel and an async `wait`
//! (Swift: `try await job.wait()`; cancel the Swift task → `job.cancel()`).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use futures_channel::oneshot;

use crate::GldfAppError;

/// What a job gives back (grows with the sessions: text, bytes).
#[derive(Debug, Clone, uniffi::Record)]
pub struct JobOutput {
    pub text: String,
    pub bytes: Vec<u8>,
}

/// Work running in Rust. (Not called `Job`: Kotlin's bindings import
/// `kotlinx.coroutines.Job` for their async calls, and an explicit import
/// wins over a class of the same package.)
#[derive(uniffi::Object)]
pub struct Work {
    progress: AtomicU32,
    cancelled: AtomicBool,
    phase: Mutex<String>,
    result: Mutex<Option<oneshot::Receiver<Result<JobOutput, GldfAppError>>>>,
}

/// What a running job's work sees: progress, phase, cancel.
pub struct JobContext {
    job: Arc<Work>,
}

impl JobContext {
    pub fn set_progress(&self, fraction: f32) {
        self.job
            .progress
            .store(fraction.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_phase(&self, phase: &str) {
        *self.job.phase.lock().unwrap() = phase.to_string();
    }

    pub fn cancelled(&self) -> bool {
        self.job.cancelled.load(Ordering::Relaxed)
    }
}

impl Work {
    /// Run `work` on its own thread; the job reports and returns its result.
    pub fn spawn(
        work: impl FnOnce(&JobContext) -> Result<JobOutput, GldfAppError> + Send + 'static,
    ) -> Arc<Self> {
        let (tx, rx) = oneshot::channel();
        let job = Arc::new(Self {
            progress: AtomicU32::new(0f32.to_bits()),
            cancelled: AtomicBool::new(false),
            phase: Mutex::new(String::new()),
            result: Mutex::new(Some(rx)),
        });
        let ctx = JobContext { job: job.clone() };
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&ctx)))
                .unwrap_or_else(|_| {
                    Err(GldfAppError::Internal {
                        message: "the work panicked".into(),
                    })
                });
            ctx.set_progress(1.0);
            let _ = tx.send(r);
        });
        job
    }
}

#[uniffi::export]
impl Work {
    /// 0 … 1.
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed))
    }

    /// What it is doing now.
    pub fn phase(&self) -> String {
        self.phase.lock().unwrap().clone()
    }

    /// Ask it to stop (it ends with `Cancelled`).
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// Its result (once; a second wait fails).
    pub async fn wait(&self) -> Result<JobOutput, GldfAppError> {
        let rx = self.result.lock().unwrap().take();
        match rx {
            Some(rx) => rx.await.unwrap_or_else(|_| {
                Err(GldfAppError::Internal {
                    message: "the job ended without a result".into(),
                })
            }),
            None => Err(GldfAppError::Internal {
                message: "already waited for".into(),
            }),
        }
    }
}

/// A test job: counts `steps` steps of `step_ms` each (spike S6).
#[uniffi::export]
pub fn start_count_job(steps: u32, step_ms: u32) -> Arc<Work> {
    Work::spawn(move |ctx| {
        for i in 0..steps {
            if ctx.cancelled() {
                return Err(GldfAppError::Cancelled);
            }
            ctx.set_phase(&format!("step {}", i + 1));
            std::thread::sleep(std::time::Duration::from_millis(step_ms as u64));
            ctx.set_progress((i + 1) as f32 / steps.max(1) as f32);
        }
        Ok(JobOutput {
            text: format!("counted {steps}"),
            bytes: Vec::new(),
        })
    })
}
