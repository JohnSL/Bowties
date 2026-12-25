//! "Write layout to boards" workflow (spec 023).
//!
//! A comparison decides, for every board in the open layout, whether it can be
//! compared, then reads the ones that can and compares each with the layout. It
//! writes nothing, and keeps its differences as the [`LastComparison`]. A write
//! sends those differences to the boards, once. Neither run changes
//! `LayoutState` or the layout files: the layout is only ever borrowed, and the
//! bus is reached through [`BoardPort`] and [`WritePort`].

use crate::config_read_guard::{ConfigReadGuard, ConfigReadToken};
use std::collections::HashMap;
use std::path::Path;
use tokio::sync::RwLock;
use bowties_core::board_compare::{compare_board, BoardFields, FieldDifference};
use bowties_core::sync::writer::{write_board_fields, FieldFailure, MemoryPort};
use bowties_core::layout::node_snapshot::{is_placeholder_key, CaptureStatus, NodeSnapshot};
use bowties_core::layout::state::LayoutState;
use bowties_core::node_key::NodeKey;
use bowties_core::node_tree::NodeConfigTree;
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

/// How reading a board's configuration ended.
#[derive(Debug)]
pub enum BoardReading {
    /// Every value arrived; the tree carries the profile's marks.
    Read(NodeConfigTree),
    /// Why the board could not be read, in words for the user.
    Failed(String),
    Cancelled,
}

/// How far a comparison's reading, or a write's writing, has got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunProgress {
    /// Sent once per run, before any board: the boards to read or write, in order.
    Started { node_keys: Vec<String> },
    /// Elements of one board's configuration read, or its fields attempted.
    Advanced { node_key: String, done: usize, total: usize },
    /// One board ended. Not sent for a cancelled read.
    Finished { node_key: String, succeeded: bool },
}

/// The outside world the workflow needs: the CDI cache and the bus.
pub trait BoardPort {
    fn cdi_available(&self, snapshot: &NodeSnapshot) -> bool;
    async fn is_online(&self, node_key: &str) -> bool;
    async fn identity(&self, node_key: &str) -> IdentityReply;
    /// Read one board's whole configuration. `on_progress(done, total)` is
    /// called with `done` = 0 when the read starts, then as it advances.
    async fn read_board(
        &self,
        board: &NodeSnapshot,
        token: &ConfigReadToken,
        on_progress: &(dyn Fn(usize, usize) + Send + Sync),
    ) -> BoardReading;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardOutcome {
    Compared(BoardFields),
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

/// What the last complete comparison found, kept for a write to use once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastComparison {
    /// The in-memory layout that was compared.
    pub layout_instance: u64,
    /// The boards with differences, in comparison order.
    pub boards: Vec<(String, Vec<FieldDifference>)>,
}

/// What a write needs beyond writing fields.
#[allow(async_fn_in_trait)]
pub trait WritePort: MemoryPort {
    /// Tell a board its update is complete. The error is for the user.
    async fn update_complete(&self, node_key: &str) -> Result<(), String>;
}

/// What a write did to one board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardWritten {
    pub node_key: String,
    /// Differences the comparison found.
    pub total: usize,
    pub written: usize,
    pub failures: Vec<FieldFailure>,
    pub update_complete_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutcome {
    Finished(Vec<BoardWritten>),
    /// Nothing was written.
    Failed(String),
}

/// Write the last comparison's differences to their boards, one board at a time.
/// Each board that accepted a write is then told once that its update is complete.
pub async fn write_layout<P: WritePort>(
    guard: &ConfigReadGuard,
    layout: &RwLock<Option<LayoutState>>,
    last: &RwLock<Option<LastComparison>>,
    connected: bool,
    run_id: &str,
    on_progress: impl Fn(RunProgress) + Send + Sync,
    port: &P,
) -> WriteOutcome {
    let failed = |message: &str| WriteOutcome::Failed(message.to_string());
    // The read lock is released here, before anything waits on the bus.
    let Some(instance) = layout.read().await.as_ref().map(LayoutState::instance_id) else {
        return failed("No layout is open.");
    };
    if !connected {
        return failed("Not connected to the network.");
    }
    // Held for the whole run, so no configuration read overlaps the writes. A
    // write is not cancellable: the token's cancel flag is never looked at.
    let _token = match guard.try_acquire(run_id.to_string()) {
        Ok(token) => token,
        Err(busy) => return WriteOutcome::Failed(busy.to_string()),
    };
    let Some(comparison) = last.write().await.take() else {
        return failed("There is no comparison to write. Compare the boards again.");
    };
    if comparison.layout_instance != instance {
        return failed("The open layout is not the one that was compared. Compare the boards again.");
    }
    let boards = comparison.boards;
    on_progress(RunProgress::Started {
        node_keys: boards.iter().map(|(node_key, _)| node_key.clone()).collect(),
    });
    let mut results = Vec::with_capacity(boards.len());
    for (node_key, differences) in boards {
        let report = |done, total| {
            on_progress(RunProgress::Advanced { node_key: node_key.clone(), done, total })
        };
        let written = write_board_fields(port, &node_key, &differences, report).await;
        let update_complete_error = if written.written > 0 {
            port.update_complete(&node_key).await.err()
        } else {
            None
        };
        on_progress(RunProgress::Finished {
            node_key: node_key.clone(),
            succeeded: written.failures.is_empty(),
        });
        results.push(BoardWritten {
            total: differences.len(),
            written: written.written,
            failures: written.failures,
            update_complete_error,
            node_key,
        });
    }
    WriteOutcome::Finished(results)
}

/// One comparison run over the open layout.
pub async fn compare_layout<P: BoardPort>(
    guard: &ConfigReadGuard,
    layout: &RwLock<Option<LayoutState>>,
    last: &RwLock<Option<LastComparison>>,
    connected: bool,
    run_id: &str,
    on_progress: impl Fn(RunProgress) + Send + Sync,
    make_port: impl FnOnce(&Path) -> P,
) -> CompareOutcome {
    // The read lock is released here, before anything waits on the bus.
    let Some((instance, root, boards, pending, known)) = layout.read().await.as_ref().map(|open| {
        let boards = layout_boards(open);
        // The layout's trees remember which fields a board refused to write.
        let known: HashMap<String, NodeConfigTree> = boards
            .iter()
            .filter_map(|board| {
                let key = NodeKey::parse(&board.node_key).ok()?;
                Some((board.node_key.clone(), open.config_tree(&key)?.clone()))
            })
            .collect();
        let pending = open.pending_changes().to_vec();
        (open.instance_id(), open.root().to_path_buf(), boards, pending, known)
    }) else {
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
    // Only this run's result, if it completes, may be written from now on.
    *last.write().await = None;

    let port = make_port(&root);
    let Some(excluded) = classify_boards(&boards, &port, || token.is_cancelled()).await else {
        return CompareOutcome::Cancelled;
    };

    on_progress(RunProgress::Started {
        node_keys: boards
            .iter()
            .zip(&excluded)
            .filter(|(_, excluded)| excluded.is_none())
            .map(|(board, _)| board.node_key.clone())
            .collect(),
    });
    let mut results = Vec::with_capacity(boards.len());
    for (board, excluded) in boards.iter().zip(excluded) {
        let outcome = match excluded {
            Some(outcome) => outcome,
            None => {
                if token.is_cancelled() {
                    return CompareOutcome::Cancelled;
                }
                let report = |done, total| {
                    on_progress(RunProgress::Advanced {
                        node_key: board.node_key.clone(),
                        done,
                        total,
                    })
                };
                let finished = |succeeded| {
                    on_progress(RunProgress::Finished {
                        node_key: board.node_key.clone(),
                        succeeded,
                    })
                };
                match port.read_board(board, &token, &report).await {
                    BoardReading::Read(tree) => {
                        finished(true);
                        BoardOutcome::Compared(compare_board(
                            &tree,
                            board,
                            &pending,
                            known.get(&board.node_key),
                        ))
                    }
                    BoardReading::Failed(reason) => {
                        finished(false);
                        BoardOutcome::NotRead(reason)
                    }
                    BoardReading::Cancelled => return CompareOutcome::Cancelled,
                }
            }
        };
        results.push(BoardResult { node_key: board.node_key.clone(), outcome });
    }
    if token.is_cancelled() {
        return CompareOutcome::Cancelled;
    }
    let boards = results
        .iter()
        .filter_map(|result| match &result.outcome {
            BoardOutcome::Compared(fields) if !fields.differences.is_empty() => {
                Some((result.node_key.clone(), fields.differences.clone()))
            }
            _ => None,
        })
        .collect();
    *last.write().await = Some(LastComparison { layout_instance: instance, boards });
    CompareOutcome::Complete(results)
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

/// Classify the boards one after another, giving for each why it cannot be read,
/// or `None` when it is ready to read. The whole result is `None` when cancelled.
async fn classify_boards<P: BoardPort>(
    boards: &[NodeSnapshot],
    port: &P,
    cancelled: impl Fn() -> bool,
) -> Option<Vec<Option<BoardOutcome>>> {
    let mut results = Vec::with_capacity(boards.len());
    for board in boards {
        if cancelled() {
            return None;
        }
        results.push(classify_board(board, port).await);
    }
    (!cancelled()).then_some(results)
}

/// The first reason that applies wins.
async fn classify_board<P: BoardPort>(board: &NodeSnapshot, port: &P) -> Option<BoardOutcome> {
    let skipped = |reason: &str| Some(BoardOutcome::Skipped(reason.to_string()));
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
            return Some(BoardOutcome::NotRead(
                "The board did not answer the identity request.".to_string(),
            ))
        }
        IdentityReply::Failed(error) => {
            return Some(BoardOutcome::NotRead(format!("The identity request failed: {error}")))
        }
    };
    let Some(live) = Identity::known(&snip.manufacturer, &snip.model, &snip.software_version)
    else {
        return skipped(board_unknown);
    };

    if live != saved {
        return Some(BoardOutcome::Skipped(format!(
            "The board is different: the layout has {saved}, the board has {live}."
        )));
    }
    None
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
    use crate::reread::tests::files;
    use bowties_core::layout::capture::flatten_tree_leaves;
    use bowties_core::layout::node_snapshot::insert_config_leaf;
    use bowties_core::layout::{save_capture, LayoutDirectoryWriteData};
    use bowties_core::memory_image::MemoryImage;
    use bowties_core::node_tree::{build_tree_from_values, ConfigNode};
    use bowties_core::sync::writer::{BusNodeError, LayoutNodeResources, WriteFailure};
    use std::cell::RefCell;
    use std::path::PathBuf;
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
    /// A third board for write tests, ordered before A.
    const FIRST_BOARD: &str = "020000000000";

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

    /// Three settings of one byte each, at addresses 0, 1 and 2.
    const CDI_XML: &str = r#"<cdi><segment space="253" origin="0"><name>Config</name>
        <int size="1"><name>Mode</name></int>
        <int size="1"><name>Delay</name></int>
        <int size="1"><name>Level</name></int>
    </segment></cdi>"#;

    fn tree(key: &str, bytes: [u8; 3]) -> NodeConfigTree {
        let cdi = lcc_rs::cdi::parser::parse_cdi(CDI_XML).unwrap();
        let mut image = MemoryImage::default();
        image.insert(253, 0, &bytes);
        build_tree_from_values(key, &cdi, &image)
    }

    #[derive(Default)]
    pub(super) struct FakePort {
        pub(super) queried: Rc<RefCell<Vec<String>>>,
        pub(super) on_query: Option<Box<dyn Fn(&str)>>,
        /// What a board holds; a board not listed reads as having no fields.
        memory: HashMap<&'static str, [u8; 3]>,
        failing: Option<&'static str>,
        read: Rc<RefCell<Vec<String>>>,
        on_read: Option<Box<dyn Fn(&str)>>,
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
        async fn read_board(
            &self,
            board: &NodeSnapshot,
            token: &ConfigReadToken,
            on_progress: &(dyn Fn(usize, usize) + Send + Sync),
        ) -> BoardReading {
            let key = board.node_key.as_str();
            self.read.borrow_mut().push(key.to_string());
            on_progress(0, 3);
            if let Some(hook) = &self.on_read {
                hook(key);
            }
            if token.is_cancelled() {
                return BoardReading::Cancelled;
            }
            if self.failing == Some(key) {
                return BoardReading::Failed("The read timed out.".to_string());
            }
            on_progress(3, 3);
            BoardReading::Read(match self.memory.get(key) {
                Some(bytes) => tree(key, *bytes),
                None => NodeConfigTree { segments: Vec::new(), ..tree(key, [0; 3]) },
            })
        }
    }

    fn compared() -> BoardOutcome {
        BoardOutcome::Compared(BoardFields::default())
    }

    /// A board saved holding `bytes`.
    fn saved_with(key: &str, bytes: [u8; 3]) -> NodeSnapshot {
        let mut saved = snapshot(key);
        for entry in flatten_tree_leaves(&tree(key, bytes)) {
            insert_config_leaf(&mut saved.config, &entry.path, entry.leaf);
        }
        saved
    }

    fn pending_change(key: &str, offset: &str, planned: &str) -> PendingChange {
        PendingChange {
            change_id: "c1".into(),
            kind: PendingChangeKind::Config,
            node_key: Some(key.into()),
            space: Some(253),
            offset: Some(offset.into()),
            baseline_value: "1".into(),
            planned_value: planned.into(),
            status: PendingChangeStatus::Pending,
            error: None,
            updated_at: "2026-12-24T00:00:00Z".into(),
            origin: None,
        }
    }

    fn layout_of(
        root: PathBuf,
        node_snapshots: Vec<NodeSnapshot>,
        pending_changes: Vec<PendingChange>,
        trees: HashMap<NodeKey, NodeConfigTree>,
    ) -> LayoutState {
        LayoutState::from_loaded(
            root,
            LayoutDirectoryReadData {
                manifest: LayoutManifest::new("id".into(), "t".into(), "t".into()),
                node_snapshots,
                bowties: Default::default(),
                pending_changes,
                recovery_occurred: false,
                channels: Default::default(),
                facilities: Default::default(),
                load_warnings: vec![],
                panel_migration: None,
            },
            Default::default(),
            trees,
        )
    }

    /// Run a whole comparison and return each board's outcome.
    async fn compare(layout: LayoutState, port: FakePort) -> Vec<(String, BoardOutcome)> {
        let layout = RwLock::new(Some(layout));
        let outcome =
            compare_layout(&ConfigReadGuard::new(), &layout, &Default::default(), true, RUN, |_| {}, |_| port).await;
        let CompareOutcome::Complete(results) = outcome else {
            panic!("expected Complete, got {outcome:?}")
        };
        results.into_iter().map(|r| (r.node_key, r.outcome)).collect()
    }

    /// (name, board value, layout value) of each listed difference.
    fn listed(outcome: &BoardOutcome) -> Vec<(&str, &str, &str)> {
        let BoardOutcome::Compared(fields) = outcome else {
            panic!("expected Compared, got {outcome:?}")
        };
        fields
            .differences
            .iter()
            .map(|d| {
                (d.path.last().unwrap().as_str(), d.board_value.as_str(), d.layout_value.as_str())
            })
            .collect()
    }

    fn two_boards() -> Vec<NodeSnapshot> {
        vec![saved_with(READY_A, [1, 2, 3]), saved_with(READY_B, [1, 2, 3])]
    }

    #[tokio::test]
    async fn only_the_fields_that_differ_are_listed_for_their_board() {
        // The layout's tree remembers that A refused a write to Level.
        let mut known = tree(READY_A, [1, 2, 3]);
        if let ConfigNode::Leaf(level) = &mut known.segments[0].children[2] {
            level.read_only = true;
        }
        let layout = layout_of(
            std::env::temp_dir().join("bowties_compare_differs"),
            two_boards(),
            Vec::new(),
            HashMap::from([(NodeKey::parse(READY_A).unwrap(), known)]),
        );
        let port = FakePort {
            memory: HashMap::from([(READY_A, [9, 8, 7]), (READY_B, [1, 2, 3])]),
            ..Default::default()
        };

        let results = compare(layout, port).await;

        assert_eq!(listed(&results[0].1), vec![("Mode", "9", "1"), ("Delay", "8", "2")]);
        assert_eq!(results[1].1, compared());
    }

    #[tokio::test]
    async fn a_waiting_pending_change_is_the_layout_value() {
        let layout = layout_of(
            std::env::temp_dir().join("bowties_compare_pending"),
            two_boards(),
            vec![pending_change(READY_A, "0x00000000", "7")],
            Default::default(),
        );
        let port = FakePort {
            memory: HashMap::from([(READY_A, [1, 2, 3]), (READY_B, [1, 2, 3])]),
            ..Default::default()
        };

        let results = compare(layout, port).await;

        assert_eq!(listed(&results[0].1), vec![("Mode", "1", "7")]);
        assert_eq!(results[1].1, compared());
    }

    #[tokio::test]
    async fn a_board_whose_read_fails_is_not_read_and_the_next_is_still_compared() {
        let port = FakePort {
            memory: HashMap::from([(READY_B, [9, 2, 3])]),
            failing: Some(READY_A),
            ..Default::default()
        };
        let layout = layout_of(
            std::env::temp_dir().join("bowties_compare_failed"),
            two_boards(),
            Vec::new(),
            Default::default(),
        );

        let results = compare(layout, port).await;

        assert_eq!(results[0].1, BoardOutcome::NotRead("The read timed out.".to_string()));
        assert_eq!(listed(&results[1].1), vec![("Mode", "9", "1")]);
    }

    #[tokio::test]
    async fn a_run_cancelled_during_a_read_reads_no_later_board() {
        let guard = ConfigReadGuard::new();
        let layout = RwLock::new(Some(layout(&[READY_A, READY_B])));
        let port = {
            let guard = guard.clone();
            FakePort { on_read: Some(Box::new(move |_| guard.cancel(RUN))), ..Default::default() }
        };
        let read = port.read.clone();

        let outcome = compare_layout(&guard, &layout, &Default::default(), true, RUN, |_| {}, |_| port).await;

        assert_eq!(outcome, CompareOutcome::Cancelled);
        assert_eq!(*read.borrow(), vec![READY_A.to_string()]);
        assert!(guard.try_acquire("next".to_string()).is_ok());
    }

    #[tokio::test]
    async fn progress_counts_only_the_boards_being_read() {
        let layout = RwLock::new(Some(layout(&[OFFLINE, READY_A, READY_B])));
        let seen = std::sync::Mutex::new(Vec::new());

        compare_layout(
            &ConfigReadGuard::new(),
            &layout,
            &Default::default(), true,
            RUN,
            |p| seen.lock().unwrap().push(p),
            |_| FakePort { failing: Some(READY_A), ..Default::default() },
        )
        .await;

        let advanced = |key: &str, done| RunProgress::Advanced {
            node_key: key.to_string(),
            done,
            total: 3,
        };
        let finished = |key: &str, succeeded| RunProgress::Finished {
            node_key: key.to_string(),
            succeeded,
        };
        assert_eq!(
            seen.into_inner().unwrap(),
            vec![
                RunProgress::Started {
                    node_keys: vec![READY_A.to_string(), READY_B.to_string()],
                },
                advanced(READY_A, 0),
                finished(READY_A, false),
                advanced(READY_B, 0),
                advanced(READY_B, 3),
                finished(READY_B, true),
            ]
        );
    }

    /// Boards A and B saved to `dir`, with A's Mode waiting to become 7.
    fn saved_layout(dir: &Path) -> LayoutState {
        let pending = vec![pending_change(READY_A, "0x00000000", "7")];
        save_capture(
            dir,
            &LayoutDirectoryWriteData {
                manifest: LayoutManifest::new("id".into(), "t".into(), "t".into()),
                node_snapshots: two_boards(),
                bowties: Default::default(),
                pending_changes: pending.clone(),
                cdi_files: Vec::new(),
                channels: Default::default(),
                facilities: Default::default(),
            },
        )
        .unwrap();
        layout_of(dir.to_path_buf(), two_boards(), pending, Default::default())
    }

    /// What a comparison or write must leave alone, besides the files.
    fn state(layout: &LayoutState) -> (u64, String) {
        (layout.revision(), format!("{:?}", layout.pending_changes()))
    }

    #[derive(Debug, PartialEq)]
    enum Sent {
        Write(String, u32, Vec<u8>),
        UpdateComplete(String),
    }

    /// Records what a write sends to the boards.
    #[derive(Default)]
    struct FakeWriter {
        sent: RefCell<Vec<Sent>>,
        /// Writes that fail, by board and address.
        failing: HashMap<(&'static str, u32), WriteFailure>,
        update_complete_fails: Option<&'static str>,
        on_write: Option<Box<dyn Fn()>>,
    }

    impl MemoryPort for FakeWriter {
        fn load_layout_resources(&self, _: &str) -> Result<LayoutNodeResources, String> {
            Err("a write does not read the CDI".to_string())
        }
        async fn resolve_bus_node(&self, _: &str) -> Result<(), BusNodeError> {
            Ok(())
        }
        async fn peer_session_ready(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        async fn read_memory(&self, _: &str, _: u8, _: u32, _: u8, _: u64) -> Result<Vec<u8>, String> {
            Err("a write does not read the board".to_string())
        }
        async fn write_memory(
            &self,
            node_key: &str,
            _space: u8,
            address: u32,
            data: Vec<u8>,
            _timeout_ms: u64,
        ) -> Result<(), WriteFailure> {
            self.sent.borrow_mut().push(Sent::Write(node_key.to_string(), address, data));
            if let Some(hook) = &self.on_write {
                hook();
            }
            match self.failing.iter().find(|(at, _)| **at == (node_key, address)) {
                Some((_, failure)) => Err(failure.clone()),
                None => Ok(()),
            }
        }
    }

    impl WritePort for FakeWriter {
        async fn update_complete(&self, node_key: &str) -> Result<(), String> {
            self.sent.borrow_mut().push(Sent::UpdateComplete(node_key.to_string()));
            match self.update_complete_fails {
                Some(board) if board == node_key => Err("no reply".to_string()),
                _ => Ok(()),
            }
        }
    }

    /// Compare the two boards, A holding `a` and B holding `b`, keeping the result.
    async fn compare_into(
        last: &RwLock<Option<LastComparison>>,
        layout: &RwLock<Option<LayoutState>>,
        a: [u8; 3],
        b: [u8; 3],
    ) {
        let port = FakePort { memory: HashMap::from([(READY_A, a), (READY_B, b)]), ..Default::default() };
        let guard = ConfigReadGuard::new();
        let outcome = compare_layout(&guard, layout, last, true, RUN, |_| {}, |_| port).await;
        assert!(matches!(outcome, CompareOutcome::Complete(_)), "{outcome:?}");
    }

    #[tokio::test]
    async fn a_write_sends_the_compared_differences_and_leaves_the_layout_and_its_files_alone() {
        let dir = std::env::temp_dir().join("bowties_overwrite_unchanged");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let layout = RwLock::new(Some(saved_layout(&dir)));
        let last = RwLock::new(None);
        // A differs in Mode (a waiting Pending Change) and Delay; B matches.
        compare_into(&last, &layout, [1, 9, 3], [1, 2, 3]).await;
        let before = (state(layout.read().await.as_ref().unwrap()), files(&dir));
        let writer = FakeWriter::default();
        let seen = std::sync::Mutex::new(Vec::new());

        let outcome = write_layout(
            &ConfigReadGuard::new(),
            &layout,
            &last,
            true,
            RUN,
            |p| seen.lock().unwrap().push(p),
            &writer,
        )
        .await;

        let a = || READY_A.to_string();
        assert_eq!(
            writer.sent.into_inner(),
            vec![
                Sent::Write(a(), 0, vec![7]),
                Sent::Write(a(), 1, vec![2]),
                Sent::UpdateComplete(a()),
            ]
        );
        assert_eq!(
            outcome,
            WriteOutcome::Finished(vec![BoardWritten {
                node_key: a(),
                total: 2,
                written: 2,
                failures: Vec::new(),
                update_complete_error: None,
            }])
        );
        let advanced = |done| RunProgress::Advanced { node_key: a(), done, total: 2 };
        assert_eq!(
            seen.into_inner().unwrap(),
            vec![
                RunProgress::Started { node_keys: vec![a()] },
                advanced(0),
                advanced(1),
                advanced(2),
                RunProgress::Finished { node_key: a(), succeeded: true },
            ]
        );
        let after = (state(layout.read().await.as_ref().unwrap()), files(&dir));
        assert_eq!(after, before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_write_that_cannot_start_sends_nothing_and_only_a_complete_comparison_can_be_written() {
        let open = RwLock::new(Some(layout(&[READY_A, READY_B])));
        let reopened = RwLock::new(Some(layout(&[READY_A, READY_B])));
        let closed = RwLock::new(None);
        let idle = ConfigReadGuard::new();
        let busy = ConfigReadGuard::new();
        let _other = busy.try_acquire("another".to_string()).unwrap();
        let last = RwLock::new(None);
        let write = |guard, layout, connected| {
            let last = &last;
            async move {
                let writer = FakeWriter::default();
                let outcome =
                    write_layout(guard, layout, last, connected, RUN, |_| {}, &writer).await;
                (outcome, writer.sent.into_inner())
            }
        };
        let refused = |message: &str| (WriteOutcome::Failed(message.to_string()), Vec::new());
        let nothing_compared =
            refused("There is no comparison to write. Compare the boards again.");
        compare_into(&last, &open, [9, 2, 3], [1, 2, 3]).await;
        let compared = last.read().await.clone();

        for (guard, layout, connected, message) in [
            (&idle, &closed, true, "No layout is open."),
            (&idle, &open, false, "Not connected to the network."),
            (&busy, &open, true, "Another configuration read is in progress"),
        ] {
            assert_eq!(write(guard, layout, connected).await, refused(message));
            assert_eq!(*last.read().await, compared, "{message}");
        }
        assert_eq!(
            write(&idle, &reopened, true).await,
            refused("The open layout is not the one that was compared. Compare the boards again.")
        );
        assert_eq!(write(&idle, &open, true).await, nothing_compared);

        // A write consumes the comparison.
        compare_into(&last, &open, [9, 2, 3], [1, 2, 3]).await;
        assert!(matches!(write(&idle, &open, true).await.0, WriteOutcome::Finished(_)));
        assert_eq!(write(&idle, &open, true).await, nothing_compared);

        // A comparison that starts and is cancelled discards the earlier one.
        compare_into(&last, &open, [9, 2, 3], [1, 2, 3]).await;
        let guard = ConfigReadGuard::new();
        let port = {
            let guard = guard.clone();
            FakePort { on_read: Some(Box::new(move |_| guard.cancel(RUN))), ..Default::default() }
        };
        let outcome = compare_layout(&guard, &open, &last, true, RUN, |_| {}, |_| port).await;
        assert_eq!(outcome, CompareOutcome::Cancelled);
        assert_eq!(write(&idle, &open, true).await, nothing_compared);
    }

    #[tokio::test]
    async fn each_board_that_took_a_write_gets_one_update_complete_and_every_board_is_tried() {
        let layout = RwLock::new(Some(layout_of(
            std::env::temp_dir().join("bowties_overwrite_failures"),
            vec![
                saved_with(READY_A, [1, 2, 3]),
                saved_with(READY_B, [1, 2, 3]),
                saved_with(FIRST_BOARD, [1, 2, 3]),
            ],
            Vec::new(),
            Default::default(),
        )));
        let last = RwLock::new(None);
        let port = FakePort {
            memory: HashMap::from([
                (READY_A, [9, 9, 9]),
                (FIRST_BOARD, [9, 2, 3]),
                (READY_B, [9, 2, 3]),
            ]),
            ..Default::default()
        };
        let guard = ConfigReadGuard::new();
        compare_layout(&guard, &layout, &last, true, RUN, |_| {}, |_| port).await;

        let gone = || WriteFailure::Other { message: "gone".to_string() };
        let read_only = WriteFailure::ReadOnly { message: "read-only".to_string() };
        let writer = FakeWriter {
            // A fails at its second field; the first board takes nothing.
            failing: HashMap::from([((READY_A, 1), gone()), ((FIRST_BOARD, 0), read_only)]),
            update_complete_fails: Some(READY_A),
            on_write: Some(Box::new({
                let guard = guard.clone();
                move || guard.cancel(RUN)
            })),
            ..Default::default()
        };
        let succeeded = std::sync::Mutex::new(Vec::new());

        let outcome = write_layout(
            &guard,
            &layout,
            &last,
            true,
            RUN,
            |p| {
                if let RunProgress::Finished { succeeded: ok, .. } = p {
                    succeeded.lock().unwrap().push(ok);
                }
            },
            &writer,
        )
        .await;

        let board = |node_key: &str, total, written, path: Option<(&str, &str)>, error: Option<&str>| {
            BoardWritten {
                node_key: node_key.to_string(),
                total,
                written,
                failures: path
                    .into_iter()
                    .map(|(name, message)| FieldFailure {
                        path: vec!["Config".to_string(), name.to_string()],
                        message: message.to_string(),
                    })
                    .collect(),
                update_complete_error: error.map(String::from),
            }
        };
        assert_eq!(
            outcome,
            WriteOutcome::Finished(vec![
                board(FIRST_BOARD, 1, 0, Some(("Mode", "read-only")), None),
                board(READY_A, 3, 1, Some(("Delay", "gone")), Some("no reply")),
                board(READY_B, 1, 1, None, None),
            ])
        );
        let completed: Vec<Sent> = writer
            .sent
            .into_inner()
            .into_iter()
            .filter(|sent| matches!(sent, Sent::UpdateComplete(_)))
            .collect();
        assert_eq!(
            completed,
            vec![
                Sent::UpdateComplete(READY_A.to_string()),
                Sent::UpdateComplete(READY_B.to_string()),
            ]
        );
        assert_eq!(succeeded.into_inner().unwrap(), vec![false, false, true]);
    }

    #[tokio::test]
    async fn a_complete_or_cancelled_run_leaves_the_layout_and_its_files_as_they_were() {
        for cancel in [false, true] {
            let dir = std::env::temp_dir().join(format!("bowties_compare_unchanged_{cancel}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let layout = RwLock::new(Some(saved_layout(&dir)));
            let before = (state(layout.read().await.as_ref().unwrap()), files(&dir));
            let guard = ConfigReadGuard::new();
            let port = {
                let guard = guard.clone();
                FakePort {
                    memory: HashMap::from([(READY_A, [9, 9, 9]), (READY_B, [9, 9, 9])]),
                    on_read: Some(Box::new(move |_| {
                        if cancel {
                            guard.cancel(RUN);
                        }
                    })),
                    ..Default::default()
                }
            };

            let outcome = compare_layout(&guard, &layout, &Default::default(), true, RUN, |_| {}, |_| port).await;

            assert_eq!(outcome == CompareOutcome::Cancelled, cancel, "{outcome:?}");
            let after = (state(layout.read().await.as_ref().unwrap()), files(&dir));
            assert_eq!(after, before);
            let _ = std::fs::remove_dir_all(&dir);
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
        let layout = RwLock::new(Some(layout));

        let outcome = compare_layout(
            &ConfigReadGuard::new(),
            &layout,
            &Default::default(), true,
            RUN,
            |_| {},
            |_| FakePort::default(),
        )
        .await;

        let CompareOutcome::Complete(results) = outcome else {
            panic!("expected Complete, got {outcome:?}")
        };
        let layout = layout.into_inner().unwrap();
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
            (READY_A, compared()),
            (READY_B, compared()),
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

        let outcome = compare_layout(&guard, &layout, &Default::default(), true, RUN, |_| {}, |_| port).await;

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

            let outcome = compare_layout(guard, layout, &Default::default(), connected, RUN, |_| {}, |_| port).await;

            assert_eq!(outcome, CompareOutcome::Failed(message.to_string()));
            assert!(queried.borrow().is_empty());
        }
    }
}
