//! Pause / resume / stop signalling shared by every worker.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// How often a paused worker checks whether it may continue.
const PAUSE_POLL: Duration = Duration::from_millis(5);

/// The run's control gates. All checks are cheap atomics: patterns call
/// [`Gate::checkpoint`] at page boundaries, so stop and pause take effect
/// within one 4 KiB page rather than one full sweep.
#[derive(Debug)]
pub struct Gate {
    paused: AtomicBool,
    stopped: AtomicBool,
    errors: AtomicU64,
    stop_on_error: bool,
}

impl Gate {
    pub fn new(stop_on_error: bool) -> Self {
        Self {
            paused: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            errors: AtomicU64::new(0),
            stop_on_error,
        }
    }

    /// Pause the workers at their next page boundary. They keep their buffers
    /// and their place in the pattern.
    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
    }

    /// Stop gracefully: workers finish the word they are on and return.
    pub fn stop(&self) {
        self.paused.store(false, Ordering::SeqCst);
        self.stopped.store(true, Ordering::SeqCst);
    }

    #[inline]
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    pub fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    /// Count one error. Returns the new total.
    #[inline]
    pub fn note_error(&self) -> u64 {
        self.errors.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Called by patterns at page boundaries. Blocks while paused, and
    /// returns true when the pattern must return.
    #[inline]
    pub fn checkpoint(&self) -> bool {
        loop {
            if self.stopped.load(Ordering::SeqCst) {
                return true;
            }
            if self.stop_on_error && self.errors.load(Ordering::Relaxed) > 0 {
                return true;
            }
            if self.paused.load(Ordering::Relaxed) {
                std::thread::sleep(PAUSE_POLL);
                continue;
            }
            return false;
        }
    }
}

impl Default for Gate {
    fn default() -> Self {
        Self::new(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_takes_effect_immediately() {
        let gate = Gate::new(false);
        assert!(!gate.checkpoint());
        gate.stop();
        assert!(gate.checkpoint());
    }

    #[test]
    fn stop_on_error_is_optional() {
        let strict = Gate::new(true);
        strict.note_error();
        assert!(strict.checkpoint());

        let lenient = Gate::new(false);
        lenient.note_error();
        assert!(!lenient.checkpoint());
        assert_eq!(lenient.errors(), 1);
    }
}
