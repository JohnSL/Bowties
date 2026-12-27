//! The single write path to `AppState.layout_state`, and the announcement of
//! its changes to the frontend (`layout-state-changed`, spec 022 contracts).
//!
//! Owner: backend module. Every writer takes [`LayoutWriteGuard`] through
//! `AppState::layout_write`. When the guard drops, the lock is released first
//! and then, only if the layout changed (opened, closed, replaced, or its
//! `revision()` moved), ONE event is emitted carrying an app-wide monotonic
//! number the frontend uses for latest-wins. Backend services hear the same
//! changes through [`LayoutChangeNotifier::subscribe`].

use bowties_core::layout::state::LayoutState;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{watch, RwLockWriteGuard};

/// Receives one call per announced layout change.
pub trait LayoutChangeEmitter: Send + Sync {
    fn layout_state_changed(&self, revision: u64);
}

/// Emits `layout-state-changed` `{ revision }` on the Tauri app.
pub struct TauriLayoutChangeEmitter(pub tauri::AppHandle);

impl LayoutChangeEmitter for TauriLayoutChangeEmitter {
    fn layout_state_changed(&self, revision: u64) {
        use tauri::Emitter;
        let _ = self.0.emit("layout-state-changed", serde_json::json!({ "revision": revision }));
    }
}

/// App-wide change counter, the (late-bound) frontend emitter and the backend
/// subscribers. Cloned with `AppState`; all clones share them.
#[derive(Clone, Default)]
pub struct LayoutChangeNotifier {
    counter: Arc<AtomicU64>,
    emitter: Arc<Mutex<Option<Arc<dyn LayoutChangeEmitter>>>>,
    subscribers: Arc<watch::Sender<u64>>,
}

impl LayoutChangeNotifier {
    /// Install the emitter. Until then changes are counted but not announced.
    pub fn set_emitter(&self, emitter: Arc<dyn LayoutChangeEmitter>) {
        *self.emitter.lock().unwrap() = Some(emitter);
    }

    /// Hear every change announced from now on. Bursts collapse into the
    /// latest revision.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.subscribers.subscribe()
    }

    /// Latest announced revision (0 before any change).
    pub fn current(&self) -> u64 {
        self.counter.load(Ordering::SeqCst)
    }

    fn announce(&self) {
        let revision = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
        self.subscribers.send_replace(revision);
        let emitter = self.emitter.lock().unwrap().clone();
        if let Some(emitter) = emitter {
            emitter.layout_state_changed(revision);
        }
    }
}

/// What distinguishes one layout state from another: `None` when no layout is
/// open, otherwise the instance and its revision.
type Stamp = Option<(u64, u64)>;

fn stamp(layout: &Option<LayoutState>) -> Stamp {
    layout.as_ref().map(|l| (l.instance_id(), l.revision()))
}

/// Write guard over the layout slot. Derefs to `Option<LayoutState>` exactly
/// like the raw tokio guard; announces a change when dropped.
pub struct LayoutWriteGuard<'a> {
    // `Option` so `Drop` can release the lock before announcing.
    guard: Option<RwLockWriteGuard<'a, Option<LayoutState>>>,
    before: Stamp,
    notifier: LayoutChangeNotifier,
}

impl<'a> LayoutWriteGuard<'a> {
    pub(crate) fn new(
        guard: RwLockWriteGuard<'a, Option<LayoutState>>,
        notifier: LayoutChangeNotifier,
    ) -> Self {
        let before = stamp(&guard);
        Self { guard: Some(guard), before, notifier }
    }
}

impl Deref for LayoutWriteGuard<'_> {
    type Target = Option<LayoutState>;
    fn deref(&self) -> &Self::Target {
        self.guard.as_ref().expect("guard present until drop")
    }
}

impl DerefMut for LayoutWriteGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard.as_mut().expect("guard present until drop")
    }
}

impl Drop for LayoutWriteGuard<'_> {
    fn drop(&mut self) {
        let guard = self.guard.take().expect("guard present until drop");
        let changed = stamp(&guard) != self.before;
        drop(guard);
        if changed {
            self.notifier.announce();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;
    use bowties_core::layout::io::LayoutDirectoryReadData;
    use bowties_core::layout::manifest::LayoutManifest;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<u64>>);

    impl LayoutChangeEmitter for Recorder {
        fn layout_state_changed(&self, revision: u64) {
            self.0.lock().unwrap().push(revision);
        }
    }

    fn layout() -> LayoutState {
        LayoutState::from_loaded(
            std::env::temp_dir().join("bowties_layout_access"),
            LayoutDirectoryReadData {
                manifest: LayoutManifest::new("id".into(), "t".into(), "t".into()),
                node_snapshots: vec![],
                bowties: Default::default(),
                pending_changes: vec![],
                recovery_occurred: false,
                channels: Default::default(),
                facilities: Default::default(),
                load_warnings: vec![],
                panel_migration: None,
            },
            HashMap::new(),
            HashMap::new(),
        )
    }

    async fn open_state() -> (AppState, Arc<Recorder>) {
        let state = AppState::new();
        let recorder = Arc::new(Recorder::default());
        state.layout_changes.set_emitter(recorder.clone());
        *state.layout_state.write().await = Some(layout());
        (state, recorder)
    }

    #[tokio::test]
    async fn a_mutation_emits_one_event_after_the_guard_drops() {
        let (state, recorder) = open_state().await;
        {
            let mut guard = state.layout_write().await;
            let ls = guard.as_mut().unwrap();
            ls.set_pending_changes(Vec::new());
            ls.clear_drafts();
            assert!(recorder.0.lock().unwrap().is_empty(), "no emit while the guard is held");
        }
        assert_eq!(recorder.0.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn emitted_revisions_increase_across_writes() {
        let (state, recorder) = open_state().await;
        for _ in 0..2 {
            state.layout_write().await.as_mut().unwrap().clear_drafts();
        }
        let seen = recorder.0.lock().unwrap().clone();
        assert_eq!(seen.len(), 2);
        assert!(seen[1] > seen[0]);
    }

    #[tokio::test]
    async fn a_write_that_changes_nothing_emits_nothing() {
        let (state, recorder) = open_state().await;
        {
            let guard = state.layout_write().await;
            let _ = guard.as_ref().map(|l| l.pending_changes().len());
        }
        assert!(recorder.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_lock_is_released_before_the_event_is_emitted() {
        struct Probe(AppState, Mutex<Option<bool>>);
        impl LayoutChangeEmitter for Probe {
            fn layout_state_changed(&self, _revision: u64) {
                *self.1.lock().unwrap() = Some(self.0.layout_state.try_write().is_ok());
            }
        }
        let state = AppState::new();
        *state.layout_state.write().await = Some(layout());
        let probe = Arc::new(Probe(state.clone(), Mutex::new(None)));
        state.layout_changes.set_emitter(probe.clone());
        state.layout_write().await.as_mut().unwrap().clear_drafts();
        assert_eq!(*probe.1.lock().unwrap(), Some(true));
    }

    #[tokio::test]
    async fn backend_subscribers_hear_every_announced_change() {
        let (state, recorder) = open_state().await;
        let mut changes = state.layout_changes.subscribe();
        assert!(!changes.has_changed().unwrap());
        for _ in 0..2 {
            state.layout_write().await.as_mut().unwrap().clear_drafts();
            assert!(changes.has_changed().unwrap());
            assert_eq!(*changes.borrow_and_update(), state.layout_changes.current());
        }
        drop(state.layout_write().await);
        assert!(!changes.has_changed().unwrap(), "an unchanged write announces nothing");
        assert_eq!(recorder.0.lock().unwrap().len(), 2, "the frontend emitter is unaffected");
    }

    #[tokio::test]
    async fn opening_a_layout_emits() {
        let state = AppState::new();
        let recorder = Arc::new(Recorder::default());
        state.layout_changes.set_emitter(recorder.clone());
        *state.layout_write().await = Some(layout());
        assert_eq!(recorder.0.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn closing_a_layout_emits() {
        let (state, recorder) = open_state().await;
        *state.layout_write().await = None;
        assert_eq!(recorder.0.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn replacing_a_layout_with_a_fresh_one_emits_even_at_equal_revision() {
        let (state, recorder) = open_state().await;
        *state.layout_write().await = Some(layout());
        assert_eq!(recorder.0.lock().unwrap().len(), 1);
    }

    #[test]
    fn no_raw_layout_state_write_remains_outside_the_helper() {
        fn scan(dir: &std::path::Path, hits: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    scan(&path, hits);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let name = path.file_name().unwrap().to_string_lossy().to_string();
                    if name == "layout_access.rs" {
                        continue;
                    }
                    let src = std::fs::read_to_string(&path).unwrap();
                    for (i, line) in src.lines().enumerate() {
                        // The one sanctioned raw write: `AppState::layout_write`.
                        if line.trim() == "self.layout_state.write().await," {
                            continue;
                        }
                        if line.contains("layout_state.write(") || line.contains("layout_state.try_write(") {
                            hits.push(format!("{}:{}", path.display(), i + 1));
                        }
                    }
                }
            }
        }
        let mut hits = Vec::new();
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut hits);
        assert!(hits.is_empty(), "raw layout_state writes: {hits:?}");
    }
}
