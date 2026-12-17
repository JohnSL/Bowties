//! Single-flight guard for configuration reads.
//!
//! Owns the one process-wide "a configuration read is running" slot and the
//! per-read cancel flags. Cancels are addressed by `read_id`, so cancelling
//! read A can never affect read B, and a cancel that arrives just before its
//! read starts is remembered once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Returned by `try_acquire` when another read already holds the slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Busy;

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Another configuration read is in progress")
    }
}

struct ActiveRead {
    read_id: String,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
struct Slot {
    active: Option<ActiveRead>,
    /// Last cancel id that arrived while no holder had it.
    pending_cancel: Option<String>,
}

/// Process-wide guard. Cheap to clone (shared state).
#[derive(Clone, Default)]
pub struct ConfigReadGuard {
    slot: Arc<Mutex<Slot>>,
}

/// RAII token: dropping it frees the slot.
pub struct ConfigReadToken {
    slot: Arc<Mutex<Slot>>,
    cancelled: Arc<AtomicBool>,
}

impl ConfigReadGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn try_acquire(&self, read_id: String) -> Result<ConfigReadToken, Busy> {
        let mut slot = self.slot.lock().unwrap();
        if slot.active.is_some() {
            return Err(Busy);
        }
        let was_pending = slot.pending_cancel.as_deref() == Some(read_id.as_str());
        if was_pending {
            slot.pending_cancel = None;
        }
        let cancelled = Arc::new(AtomicBool::new(was_pending));
        slot.active = Some(ActiveRead { read_id, cancelled: cancelled.clone() });
        Ok(ConfigReadToken { slot: self.slot.clone(), cancelled })
    }

    /// Cancel the read with `read_id`. If it is not the current holder, the id
    /// is remembered (last one only) for a later `try_acquire`.
    pub fn cancel(&self, read_id: &str) {
        let mut slot = self.slot.lock().unwrap();
        match &slot.active {
            Some(active) if active.read_id == read_id => {
                active.cancelled.store(true, Ordering::Relaxed);
            }
            _ => slot.pending_cancel = Some(read_id.to_string()),
        }
    }
}

impl ConfigReadToken {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

impl Drop for ConfigReadToken {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.slot.lock() {
            slot.active = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(guard: &ConfigReadGuard, id: &str) -> Result<ConfigReadToken, Busy> {
        guard.try_acquire(id.to_string())
    }

    #[test]
    fn second_acquire_is_busy() {
        let g = ConfigReadGuard::new();
        let _t = first(&g, "a").unwrap();
        assert!(matches!(
            g.try_acquire("b".into()),
            Err(Busy)
        ));
    }

    #[test]
    fn drop_releases_slot() {
        let g = ConfigReadGuard::new();
        drop(first(&g, "a").unwrap());
        assert!(first(&g, "b").is_ok());
    }

    #[test]
    fn early_return_frees_slot() {
        let g = ConfigReadGuard::new();
        fn run(g: &ConfigReadGuard) -> Result<(), String> {
            let _t = g.try_acquire("a".into()).map_err(|e| e.to_string())?;
            Err("early".into())
        }
        assert!(run(&g).is_err());
        assert!(first(&g, "b").is_ok());
    }

    #[test]
    fn cancel_matching_id_sets_flag() {
        let g = ConfigReadGuard::new();
        let t = first(&g, "a").unwrap();
        assert!(!t.is_cancelled());
        g.cancel("a");
        assert!(t.is_cancelled());
    }

    #[test]
    fn cancel_other_id_does_not_affect_holder() {
        let g = ConfigReadGuard::new();
        let t = first(&g, "a").unwrap();
        g.cancel("b");
        assert!(!t.is_cancelled());
    }

    #[test]
    fn cancel_before_acquire_is_remembered_once() {
        let g = ConfigReadGuard::new();
        g.cancel("a");
        let t = first(&g, "a").unwrap();
        assert!(t.is_cancelled());
        drop(t);
        let t2 = first(&g, "a").unwrap();
        assert!(!t2.is_cancelled());
    }

    #[test]
    fn pending_cancel_does_not_affect_other_read() {
        let g = ConfigReadGuard::new();
        g.cancel("a");
        let t = first(&g, "b").unwrap();
        assert!(!t.is_cancelled());
    }
}
