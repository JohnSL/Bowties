//! "Write layout to boards" workflow (spec 023).
//!
//! Slice S1 decides, for every board in the open layout, whether it can be
//! compared. Nothing here writes to a board, to `LayoutState` or to the layout
//! files: the layout is only ever borrowed, and the bus is reached through
//! [`BoardPort`].

use crate::config_read_guard::ConfigReadGuard;
use std::path::Path;
use tokio::sync::RwLock;
use bowties_core::layout::node_snapshot::{is_placeholder_key, CaptureStatus, NodeSnapshot};
use bowties_core::layout::state::LayoutState;
use lcc_rs::SNIPData;

/// What a live board said when asked for its identity.
#[derive(Debug, Clone)]
pub enum IdentityReply {
    Reported(SNIPData),
    /// The board rejected the request, so its identity cannot be known.
    NotSupported,
    Timeout,
    Failed(String),
}

/// The outside world the workflow needs: the CDI cache and the bus.
pub trait BoardPort {
    fn cdi_available(&self, snapshot: &NodeSnapshot) -> bool;
    async fn is_online(&self, node_key: &str) -> bool;
    async fn identity(&self, node_key: &str) -> IdentityReply;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardOutcome {
    Ready,
    Skipped(String),
    NotRead(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardResult {
    pub node_key: String,
    pub outcome: BoardOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompareOutcome {
    Complete(Vec<BoardResult>),
    Cancelled,
    Failed(String),
}

/// One comparison run over the open layout.
pub async fn compare_layout<P: BoardPort>(
    guard: &ConfigReadGuard,
    layout: &RwLock<Option<LayoutState>>,
    connected: bool,
    run_id: &str,
    make_port: impl FnOnce(&Path) -> P,
) -> CompareOutcome {
    // The read lock is released here, before anything waits on the bus.
    let Some((root, boards)) = layout
        .read()
        .await
        .as_ref()
        .map(|open| (open.root().to_path_buf(), layout_boards(open)))
    else {
        return CompareOutcome::Failed("No layout is open.".to_string());
    };
    if !connected {
        return CompareOutcome::Failed("Not connected to the network.".to_string());
    }
    // Held for the whole run; `cancel_config_reading` cancels it by run id.
    let token = match guard.try_acquire(run_id.to_string()) {
        Ok(token) => token,
        Err(busy) => return CompareOutcome::Failed(busy.to_string()),
    };

    match classify_boards(&boards, &make_port(&root), || token.is_cancelled()).await {
        Some(results) => CompareOutcome::Complete(results),
        None => CompareOutcome::Cancelled,
    }
}

/// Every board saved in the layout, placeholders included, ordered by node key.
/// Returns owned copies so no layout lock is held while the bus is awaited.
pub fn layout_boards(layout: &LayoutState) -> Vec<NodeSnapshot> {
    let mut boards: Vec<NodeSnapshot> = layout
        .persisted_node_keys()
        .filter_map(|key| layout.saved_node(key))
        .map(|saved| saved.snapshot.clone())
        .collect();
    boards.sort_by(|a, b| a.node_key.cmp(&b.node_key));
    boards
}

/// Classify the boards one after another. `None` when cancelled.
pub async fn classify_boards<P: BoardPort>(
    boards: &[NodeSnapshot],
    port: &P,
    cancelled: impl Fn() -> bool,
) -> Option<Vec<BoardResult>> {
    let mut results = Vec::with_capacity(boards.len());
    for board in boards {
        if cancelled() {
            return None;
        }
        results.push(BoardResult {
            node_key: board.node_key.clone(),
            outcome: classify_board(board, port).await,
        });
    }
    (!cancelled()).then_some(results)
}

/// The first reason that applies wins.
async fn classify_board<P: BoardPort>(board: &NodeSnapshot, port: &P) -> BoardOutcome {
    let skipped = |reason: &str| BoardOutcome::Skipped(reason.to_string());
    if is_placeholder_key(&board.node_key) {
        return skipped("This is a placeholder, not a real board.");
    }
    if !port.cdi_available(board) {
        return skipped("The layout has no configuration description (CDI) for this board.");
    }
    if board.capture_status == CaptureStatus::Partial {
        return skipped("The layout only partly captured this board.");
    }
    if !port.is_online(&board.node_key).await {
        return skipped("The board is offline.");
    }
    let Some(saved) = Identity::known(
        &board.snip.manufacturer_name,
        &board.snip.model_name,
        &board.cdi_ref.version,
    ) else {
        return skipped("The layout does not record this board's manufacturer, model and version.");
    };

    let board_unknown = "The board does not report its manufacturer, model and version.";
    let snip = match port.identity(&board.node_key).await {
        IdentityReply::Reported(snip) => snip,
        IdentityReply::NotSupported => return skipped(board_unknown),
        IdentityReply::Timeout => {
            return BoardOutcome::NotRead(
                "The board did not answer the identity request.".to_string(),
            )
        }
        IdentityReply::Failed(error) => {
            return BoardOutcome::NotRead(format!("The identity request failed: {error}"))
        }
    };
    let Some(live) = Identity::known(&snip.manufacturer, &snip.model, &snip.software_version)
    else {
        return skipped(board_unknown);
    };

    if live != saved {
        return BoardOutcome::Skipped(format!(
            "The board is different: the layout has {saved}, the board has {live}."
        ));
    }
    BoardOutcome::Ready
}

/// What must match before a board's configuration can be compared.
#[derive(PartialEq, Eq)]
struct Identity<'a> {
    manufacturer: &'a str,
    model: &'a str,
    version: &'a str,
}

impl<'a> Identity<'a> {
    /// `None` when any part is blank or the placeholder text "unknown".
    fn known(manufacturer: &'a str, model: &'a str, version: &'a str) -> Option<Self> {
        let part = |text: &'a str| {
            Some(text.trim()).filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("unknown"))
        };
        Some(Identity {
            manufacturer: part(manufacturer)?,
            model: part(model)?,
            version: part(version)?,
        })
    }
}

impl std::fmt::Display for Identity<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {} version {}", self.manufacturer, self.model, self.version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bowties_core::layout::io::LayoutDirectoryReadData;
    use bowties_core::layout::manifest::LayoutManifest;
    use bowties_core::layout::node_snapshot::{CdiReference, NodeSnapshotLifecycle, SnipSnapshot};
    use bowties_core::layout::pending_changes::{
        PendingChange, PendingChangeKind, PendingChangeStatus,
    };
    use std::cell::RefCell;
    use std::rc::Rc;

    const PLACEHOLDER: &str = "placeholder:11111111-1111-4111-8111-111111111111";
    pub(super) const NO_CDI: &str = "020000000001";
    const PARTIAL: &str = "020000000002";
    const OFFLINE: &str = "020000000003";
    const LAYOUT_UNKNOWN: &str = "020000000004";
    const BOARD_UNKNOWN: &str = "020000000005";
    const UNSUPPORTED: &str = "020000000006";
    const DIFFERS: &str = "020000000007";
    const TIMEOUT: &str = "020000000008";
    const ERRORED: &str = "020000000009";
    const READY_A: &str = "02000000000A";
    const READY_B: &str = "02000000000B";

    fn snapshot(key: &str) -> NodeSnapshot {
        NodeSnapshot {
            node_key: key.to_string(),
            node_id: lcc_rs::NodeID::from_hex_string(key).ok(),
            profile_stem: None,
            lifecycle: NodeSnapshotLifecycle::Persisted,
            captured_at: "2026-12-24T00:00:00Z".to_string(),
            capture_status: if key == PARTIAL {
                CaptureStatus::Partial
            } else {
                CaptureStatus::Complete
            },
            missing: Vec::new(),
            snip: SnipSnapshot {
                user_name: String::new(),
                user_description: String::new(),
                manufacturer_name: "Acme".to_string(),
                model_name: "Widget".to_string(),
            },
            cdi_ref: CdiReference {
                cache_key: "k".to_string(),
                version: if key == LAYOUT_UNKNOWN { "Unknown" } else { "1.0" }.to_string(),
                fingerprint: "f".to_string(),
            },
            config: Default::default(),
            producer_identified_events: Vec::new(),
        }
    }

    pub(super) fn layout(keys: &[&str]) -> LayoutState {
        LayoutState::from_loaded(
            std::env::temp_dir().join("bowties_board_write"),
            LayoutDirectoryReadData {
                manifest: LayoutManifest::new("id".into(), "t".into(), "t".into()),
                node_snapshots: keys.iter().map(|k| snapshot(k)).collect(),
                bowties: Default::default(),
                pending_changes: vec![PendingChange {
                    change_id: "c1".into(),
                    kind: PendingChangeKind::Config,
                    node_key: Some(READY_A.into()),
                    space: Some(253),
                    offset: Some("0x00000000".into()),
                    baseline_value: "1".into(),
                    planned_value: "2".into(),
                    status: PendingChangeStatus::Pending,
                    error: None,
                    updated_at: "2026-12-24T00:00:00Z".into(),
                    origin: None,
                }],
                recovery_occurred: false,
                channels: Default::default(),
                facilities: Default::default(),
                load_warnings: vec![],
                panel_migration: None,
            },
            Default::default(),
            Default::default(),
        )
    }

    fn snip(model: &str, version: &str) -> SNIPData {
        SNIPData {
            manufacturer: "Acme".to_string(),
            model: model.to_string(),
            hardware_version: "h".to_string(),
            software_version: version.to_string(),
            user_name: String::new(),
            user_description: String::new(),
        }
    }

    #[derive(Default)]
    pub(super) struct FakePort {
        pub(super) queried: Rc<RefCell<Vec<String>>>,
        pub(super) on_query: Option<Box<dyn Fn(&str)>>,
    }

    impl BoardPort for FakePort {
        fn cdi_available(&self, snapshot: &NodeSnapshot) -> bool {
            snapshot.node_key != NO_CDI
        }
        async fn is_online(&self, node_key: &str) -> bool {
            node_key != OFFLINE
        }
        async fn identity(&self, node_key: &str) -> IdentityReply {
            self.queried.borrow_mut().push(node_key.to_string());
            if let Some(hook) = &self.on_query {
                hook(node_key);
            }
            match node_key {
                BOARD_UNKNOWN => IdentityReply::Reported(snip("Widget", "  ")),
                UNSUPPORTED => IdentityReply::NotSupported,
                DIFFERS => IdentityReply::Reported(snip("Widget", "2.0")),
                TIMEOUT => IdentityReply::Timeout,
                ERRORED => IdentityReply::Failed("peer reinitialised".to_string()),
                _ => IdentityReply::Reported(snip("Widget", "1.0")),
            }
        }
    }

    #[tokio::test]
    async fn every_layout_board_is_listed_with_why_it_can_or_cannot_be_compared() {
        let keys = [
            READY_B, PLACEHOLDER, NO_CDI, PARTIAL, OFFLINE, LAYOUT_UNKNOWN, BOARD_UNKNOWN,
            UNSUPPORTED, DIFFERS, TIMEOUT, ERRORED, READY_A,
        ];
        let layout = layout(&keys);
        let revision = layout.revision();
        let pending = format!("{:?}", layout.pending_changes());
        let port = FakePort::default();

        let results = classify_boards(&layout_boards(&layout), &port, || false)
            .await
            .expect("not cancelled");

        let skipped = |s: &str| BoardOutcome::Skipped(s.to_string());
        let not_read = |s: &str| BoardOutcome::NotRead(s.to_string());
        let layout_unknown =
            "The layout does not record this board's manufacturer, model and version.";
        let board_unknown = "The board does not report its manufacturer, model and version.";
        let expected: Vec<(&str, BoardOutcome)> = vec![
            (NO_CDI, skipped("The layout has no configuration description (CDI) for this board.")),
            (PARTIAL, skipped("The layout only partly captured this board.")),
            (OFFLINE, skipped("The board is offline.")),
            (LAYOUT_UNKNOWN, skipped(layout_unknown)),
            (BOARD_UNKNOWN, skipped(board_unknown)),
            (UNSUPPORTED, skipped(board_unknown)),
            (
                DIFFERS,
                skipped(
                    "The board is different: the layout has Acme Widget version 1.0, \
                     the board has Acme Widget version 2.0.",
                ),
            ),
            (TIMEOUT, not_read("The board did not answer the identity request.")),
            (ERRORED, not_read("The identity request failed: peer reinitialised")),
            (READY_A, BoardOutcome::Ready),
            (READY_B, BoardOutcome::Ready),
            (PLACEHOLDER, skipped("This is a placeholder, not a real board.")),
        ];
        let actual: Vec<(&str, BoardOutcome)> = results
            .iter()
            .map(|r| (r.node_key.as_str(), r.outcome.clone()))
            .collect();
        assert_eq!(actual, expected);
        assert_eq!(layout.revision(), revision);
        assert_eq!(format!("{:?}", layout.pending_changes()), pending);
    }

    const RUN: &str = "run-1";

    #[tokio::test]
    async fn a_run_cancelled_between_boards_queries_no_later_board() {
        let guard = ConfigReadGuard::new();
        let layout = RwLock::new(Some(layout(&[READY_A, READY_B])));
        let port = {
            let guard = guard.clone();
            FakePort {
                on_query: Some(Box::new(move |_| {
                    // The run holds the read slot, and the existing cancel
                    // reaches it by its run id.
                    assert!(guard.try_acquire("another".to_string()).is_err());
                    guard.cancel(RUN);
                })),
                ..Default::default()
            }
        };
        let queried = port.queried.clone();

        let outcome = compare_layout(&guard, &layout, true, RUN, |_| port).await;

        assert_eq!(outcome, CompareOutcome::Cancelled);
        assert_eq!(*queried.borrow(), vec![READY_A.to_string()]);
        assert!(guard.try_acquire("next".to_string()).is_ok());
    }

    #[tokio::test]
    async fn a_run_that_cannot_start_fails_without_querying_a_board() {
        let open = RwLock::new(Some(layout(&[READY_A])));
        let closed = RwLock::new(None);
        let idle = ConfigReadGuard::new();
        let busy = ConfigReadGuard::new();
        let _other = busy.try_acquire("another".to_string()).unwrap();

        for (guard, layout, connected, message) in [
            (&idle, &closed, true, "No layout is open."),
            (&idle, &open, false, "Not connected to the network."),
            (&busy, &open, true, "Another configuration read is in progress"),
        ] {
            let port = FakePort::default();
            let queried = port.queried.clone();

            let outcome = compare_layout(guard, layout, connected, RUN, |_| port).await;

            assert_eq!(outcome, CompareOutcome::Failed(message.to_string()));
            assert!(queried.borrow().is_empty());
        }
    }
}
