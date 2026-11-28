// Copyright (c) 2026 Julius ML
// Licensed under the MIT License. See LICENSE at the workspace root.

//! A module's running state, shared by the module and its services: none
//! until it starts, the one place a call before the start is refused
//! (docs/host.md, module processes).

use std::sync::Arc;

use parking_lot::Mutex;

use crate::{ModuleError, ModuleErrorKind};

/// What a module's running state does when the module stops or starts
/// again: cancel its tasks.
pub trait Stop {
    /// End what this running state started.
    fn stop(&self);
}

impl<T: Stop + ?Sized> Stop for Arc<T> {
    fn stop(&self) {
        T::stop(self);
    }
}

/// A module's running state `R`, shared by its clones (the module and its
/// services each hold one).
pub struct Slot<R> {
    running: Arc<Mutex<Option<R>>>,
    module: &'static str,
}

impl<R> Clone for Slot<R> {
    fn clone(&self) -> Self {
        Self {
            running: Arc::clone(&self.running),
            module: self.module,
        }
    }
}

impl<R> Slot<R> {
    /// The empty slot of the module `module` (its id, which a refusal
    /// names).
    #[must_use]
    pub fn new(module: &'static str) -> Self {
        Self {
            running: Arc::new(Mutex::new(None)),
            module,
        }
    }

    /// `running` in place of what ran before, which is dropped.
    pub fn put(&self, running: R) {
        *self.running.lock() = Some(running);
    }

    /// What runs, taken out: the module is no longer started.
    #[must_use]
    pub fn take(&self) -> Option<R> {
        self.running.lock().take()
    }

    /// Nothing runs any more.
    pub fn clear(&self) {
        *self.running.lock() = None;
    }
}

impl<R: Clone> Slot<R> {
    /// What runs.
    ///
    /// # Errors
    /// `Unavailable` before the module starts.
    pub fn get(&self) -> Result<R, ModuleError> {
        self.get_or(|why| ModuleError::new(ModuleErrorKind::Unavailable, why))
    }

    /// What runs, for a caller whose failures are not a module's errors (a
    /// model provider's).
    ///
    /// # Errors
    /// `refused` of why (`<module> has not started`) before the module
    /// starts.
    pub fn get_or<E>(&self, refused: impl FnOnce(String) -> E) -> Result<R, E> {
        self.running
            .lock()
            .clone()
            .ok_or_else(|| refused(format!("{} has not started", self.module)))
    }
}

impl<R: Stop> Slot<R> {
    /// `running` in place of what ran before, which is stopped.
    pub fn start(&self, running: R) {
        if let Some(before) = self.running.lock().replace(running) {
            before.stop();
        }
    }

    /// What runs is stopped and taken out.
    pub fn stop(&self) {
        if let Some(running) = self.take() {
            running.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[derive(Debug)]
    struct Counted(Arc<AtomicUsize>);

    impl Stop for Counted {
        fn stop(&self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_slot_refuses_before_its_start_and_stops_what_it_replaces() {
        let slot: Slot<Arc<Counted>> = Slot::new("board");
        let refused = slot.get().unwrap_err();
        assert_eq!(
            (refused.kind, refused.message.as_str()),
            (ModuleErrorKind::Unavailable, "board has not started")
        );
        let stops = Arc::new(AtomicUsize::new(0));
        slot.start(Arc::new(Counted(Arc::clone(&stops))));
        let shared = slot.clone();
        assert!(shared.get().is_ok(), "its clones see what runs");
        slot.start(Arc::new(Counted(Arc::clone(&stops))));
        assert_eq!(stops.load(Ordering::SeqCst), 1, "the one before is stopped");
        shared.stop();
        assert_eq!(stops.load(Ordering::SeqCst), 2);
        assert!(slot.get().is_err(), "stopped, it has not started");
    }
}
