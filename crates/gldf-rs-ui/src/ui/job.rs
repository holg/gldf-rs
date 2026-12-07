//! Work beside the UI. A handler starts a job in a named slot
//! (`cx.spawn("trace", |job| heavy(job), |m, result, cx| m.result = result)`):
//! the work runs where the platform runs such work (a thread natively, a
//! later turn of the event loop on the web), tells its progress, and its
//! result comes back into the model through the session. A slot holds one
//! job: starting another there tells the older one to stop and drops its
//! result (the latest wins).
//!
//! The session does not run by itself: a job that has something new (its
//! result, progress worth showing) wakes the shell, which then asks the
//! session for what changed ([`super::Session::poll`]).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use super::session::Cx;

/// Tells the shell that the session has something new.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// A piece of work as the runner gets it.
pub type Work = Box<dyn FnOnce() + Send>;

/// The platform's clock: milliseconds since a moment of its choosing.
pub type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;

/// The clock where the platform has one for Rust (not in a browser: there
/// the shell brings its own, [`Runner::with_clock`]; without one a job's
/// time stays 0).
fn clock() -> Clock {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let start = std::time::Instant::now();
        Arc::new(move || start.elapsed().as_secs_f64() * 1000.0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        Arc::new(|| 0.0)
    }
}

/// How the platform runs work beside the UI.
#[derive(Clone)]
pub struct Runner {
    pub(crate) spawn: Arc<dyn Fn(Work) + Send + Sync>,
    pub(crate) wake: Wake,
    pub(crate) clock: Clock,
}

impl Runner {
    /// The work runs at once, where it was started, and its result is in
    /// the same answer (tests; a platform with nothing better).
    pub fn inline() -> Self {
        Self {
            spawn: Arc::new(|work| work()),
            wake: Arc::new(|| {}),
            clock: clock(),
        }
    }

    /// `spawn` runs a piece of work somewhere else; `wake` tells the shell
    /// to ask the session for what changed.
    pub fn new(
        spawn: impl Fn(Work) + Send + Sync + 'static,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            spawn: Arc::new(spawn),
            wake: Arc::new(wake),
            clock: clock(),
        }
    }

    /// The shell's clock (milliseconds since a moment of its choosing): a
    /// job's time is read from it ([`Job::seconds`]).
    pub fn with_clock(mut self, now: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(now);
        self
    }

    /// Each job on a thread of its own.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn threads(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::new(
            |work| {
                // (a thread that cannot be made: the work runs here)
                let slot = Arc::new(Mutex::new(Some(work)));
                let taken = slot.clone();
                let made = std::thread::Builder::new()
                    .name("candelabra-job".into())
                    .spawn(move || {
                        if let Some(work) = taken.lock().ok().and_then(|mut w| w.take()) {
                            work();
                        }
                    });
                if made.is_err() {
                    if let Some(work) = slot.lock().ok().and_then(|mut w| w.take()) {
                        work();
                    }
                }
            },
            wake,
        )
    }
}

/// How far a job is, as a view shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JobStatus {
    /// 0–1, `None` while it cannot say.
    pub fraction: Option<f32>,
    /// What it is doing ("reading the text").
    pub phase: String,
}

struct Shared {
    /// The fraction's bits; NaN: unknown.
    fraction: AtomicU32,
    /// The fraction the shell was last woken for.
    told: AtomicU32,
    phase: Mutex<String>,
    cancelled: AtomicBool,
    /// The session has something to look at.
    news: Arc<AtomicBool>,
    wake: Wake,
    clock: Clock,
    /// The clock when the job was made.
    started: f64,
}

/// A running job, as its work sees it.
#[derive(Clone)]
pub struct Job {
    shared: Arc<Shared>,
}

impl Job {
    pub(crate) fn new(news: Arc<AtomicBool>, runner: &Runner) -> Self {
        Self {
            shared: Arc::new(Shared {
                fraction: AtomicU32::new(f32::NAN.to_bits()),
                told: AtomicU32::new(f32::NAN.to_bits()),
                phase: Mutex::new(String::new()),
                cancelled: AtomicBool::new(false),
                news,
                wake: runner.wake.clone(),
                started: (runner.clock)(),
                clock: runner.clock.clone(),
            }),
        }
    }

    /// How long the job has been running, in seconds (0 where the shell
    /// has no clock).
    pub fn seconds(&self) -> f64 {
        (((self.shared.clock)() - self.shared.started) / 1000.0).max(0.0)
    }

    /// Say how far the work is (0–1) and what it is doing. The shell is
    /// woken when the phase is another or the fraction moved by a hundredth.
    pub fn progress(&self, fraction: f32, phase: &str) {
        let s = &self.shared;
        let fraction = fraction.clamp(0.0, 1.0);
        s.fraction.store(fraction.to_bits(), Ordering::Relaxed);
        let another = match s.phase.lock() {
            Ok(mut now) if *now != phase => {
                *now = phase.to_string();
                true
            }
            _ => false,
        };
        let told = f32::from_bits(s.told.load(Ordering::Relaxed));
        if another || told.is_nan() || (fraction - told).abs() >= 0.01 {
            s.told.store(fraction.to_bits(), Ordering::Relaxed);
            s.news.store(true, Ordering::Release);
            (s.wake)();
        }
    }

    /// The job was replaced or stopped: its result will not be used.
    pub fn cancelled(&self) -> bool {
        self.shared.cancelled.load(Ordering::Relaxed)
    }

    pub(crate) fn cancel(&self) {
        self.shared.cancelled.store(true, Ordering::Relaxed);
    }

    pub(crate) fn status(&self) -> JobStatus {
        let fraction = f32::from_bits(self.shared.fraction.load(Ordering::Relaxed));
        JobStatus {
            fraction: (!fraction.is_nan()).then_some(fraction),
            phase: self
                .shared
                .phase
                .lock()
                .map(|p| p.clone())
                .unwrap_or_default(),
        }
    }

    /// Its result is there: the session is to look.
    pub(crate) fn finished(&self) {
        self.shared.news.store(true, Ordering::Release);
        (self.shared.wake)();
    }
}

/// What a job's result does with the model when it is back.
pub(crate) type Completion<M> = Box<dyn FnOnce(&mut M, &mut Cx<'_, M>) + Send>;

/// A job's work: it runs beside the UI and gives what is to be done with
/// its result.
pub(crate) type Working<M> = Box<dyn FnOnce(&Job) -> Completion<M> + Send>;

/// A job a handler asked for.
pub(crate) struct Spawn<M: ?Sized> {
    pub slot: String,
    pub work: Working<M>,
}

impl<M: ?Sized + 'static> Spawn<M> {
    /// The same job for the model this one is a part of.
    pub(crate) fn lift<P: ?Sized + 'static, G>(self, part: Arc<G>) -> Spawn<P>
    where
        G: Fn(&mut P) -> &mut M + Send + Sync + 'static,
    {
        let work = self.work;
        Spawn {
            slot: self.slot,
            work: Box::new(move |job: &Job| {
                let done = work(job);
                let lifted: Completion<P> = Box::new(move |whole: &mut P, cx: &mut Cx<'_, P>| {
                    let (spawned, cancelled) = {
                        let mut sub = cx.scoped::<M>();
                        done(part(whole), &mut sub);
                        sub.take_jobs()
                    };
                    cx.lift(spawned, cancelled, part);
                });
                lifted
            }),
        }
    }
}
