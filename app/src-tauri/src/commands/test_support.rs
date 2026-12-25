//! Shared test fixtures for the captured-layer (ADR-0015) command tests.

use bowties_core::layout::io::LayoutDirectoryReadData;
use bowties_core::layout::manifest::LayoutManifest;
use bowties_core::layout::pending_changes::{
    DispositionStatus, PendingChange, PendingChangeDisposition, PendingChangeKind, PendingChangeStatus,
};
use bowties_core::layout::state::LayoutState;
use bowties_core::node_key::NodeKey;
use std::collections::HashMap;

const NODE: &str = "05.02.01.02.03.00";

/// A layout with two waiting rows (c1 AlreadyApplied, c2 Conflict) held as
/// captured dispositions of one re-read node.
pub(crate) fn state_with_unsaved_reread() -> (LayoutState, NodeKey) {
    let cdi = lcc_rs::cdi::parser::parse_cdi(
        r#"<cdi><segment space="253" origin="0"><name>C</name><int size="1"><name>Mode</name></int></segment></cdi>"#,
    )
    .unwrap();
    let mut raw = bowties_core::memory_image::MemoryImage::default();
    raw.insert(253, 0, &[9]);
    let tree = bowties_core::node_tree::build_tree_from_values(NODE, &cdi, &raw);
    let key = NodeKey::parse(NODE).unwrap();
    let row = PendingChange {
        change_id: "c1".into(),
        kind: PendingChangeKind::Config,
        node_key: Some(key.to_string()),
        space: Some(253),
        offset: Some("0x00000000".into()),
        baseline_value: "1".into(),
        planned_value: "9".into(),
        status: PendingChangeStatus::Pending,
        error: None,
        updated_at: "2026-06-28T00:00:00Z".into(),
        origin: None,
    };
    let mut row2 = row.clone();
    row2.change_id = "c2".into();
    row2.offset = Some("0x00000004".into());
    let mut ls = LayoutState::from_loaded(
        std::env::temp_dir().join("bowties_s4b2_discard"),
        LayoutDirectoryReadData {
            manifest: LayoutManifest::new("id".into(), "t".into(), "t".into()),
            node_snapshots: vec![],
            bowties: Default::default(),
            pending_changes: vec![row, row2],
            recovery_occurred: false,
            channels: Default::default(),
            facilities: Default::default(),
            load_warnings: vec![],
            panel_migration: None,
        },
        HashMap::new(),
        HashMap::new(),
    );
    let _ = ls.install_reread(
        &key,
        tree,
        "2026-12-16T00:00:00Z",
        vec![
            PendingChangeDisposition {
                change_id: "c1".into(),
                status: DispositionStatus::AlreadyApplied,
                reason: None,
            },
            PendingChangeDisposition {
                change_id: "c2".into(),
                status: DispositionStatus::Conflict,
                reason: Some("changed on the node to 7".into()),
            },
        ],
    );
    (ls, key)
}
