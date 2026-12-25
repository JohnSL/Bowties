//! "Write layout to boards" workflow (spec 023).
//!
//! One run decides, for every board in the open layout, whether it can be
//! compared, then reads the ones that can and compares each with the layout.
//! Nothing here writes to a board, to `LayoutState` or to the layout files: the
//! layout is only ever borrowed, and the bus is reached through [`BoardPort`].

use crate::config_read_guard::{ConfigReadGuard, ConfigReadToken};
use std::collections::HashMap;
use std::path::Path;
use tokio::sync::RwLock;
use bowties_core::board_compare::{compare_board, BoardFields};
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

/// How far the reading has got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadProgress {
    /// Sent once, before any read: the boards that will be read, in order.
    Started { node_keys: Vec<String> },
    /// Elements of one board's configuration that have been read.
    Advanced { node_key: String, done: usize, total: usize },
    /// One board's read ended. Not sent for a cancelled read.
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

/// One comparison run over the open layout.
pub async fn compare_layout<P: BoardPort>(
    guard: &ConfigReadGuard,
    layout: &RwLock<Option<LayoutState>>,
    connected: bool,
    run_id: &str,
    on_progress: impl Fn(ReadProgress) + Send + Sync,
    make_port: impl FnOnce(&Path) -> P,
) -> CompareOutcome {
    // The read lock is released here, before anything waits on the bus.
    let Some((root, boards, pending, known)) = layout.read().await.as_ref().map(|open| {
        let boards = layout_boards(open);
        // The layout's trees remember which fields a board refused to write.
        let known: HashMap<String, NodeConfigTree> = boards
            .iter()
            .filter_map(|board| {
                let key = NodeKey::parse(&board.node_key).ok()?;
                Some((board.node_key.clone(), open.config_tree(&key)?.clone()))
            })
            .collect();
        (open.root().to_path_buf(), boards, open.pending_changes().to_vec(), known)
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

    let port = make_port(&root);
    let Some(excluded) = classify_boards(&boards, &port, || token.is_cancelled()).await else {
        return CompareOutcome::Cancelled;
    };

    on_progress(ReadProgress::Started {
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
                    on_progress(ReadProgress::Advanced {
                        node_key: board.node_key.clone(),
                        done,
                        total,
                    })
                };
                let finished = |succeeded| {
                    on_progress(ReadProgress::Finished {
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
        CompareOutcome::Cancelled
    } else {
        CompareOutcome::Complete(results)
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
            compare_layout(&ConfigReadGuard::new(), &layout, true, RUN, |_| {}, |_| port).await;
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

        let outcome = compare_layout(&guard, &layout, true, RUN, |_| {}, |_| port).await;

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
            true,
            RUN,
            |p| seen.lock().unwrap().push(p),
            |_| FakePort { failing: Some(READY_A), ..Default::default() },
        )
        .await;

        let advanced = |key: &str, done| ReadProgress::Advanced {
            node_key: key.to_string(),
            done,
            total: 3,
        };
        let finished = |key: &str, succeeded| ReadProgress::Finished {
            node_key: key.to_string(),
            succeeded,
        };
        assert_eq!(
            seen.into_inner().unwrap(),
            vec![
                ReadProgress::Started {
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

    #[tokio::test]
    async fn a_complete_or_cancelled_run_leaves_the_layout_and_its_files_as_they_were() {
        for cancel in [false, true] {
            let dir = std::env::temp_dir().join(format!("bowties_compare_unchanged_{cancel}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let pending = vec![pending_change(READY_A, "0x00000000", "7")];
            save_capture(
                &dir,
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
            let layout =
                RwLock::new(Some(layout_of(dir.clone(), two_boards(), pending, Default::default())));
            let state = |ls: &LayoutState| (ls.revision(), format!("{:?}", ls.pending_changes()));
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

            let outcome = compare_layout(&guard, &layout, true, RUN, |_| {}, |_| port).await;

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
            true,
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

        let outcome = compare_layout(&guard, &layout, true, RUN, |_| {}, |_| port).await;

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

            let outcome = compare_layout(guard, layout, connected, RUN, |_| {}, |_| port).await;

            assert_eq!(outcome, CompareOutcome::Failed(message.to_string()));
            assert!(queried.borrow().is_empty());
        }
    }
}
