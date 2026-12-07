//! What the screens of a running app share. One [`AppCtx`] per app; every
//! screen's environment carries it ([`crate::ui::Env::app`]).
//!
//! The protocol knows no tool, so the context holds no fields of its own:
//! a part of the app keeps what it shares under a key ([`AppCtx::kept`]:
//! the GLDF document, the Lisp console) and says when it changed
//! ([`AppCtx::touch`]); every open screen is then refreshed (`derive`) and
//! shows the same document.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

type Watcher = Arc<dyn Fn() + Send + Sync>;

/// What a part of the app keeps while the app runs ([`AppCtx::kept`]).
type Kept = Arc<dyn std::any::Any + Send + Sync>;

#[derive(Default)]
struct Shared {
    version: AtomicU64,
    watchers: Mutex<Vec<(u64, Watcher)>>,
    next: AtomicU64,
    kept: Mutex<Vec<(&'static str, Kept)>>,
}

/// The app's shared state, as every screen holds it. Cloning it gives the
/// same state.
#[derive(Clone, Default)]
pub struct AppCtx {
    shared: Arc<Shared>,
}

/// Keeps a watcher of an [`AppCtx`] told; dropping it ends that.
pub struct Watch {
    shared: Weak<Shared>,
    id: u64,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(shared) = self.shared.upgrade() {
            if let Ok(mut watchers) = shared.watchers.lock() {
                watchers.retain(|(id, _)| *id != self.id);
            }
        }
    }
}

impl AppCtx {
    pub fn new() -> Self {
        Self::default()
    }

    /// True when both are the same app's state.
    pub fn same(&self, other: &AppCtx) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    /// Counts every change of what the app shares.
    pub fn version(&self) -> u64 {
        self.shared.version.load(Ordering::Acquire)
    }

    /// Something the screens share has changed (a kept document was
    /// edited, another file opened): whoever watches is told, from this
    /// thread. Call it with no lock of the changed thing held: a watcher
    /// may read it.
    pub fn touch(&self) {
        self.shared.version.fetch_add(1, Ordering::AcqRel);
        let watchers: Vec<Watcher> = self
            .shared
            .watchers
            .lock()
            .map(|w| w.iter().map(|(_, f)| f.clone()).collect())
            .unwrap_or_default();
        for told in watchers {
            told();
        }
    }

    /// Be told of every change (from the thread that made it) for as long
    /// as the returned [`Watch`] lives.
    pub fn watch(&self, told: impl Fn() + Send + Sync + 'static) -> Watch {
        let id = self.shared.next.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut watchers) = self.shared.watchers.lock() {
            watchers.push((id, Arc::new(told)));
        }
        Watch {
            shared: Arc::downgrade(&self.shared),
            id,
        }
    }

    /// What a part of the app keeps for as long as the app runs, made on
    /// first use: every screen that asks for `key` gets the same one (the
    /// GLDF document in work; the Lisp console's interpreter and history).
    /// No one is told of its changes unless its owner calls
    /// [`AppCtx::touch`].
    pub fn kept<T: Default + Send + Sync + 'static>(&self, key: &'static str) -> Arc<T> {
        let mut kept = self.shared.kept.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, any)) = kept.iter().find(|(k, _)| *k == key) {
            if let Ok(found) = any.clone().downcast::<T>() {
                return found;
            }
        }
        let made = Arc::new(T::default());
        kept.retain(|(k, _)| *k != key);
        kept.push((key, made.clone()));
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn kept_is_one_per_key_and_touch_tells_watchers() {
        let app = AppCtx::new();
        let a = app.kept::<Mutex<Vec<u8>>>("doc");
        a.lock().unwrap().push(7);
        let b = app.clone().kept::<Mutex<Vec<u8>>>("doc");
        assert_eq!(*b.lock().unwrap(), vec![7]);

        let told = Arc::new(AtomicUsize::new(0));
        let count = told.clone();
        let watch = app.watch(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        app.touch();
        assert_eq!((told.load(Ordering::Relaxed), app.version()), (1, 1));
        drop(watch);
        app.touch();
        assert_eq!(told.load(Ordering::Relaxed), 1);
    }
}
