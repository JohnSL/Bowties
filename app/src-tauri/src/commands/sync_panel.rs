//! Offline sync panel commands.
//!
//! Implements layout-match scoring, sync session building, and selective apply.
//! Pure domain logic (scoring, classification, CDI field resolution, change helpers)
//! lives in `bowties_core::sync`. This module owns only the Tauri command wrappers
//! and AppState coordination.

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use tauri::Manager;
use crate::layout::pending_changes::{PendingChange, PendingChangeKind, PendingChangeStatus};
use crate::state::{AppState, SyncMode};

use bowties_core::sync::writer::{
    self, BaselineUpdate, BusNodeError, LayoutNodeResources, LeafUpdate, MemoryPort, WriteFailure,
};
use bowties_core::sync::classifier::compute_layout_match;

// Re-export types used in IPC contracts from bowties-core.
pub use bowties_core::sync::classifier::{
    LayoutMatchStatus, SyncSession,
    ApplySyncResult,
};

// ── CDI / layout resolution (Tauri-dependent, stays here) ───────────────────

fn load_layout_snapshot(
    canonical_node_id: &str,
    root_path: &str,
) -> Result<crate::layout::node_snapshot::NodeSnapshot, String> {
    let base_file = std::path::Path::new(root_path);
    crate::layout::read_node_snapshot(base_file, canonical_node_id)
}

pub(crate) fn resolve_layout_cdi_from_snapshot(
    snapshot: &crate::layout::node_snapshot::NodeSnapshot,
    root_path: &str,
    app: &tauri::AppHandle,
) -> Result<lcc_rs::cdi::Cdi, String> {
    let base_file = std::path::Path::new(root_path);

    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Cannot resolve app data dir: {}", e))?;

    let xml = crate::layout::resolve_cdi_xml_for_snapshot(base_file, snapshot, &app_data_dir)
        .map_err(|e| format!("CDI not found for node {}: {}", snapshot.node_key, e))?;

    lcc_rs::cdi::parser::parse_cdi(&xml)
        .map_err(|e| format!("Cannot parse CDI for {}: {}", snapshot.node_key, e))
}

fn load_layout_node_resources(
    canonical_node_id: &str,
    root_path: &str,
    app: &tauri::AppHandle,
) -> Result<LayoutNodeResources, String> {
    let snapshot = load_layout_snapshot(canonical_node_id, root_path)?;
    let cdi = resolve_layout_cdi_from_snapshot(&snapshot, root_path, app)?;
    Ok(LayoutNodeResources { snapshot, cdi })
}

/// Adapts the live connection (peer sessions, node registry) and the active
/// layout's files to the writer's `MemoryPort`.
pub(crate) struct LivePort<'a> {
    pub(crate) state: &'a AppState,
    pub(crate) root_path: &'a str,
    pub(crate) app: &'a tauri::AppHandle,
}

impl LivePort<'_> {
    /// Resolve the peer session for a node. Placeholder (synthesized) nodes
    /// have no node ID and are not on the bus.
    async fn session(&self, node_key: &str) -> Result<lcc_rs::PeerSessionHandle, String> {
        let nk = crate::node_key::NodeKey::parse(node_key)
            .map_err(|_| format!("Invalid node key: {}", node_key))?;
        let node_id = self
            .state
            .node_registry
            .get_by_node_key(&nk)
            .await
            .and_then(|p| p.node_id())
            .ok_or_else(|| format!("Node not on bus: {}", node_key))?;
        self.state.peer_session(node_id).await
    }
}

impl MemoryPort for LivePort<'_> {
    fn load_layout_resources(&self, node_key: &str) -> Result<LayoutNodeResources, String> {
        load_layout_node_resources(node_key, self.root_path, self.app)
    }

    async fn resolve_bus_node(&self, node_key: &str) -> Result<(), BusNodeError> {
        let nk = crate::node_key::NodeKey::parse(node_key).map_err(|_| BusNodeError::InvalidNodeKey)?;
        match self.state.node_registry.get_by_node_key(&nk).await {
            Some(p) if p.node_id().is_some() => Ok(()),
            _ => Err(BusNodeError::NotOnBus),
        }
    }

    async fn peer_session_ready(&self, node_key: &str) -> Result<(), String> {
        self.session(node_key).await.map(|_| ())
    }

    async fn read_memory(
        &self,
        node_key: &str,
        space: u8,
        address: u32,
        size: u8,
        timeout_ms: u64,
    ) -> Result<Vec<u8>, String> {
        let session = self.session(node_key).await?;
        session
            .read_memory(space, address, size, timeout_ms)
            .await
            .map(|(data, _timing)| data)
            .map_err(|e| e.to_string())
    }

    async fn write_memory(
        &self,
        node_key: &str,
        space: u8,
        address: u32,
        data: Vec<u8>,
        timeout_ms: u64,
    ) -> Result<(), WriteFailure> {
        let session = self
            .session(node_key)
            .await
            .map_err(|message| WriteFailure::Other { message })?;
        session
            .write_memory(space, address, data, timeout_ms)
            .await
            .map_err(WriteFailure::from)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingChangeInput {
    pub kind: PendingChangeKind,
    pub node_id: Option<String>,
    pub space: Option<u8>,
    pub offset: Option<String>,
    pub baseline_value: String,
    pub planned_value: String,
    /// The facility staging this change; `None` for a hand edit.
    #[serde(default)]
    pub origin: Option<crate::layout::pending_changes::PendingChangeOrigin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingChangeRow {
    pub change_id: String,
    pub kind: PendingChangeKind,
    pub node_id: Option<String>,
    pub space: Option<u8>,
    pub offset: Option<String>,
    pub baseline_value: String,
    pub planned_value: String,
    pub status: PendingChangeStatus,
    pub error: Option<String>,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::layout::pending_changes::PendingChangeOrigin>,
}



/// Remove the named Pending Change rows, then upsert each of `changes`.
/// Returns the ids of the rows now holding `changes`, in input order. All or
/// nothing: any invalid change or unknown removal id leaves the rows untouched.
fn record_pending_changes_in(
    layout: &mut bowties_core::layout::state::LayoutState,
    changes: Vec<PendingChange>,
    remove_change_ids: &[String],
) -> Result<Vec<String>, String> {
    for change in &changes {
        change.validate()?;
    }
    if let Some(unknown) = remove_change_ids
        .iter()
        .find(|id| !layout.pending_changes().iter().any(|c| c.change_id == **id))
    {
        return Err(format!("Change not found: {}", unknown));
    }

    let remove_ids = remove_change_ids.iter().cloned().collect();
    layout.remove_pending_changes(&remove_ids);
    Ok(changes
        .into_iter()
        .map(|change| layout.upsert_pending_change(change))
        .collect())
}

fn new_pending_change(input: PendingChangeInput) -> PendingChange {
    PendingChange {
        // Unique change ID (UUID + timestamp)
        change_id: format!(
            "{}-{}",
            Uuid::new_v4(),
            chrono::Utc::now().timestamp_millis()
        ),
        kind: input.kind,
        node_key: input.node_id,
        space: input.space,
        offset: input.offset,
        baseline_value: input.baseline_value,
        planned_value: input.planned_value,
        status: PendingChangeStatus::Pending,
        error: None,
        updated_at: chrono::Utc::now().to_rfc3339(),
        origin: input.origin,
    }
}

/// Record a Save's Pending Changes in one step. All removals and upserts happen
/// under one layout write guard, so the frontend sees one state-changed event.
#[tauri::command]
pub async fn record_pending_changes(
    changes: Vec<PendingChangeInput>,
    remove_change_ids: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let changes = changes.into_iter().map(new_pending_change).collect();

    // In-memory only pre-save path.
    let (ids, row_count) = {
        let mut guard = state.layout_write().await;
        let layout = guard.as_mut().ok_or_else(|| "No layout is open".to_string())?;
        let ids = record_pending_changes_in(layout, changes, &remove_change_ids)?;
        (ids, layout.pending_changes().len())
    };

    // Update pending count in active layout context
    {
        let mut guard = state.active_layout.write().await;
        if let Some(ctx) = &mut *guard {
            ctx.pending_change_count = row_count;
        }
    }

    Ok(ids)
}

#[tauri::command]
pub async fn revert_pending_change(
    change_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    // Remove from in-memory cache
    let (removed, row_count) = {
        let mut guard = state.layout_write().await;
        match guard.as_mut() {
            Some(layout) => {
                let ids = std::collections::HashSet::from([change_id.clone()]);
                (layout.remove_pending_changes(&ids) > 0, layout.pending_changes().len())
            }
            None => (false, 0),
        }
    };

    if !removed {
        return Err(format!("Change not found: {}", change_id));
    }

    // Update pending count in active layout context
    {
        let mut guard = state.active_layout.write().await;
        if let Some(ctx) = &mut *guard {
            ctx.pending_change_count = row_count;
        }
    }

    Ok(true)
}

#[tauri::command]
pub async fn list_pending_changes(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<PendingChangeRow>, String> {
    let layout_guard = state.layout_state.read().await;
    Ok(pending_change_rows(layout_guard.as_ref()))
}

/// The Sync Panel's rows: the saved Pending Changes with any captured
/// re-read dispositions overlaid (Conflict / AlreadyApplied).
fn pending_change_rows(layout: Option<&bowties_core::layout::state::LayoutState>) -> Vec<PendingChangeRow> {
    let changes = layout.map(|layout| layout.effective_pending_changes()).unwrap_or_default();
    changes
        .iter()
        .map(|c| PendingChangeRow {
            change_id: c.change_id.clone(),
            kind: c.kind.clone(),
            node_id: c.node_key.clone(),
            space: c.space,
            offset: c.offset.clone(),
            baseline_value: c.baseline_value.clone(),
            planned_value: c.planned_value.clone(),
            status: c.status.clone(),
            error: c.error.clone(),
            updated_at: c.updated_at.clone(),
            origin: c.origin.clone(),
        })
        .collect()
}

#[tauri::command]
pub async fn compute_layout_match_status(
    discovered_node_ids: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Result<LayoutMatchStatus, String> {
    let context = {
        let guard = state.active_layout.read().await;
        guard
            .as_ref()
            .cloned()
            .ok_or_else(|| "No layout is active".to_string())?
    };

    let layout_ids: std::collections::HashSet<String> = context
        .layout_node_keys
        .iter()
        .map(|nk| nk.to_string())
        .collect();

    let discovered_ids: std::collections::HashSet<String> = discovered_node_ids
        .iter()
        .map(|id| id.replace('.', "").to_uppercase())
        .collect();

    Ok(compute_layout_match(&layout_ids, &discovered_ids))
}

#[tauri::command]
pub async fn build_sync_session(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<SyncSession, String> {
    // Must have an active layout and be connected
    let context = {
        let guard = state.active_layout.read().await;
        guard
            .as_ref()
            .cloned()
            .ok_or_else(|| "No layout is active".to_string())?
    };

    if !state.is_connected().await {
        return Err("Not connected to network".to_string());
    }

    let changes = current_pending_changes(&state).await;
    let port = LivePort { state: &state, root_path: &context.root_path, app: &app };
    let outcome = writer::classify_session(&port, &changes).await;

    // Rows the board already holds: commit the leaf and the snapshot baseline as
    // a write would, refresh the tree, drop the rows. The session's
    // `already_applied_count` tells the user.
    if !outcome.already_applied_ids.is_empty() {
        let errors = apply_write_effects(
            &state,
            &app,
            &context.root_path,
            WriteEffects {
                leaf_updates: &outcome.leaf_updates,
                nodes_written: &std::collections::HashSet::new(),
                baseline_updates: &outcome.baseline_updates,
                updated_rows: Vec::new(),
                cleared_ids: &outcome.already_applied_ids,
            },
        )
        .await;
        for e in errors {
            eprintln!("[sync] {}", e);
        }
    }

    Ok(outcome.session)
}

#[cfg(test)]
mod tests {
    use super::{fold_leaf_and_baseline_updates, pending_change_rows};

    #[test]
    fn sync_panel_rows_carry_the_captured_dispositions() {
        use bowties_core::layout::pending_changes::PendingChangeStatus;
        let (ls, _) = crate::commands::test_support::state_with_unsaved_reread();
        let rows = pending_change_rows(Some(&ls));
        assert_eq!(rows[0].status, PendingChangeStatus::AlreadyApplied);
        assert_eq!(rows[1].status, PendingChangeStatus::Conflict);
        assert_eq!(rows[1].error.as_deref(), Some("changed on the node to 7"));
        assert!(pending_change_rows(None).is_empty());
    }

    #[test]
    fn a_batch_records_every_change_and_removes_the_named_rows() {
        let (mut ls, _) = crate::commands::test_support::state_with_unsaved_reread();
        let mut same_target = ls.pending_changes()[0].clone();
        same_target.change_id = "new-1".into();
        same_target.planned_value = "33".into();
        let mut other_target = make_change("new-2");
        other_target.offset = Some("0x00000020".into());

        let ids = super::record_pending_changes_in(
            &mut ls,
            vec![same_target, other_target],
            &["c2".to_string()],
        )
        .unwrap();

        assert_eq!(ids, vec!["c1", "new-2"]);
        let rows: Vec<(&str, &str)> = ls
            .pending_changes()
            .iter()
            .map(|c| (c.change_id.as_str(), c.planned_value.as_str()))
            .collect();
        assert_eq!(rows, vec![("c1", "33"), ("new-2", "20")]);
    }

    #[test]
    fn a_batch_with_a_bad_entry_leaves_the_rows_untouched() {
        let (mut ls, _) = crate::commands::test_support::state_with_unsaved_reread();
        let before = format!("{:?}", ls.pending_changes());
        let mut invalid = make_change("new-2");
        invalid.offset = Some("0x00000020".into());
        invalid.status = PendingChangeStatus::Failed;

        let result = super::record_pending_changes_in(
            &mut ls,
            vec![make_change("new-1"), invalid],
            &["c2".to_string()],
        );
        assert_eq!(result, Err("failed rows must include error text".to_string()));
        assert_eq!(format!("{:?}", ls.pending_changes()), before);

        let result = super::record_pending_changes_in(
            &mut ls,
            vec![make_change("new-1")],
            &["c2".to_string(), "row-9".to_string()],
        );
        assert_eq!(result, Err("Change not found: row-9".to_string()));
        assert_eq!(format!("{:?}", ls.pending_changes()), before);
    }

    use bowties_core::sync::changes::remove_changes_by_id;
    use bowties_core::sync::field_meta::{find_field_meta_in_cdi, find_snapshot_field_label};
    use crate::layout::node_snapshot::{NodeSnapshot, SnapshotLeafValue};
    use crate::layout::pending_changes::{PendingChange, PendingChangeKind, PendingChangeStatus};
    use crate::layout::node_snapshot::{CdiReference, CaptureStatus, SnipSnapshot};
    use lcc_rs::NodeID;
    use lcc_rs::cdi::{Cdi, DataElement, EventIdElement, Group, Segment};
    use std::collections::HashSet;

    fn make_change(change_id: &str) -> PendingChange {
        PendingChange {
            change_id: change_id.to_string(),
            kind: PendingChangeKind::Config,
            node_key: Some(NodeID::new([0x05, 0x02, 0x01, 0x02, 0x03, 0x00]).to_canonical()),
            space: Some(253),
            offset: Some("0x00000010".to_string()),
            baseline_value: "10".to_string(),
            planned_value: "20".to_string(),
            status: PendingChangeStatus::Pending,
            error: None,
            updated_at: "2026-04-25T00:00:00Z".to_string(),
            origin: None,
        }
    }

    const WRITE_NODE: &str = "0201570002D9";

    fn write_tree(committed: i64) -> crate::node_tree::NodeConfigTree {
        use crate::node_tree::{ConfigNode, ConfigValue, LeafType, NodeConfigTree, SegmentNode};
        use bowties_core::sync::field_meta::{field_meta_to_leaf, FieldMeta};
        let mut leaf = field_meta_to_leaf(
            &FieldMeta { leaf_type: LeafType::Int, size: 1, field_label: String::new() },
            253,
            100,
        );
        leaf.value = Some(ConfigValue::Int { value: committed });
        NodeConfigTree {
            node_id: "02.01.57.00.02.D9".to_string(),
            identity: None,
            connector_profile: None,
            connector_profile_warning: None,
            unknown_variants: Vec::new(),
            profile_applied: false,
            segments: vec![SegmentNode {
                name: "Seg".to_string(),
                description: None,
                origin: 0,
                space: 253,
                children: vec![ConfigNode::Leaf(leaf)],
            }],
        }
    }

    fn tree_value(tree: &crate::node_tree::NodeConfigTree) -> Option<i64> {
        use crate::node_tree::{ConfigNode, ConfigValue};
        match &tree.segments[0].children[0] {
            ConfigNode::Leaf(l) => match l.value.as_ref() {
                Some(ConfigValue::Int { value }) => Some(*value),
                _ => None,
            },
            _ => None,
        }
    }

    #[test]
    fn confirmed_write_moves_saved_tree_captured_tree_and_baseline_together() {
        use crate::layout::node_snapshot::SnapshotValueNode;
        use bowties_core::layout::state::LayoutState;
        use bowties_core::sync::writer::{BaselineUpdate, LeafUpdate};

        let key = crate::node_key::NodeKey::parse(WRITE_NODE).unwrap();
        let mut snapshot = NodeSnapshot {
            node_key: WRITE_NODE.to_string(),
            node_id: Some(NodeID::from_hex_string(WRITE_NODE).unwrap()),
            profile_stem: None,
            lifecycle: crate::layout::node_snapshot::NodeSnapshotLifecycle::Persisted,
            captured_at: "2026-04-26T00:00:00Z".to_string(),
            capture_status: CaptureStatus::Complete,
            missing: Vec::new(),
            snip: SnipSnapshot::default(),
            cdi_ref: CdiReference {
                cache_key: "cache".to_string(),
                version: "1.0".to_string(),
                fingerprint: "fp".to_string(),
            },
            config: Default::default(),
            producer_identified_events: Vec::new(),
        };
        snapshot.add_config_leaf(
            &["Mast".to_string()],
            SnapshotLeafValue {
                value: "1".to_string(),
                space: Some(253),
                offset: Some("0x00000064".to_string()),
            },
        );
        let loaded = bowties_core::layout::io::LayoutDirectoryReadData {
            manifest: bowties_core::layout::manifest::LayoutManifest {
                schema_version: 4,
                layout_id: "t".to_string(),
                captured_at: "2026-04-26T00:00:00Z".to_string(),
                last_saved_at: "2026-04-26T00:00:00Z".to_string(),
                active_mode: "offline_file".to_string(),
                match_thresholds: Default::default(),
                connections: Vec::new(),
            },
            node_snapshots: vec![snapshot],
            bowties: Default::default(),
            pending_changes: Vec::new(),
            recovery_occurred: false,
            channels: Default::default(),
            facilities: Default::default(),
            load_warnings: Vec::new(),
            panel_migration: None,
        };
        let mut ls = LayoutState::from_loaded(
            std::path::PathBuf::from("/tmp"),
            loaded,
            Default::default(),
            [(key, write_tree(1))].into_iter().collect(),
        );
        let _ = ls.install_read_tree(&key, write_tree(1), "2026-12-13T10:00:00Z");

        let changed = fold_leaf_and_baseline_updates(
            &mut ls,
            &[LeafUpdate::Commit {
                node_key: WRITE_NODE.to_string(),
                space: 253,
                address: 100,
                value: crate::node_tree::ConfigValue::Int { value: 5 },
            }],
            &[BaselineUpdate {
                node_key: WRITE_NODE.to_string(),
                space: 253,
                offset: "0x00000064".to_string(),
                planned_value: "5".to_string(),
            }],
        );

        assert_eq!(changed, vec![(WRITE_NODE.to_string(), 1)]);
        assert_eq!(tree_value(ls.saved_node(&key).unwrap().tree.as_ref().unwrap()), Some(5));
        assert_eq!(tree_value(ls.captured_node(&key).unwrap().tree.as_ref().unwrap()), Some(5));
        match &ls.saved_node(&key).unwrap().snapshot.config["Mast"] {
            SnapshotValueNode::Leaf(l) => assert_eq!(l.value, "5"),
            _ => panic!("expected leaf"),
        }
        assert!(!ls.has_unsaved_capture(&key));
    }

    #[test]
    fn removes_only_cleared_change_ids_from_cache() {
        let mut cache = vec![make_change("row-1"), make_change("row-2"), make_change("row-3")];
        let cleared_ids = HashSet::from(["row-2".to_string(), "row-3".to_string()]);

        let removed = remove_changes_by_id(&mut cache, &cleared_ids);

        assert_eq!(removed, 2);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache[0].change_id, "row-1");
    }

    #[test]
    fn does_not_change_cache_when_no_ids_match() {
        let mut cache = vec![make_change("row-1")];
        let cleared_ids = HashSet::from(["row-9".to_string()]);

        let removed = remove_changes_by_id(&mut cache, &cleared_ids);

        assert_eq!(removed, 0);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache[0].change_id, "row-1");
    }

    #[test]
    fn finds_snapshot_field_label_from_saved_path_tree() {
        let mut snapshot = NodeSnapshot {
            node_key: NodeID::new([0x02, 0x01, 0x57, 0x00, 0x02, 0xD9]).to_canonical(),
            node_id: Some(NodeID::new([0x02, 0x01, 0x57, 0x00, 0x02, 0xD9])),
            profile_stem: None,
            lifecycle: crate::layout::node_snapshot::NodeSnapshotLifecycle::Persisted,
            captured_at: "2026-04-26T00:00:00Z".to_string(),
            capture_status: CaptureStatus::Complete,
            missing: Vec::new(),
            snip: SnipSnapshot::default(),
            cdi_ref: CdiReference {
                cache_key: "cache".to_string(),
                version: "1.0".to_string(),
                fingerprint: "fp".to_string(),
            },
            config: Default::default(),
            producer_identified_events: Vec::new(),
        };

        snapshot.add_config_leaf(
            &[
                "Port I/O".to_string(),
                "Line(2)".to_string(),
                "Event(0)".to_string(),
                "Indicator".to_string(),
            ],
            SnapshotLeafValue {
                value: "02.01.57.00.02.D9.02.66".to_string(),
                space: Some(253),
                offset: Some("0x00000010".to_string()),
            },
        );

        assert_eq!(
            find_snapshot_field_label(&snapshot, 253, "0x00000010").as_deref(),
            Some("Port I/O.Line(2).Event(0).Indicator")
        );
    }

    #[test]
    fn finds_cdi_field_label_for_replicated_event_path() {
        let cdi = Cdi {
            identification: None,
            acdi: None,
            segments: vec![Segment {
                name: Some("Port I/O".to_string()),
                description: None,
                space: 253,
                origin: 0,
                elements: vec![DataElement::Group(Group {
                    name: Some("Line".to_string()),
                    description: None,
                    offset: 0,
                    replication: 3,
                    repname: Vec::new(),
                    elements: vec![DataElement::Group(Group {
                        name: Some("Event".to_string()),
                        description: None,
                        offset: 0,
                        replication: 2,
                        repname: Vec::new(),
                        elements: vec![DataElement::EventId(EventIdElement {
                            name: Some("Indicator".to_string()),
                            description: None,
                            offset: 0,
                        })],
                        hints: None,
                    })],
                    hints: None,
                })],
            }],
        };

        let meta = find_field_meta_in_cdi(&cdi, 253, 32).expect("expected field metadata");

        assert_eq!(meta.field_label, "Port I/O.Line(2).Event(0).Indicator");
    }

    #[tokio::test]
    async fn update_complete_without_a_connection_sends_nothing_and_is_not_an_error() {
        let sent = super::send_node_update_complete(&crate::state::AppState::new(), "050201020300").await;

        assert_eq!(sent, Ok(false));
    }

    #[test]
    fn pending_change_kind_serializes_to_camel_case() {
        // PendingChangeKind has serde(rename_all = "camelCase"), so serde
        // serialization must produce "bowtieMetadata" not "bowtiemetadata".
        // The kind round-trips through list → replace via serde, so this
        // validates the enum variants produce correct IPC strings.
        let json = serde_json::to_string(&PendingChangeKind::BowtieMetadata).unwrap();
        assert_eq!(json, r#""bowtieMetadata""#);

        let json = serde_json::to_string(&PendingChangeKind::BowtieEvent).unwrap();
        assert_eq!(json, r#""bowtieEvent""#);

        let json = serde_json::to_string(&PendingChangeKind::Config).unwrap();
        assert_eq!(json, r#""config""#);
    }

    #[test]
    fn pending_change_kind_round_trips_through_serde_json() {
        // Deserializing a camelCase string must produce the correct enum variant.
        let kind: PendingChangeKind = serde_json::from_str(r#""bowtieMetadata""#).unwrap();
        assert_eq!(kind, PendingChangeKind::BowtieMetadata);

        let kind: PendingChangeKind = serde_json::from_str(r#""bowtieEvent""#).unwrap();
        assert_eq!(kind, PendingChangeKind::BowtieEvent);

        let kind: PendingChangeKind = serde_json::from_str(r#""config""#).unwrap();
        assert_eq!(kind, PendingChangeKind::Config);
    }

    /// S8.11-T1: a placeholder NodeKey must round-trip through PendingChange
    /// without crashing. Previously, `parse_opt_node_id` called
    /// `NodeID::from_hex_string` which rejects `placeholder:*` keys.
    #[test]
    fn pending_change_accepts_placeholder_node_key() {
        let placeholder_key = "placeholder:a1b2c3d4-e5f6-7890-abcd-ef1234567890".to_string();
        let change = PendingChange {
            change_id: "test-placeholder".to_string(),
            kind: PendingChangeKind::Config,
            node_key: Some(placeholder_key.clone()),
            space: Some(253),
            offset: Some("0x00000010".to_string()),
            baseline_value: "0".to_string(),
            planned_value: "1".to_string(),
            status: PendingChangeStatus::Pending,
            error: None,
            updated_at: "2026-05-26T00:00:00Z".to_string(),
            origin: None,
        };
        // Round-trip through serde_yaml (disk format)
        let yaml = serde_yaml_ng::to_string(&change).unwrap();
        let restored: PendingChange = serde_yaml_ng::from_str(&yaml).unwrap();
        assert_eq!(restored.node_key.as_deref(), Some(placeholder_key.as_str()));
    }

    /// S8.11-T1: backward compat — existing changes with canonical hex NodeIDs
    /// still round-trip correctly after the type change.
    #[test]
    fn pending_change_round_trips_hex_node_id() {
        let change = make_change("compat-test");
        let yaml = serde_yaml_ng::to_string(&change).unwrap();
        let restored: PendingChange = serde_yaml_ng::from_str(&yaml).unwrap();
        assert_eq!(restored.node_key, change.node_key);
    }
}

#[tauri::command]
pub async fn set_sync_mode(
    mode: SyncMode,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    let mode_str = match &mode {
        SyncMode::TargetLayoutBus => "target_layout_bus",
        SyncMode::BenchOtherBus => "bench_other_bus",
    };
    *state.sync_mode.write().await = Some(mode);
    Ok(mode_str.to_string())
}

/// Snapshot of the open layout's Pending Changes (empty when no layout is open).
async fn current_pending_changes(state: &AppState) -> Vec<PendingChange> {
    state
        .layout_state
        .read()
        .await
        .as_ref()
        .map(|layout| layout.pending_changes().to_vec())
        .unwrap_or_default()
}

/// A writer's results to fold into the app: tree leaf changes, Update Complete
/// targets, snapshot baselines, and the per-row results.
pub(crate) struct WriteEffects<'a> {
    pub leaf_updates: &'a [LeafUpdate],
    pub nodes_written: &'a std::collections::HashSet<String>,
    pub baseline_updates: &'a [BaselineUpdate],
    /// Rows whose status or reason changed and which stay pending.
    pub updated_rows: Vec<PendingChange>,
    /// Rows to remove (applied, already applied, read-only cleared).
    pub cleared_ids: &'a std::collections::HashSet<String>,
}

/// Fold a writer's leaf and baseline updates into `ls`, returning the changed
/// nodes' keys with their leaf counts. Each Commit moves the saved tree, the
/// captured tree and the saved snapshot baseline together (via
/// `apply_confirmed_write`), so a confirmed write never creates an unsaved
/// capture. A baseline pairs with a Commit when node, space and address match
/// the baseline's offset; baselines with no matching Commit are still applied.
fn fold_leaf_and_baseline_updates(
    ls: &mut bowties_core::layout::state::LayoutState,
    leaf_updates: &[LeafUpdate],
    baseline_updates: &[BaselineUpdate],
) -> Vec<(String, usize)> {
    let offset_address = |offset: &str| {
        u32::from_str_radix(offset.trim_start_matches("0x").trim_start_matches("0X"), 16).ok()
    };
    let mut paired = vec![false; baseline_updates.len()];
    for update in leaf_updates {
        match update {
            LeafUpdate::Commit { node_key, space, address, value } => {
                let Ok(nk) = crate::node_key::NodeKey::parse(node_key) else { continue };
                let pair = baseline_updates.iter().enumerate().find(|(i, b)| {
                    !paired[*i]
                        && b.node_key == *node_key
                        && b.space == *space
                        && offset_address(&b.offset) == Some(*address)
                });
                let baseline = pair.map(|(i, b)| {
                    paired[i] = true;
                    (b.offset.as_str(), b.planned_value.as_str())
                });
                ls.apply_confirmed_write(&nk, *space, *address, value.clone(), baseline);
            }
            LeafUpdate::MarkReadOnly { node_key, space, address } => {
                let Ok(nk) = crate::node_key::NodeKey::parse(node_key) else { continue };
                ls.mark_leaf_read_only(&nk, *space, *address);
            }
        }
    }
    // Keep the in-memory saved snapshot at the written baseline so a later
    // re-save does not restore the pre-write value.
    for (i, BaselineUpdate { node_key, space, offset, planned_value }) in baseline_updates.iter().enumerate() {
        if paired[i] {
            continue;
        }
        if let Ok(nk) = crate::node_key::NodeKey::parse(node_key) {
            ls.update_snapshot_config(&nk, *space, offset, planned_value);
        }
    }
    let mut changed_trees = Vec::new();
    for node_key in writer::changed_node_keys(leaf_updates) {
        let Ok(nk) = crate::node_key::NodeKey::parse(&node_key) else { continue };
        if let Some(tree) = ls.config_tree(&nk) {
            changed_trees.push((node_key, crate::node_tree::count_leaves(tree)));
        }
    }
    changed_trees
}

/// Send Update Complete to one node, so that it takes up what was written.
/// `Ok(false)` when there is no connection or the node is unknown, so that
/// nothing was sent.
pub(crate) async fn send_node_update_complete(
    state: &AppState,
    node_key: &str,
) -> Result<bool, String> {
    let Some(connection) = state.connection_arc().await else { return Ok(false) };
    let Ok(nk) = crate::node_key::NodeKey::parse(node_key) else { return Ok(false) };
    let Some(proxy) = state.node_registry.get_by_node_key(&nk).await else { return Ok(false) };
    let mut conn = connection.lock().await;
    conn.send_update_complete(proxy.alias()).await.map_err(|e| e.to_string())?;
    Ok(true)
}

/// Fold a writer's results into the app: commit or mark leaves in the
/// `LayoutState` trees and saved snapshots, send Update Complete to written
/// nodes, update and persist the Pending Change rows, and persist snapshot
/// baselines. Shared by the Sync Panel apply and the Save write path. Returns
/// persistence failures as messages (the row and tree updates still stand).
pub(crate) async fn apply_write_effects(
    state: &AppState,
    app: &tauri::AppHandle,
    root_path: &str,
    effects: WriteEffects<'_>,
) -> Vec<String> {
    let mut errors = Vec::new();
    // Trees changed by this write, with their leaf counts, announced after the
    // guard is released so the frontend reloads them.
    let mut changed_trees: Vec<(String, usize)> = Vec::new();

    // Commit values / read-only marks in the LayoutState tree
    if !effects.leaf_updates.is_empty() || !effects.baseline_updates.is_empty() {
        let mut layout_guard = state.layout_write().await;
        if let Some(ls) = layout_guard.as_mut() {
            changed_trees = fold_leaf_and_baseline_updates(ls, effects.leaf_updates, effects.baseline_updates);
        }
    }

    for (node_key, leaf_count) in &changed_trees {
        super::cdi::emit_node_tree_updated(app, node_key, *leaf_count);
    }

    // Send Update Complete to each node that had successful writes
    for node_key in effects.nodes_written {
        if let Err(e) = send_node_update_complete(state, node_key).await {
            errors.push(format!("Update Complete failed for {}: {}", node_key, e));
        }
    }

    // Update and remove rows in LayoutState
    let rows_changed = !effects.cleared_ids.is_empty() || !effects.updated_rows.is_empty();
    if rows_changed {
        let row_count = {
            let mut guard = state.layout_write().await;
            match guard.as_mut() {
                Some(layout) => layout.apply_pending_row_results(effects.updated_rows, effects.cleared_ids),
                None => 0,
            }
        };

        // Update pending count
        let mut guard = state.active_layout.write().await;
        if let Some(ctx) = &mut *guard {
            ctx.pending_change_count = row_count;
        }
    }

    // Persist pending changes and update node snapshot baselines on disk
    let base_file = std::path::Path::new(root_path);
    if rows_changed {
        let rows = current_pending_changes(state).await;
        if let Err(e) = crate::layout::update_pending_changes(base_file, &rows) {
            errors.push(format!("Failed to persist pending changes: {}", e));
        }
    }

    if !effects.baseline_updates.is_empty() {
        // Update node snapshot baselines for successfully applied config changes
        let mut updated_snapshots: std::collections::HashMap<String, crate::layout::node_snapshot::NodeSnapshot> =
            std::collections::HashMap::new();
        let applied_at = chrono::Utc::now().to_rfc3339();

        for BaselineUpdate { node_key: canonical_nid, space, offset: offset_hex, planned_value } in effects.baseline_updates {
            if !updated_snapshots.contains_key(canonical_nid) {
                match crate::layout::read_node_snapshot(base_file, canonical_nid) {
                    Ok(snapshot) => {
                        updated_snapshots.insert(canonical_nid.clone(), snapshot);
                    }
                    Err(e) => {
                        errors.push(format!("Failed to read snapshot for {}: {}", canonical_nid, e));
                        continue;
                    }
                }
            }
            if let Some(snapshot) = updated_snapshots.get_mut(canonical_nid) {
                crate::layout::node_snapshot::update_snapshot_baseline_and_capture_time(
                    snapshot,
                    *space,
                    offset_hex,
                    planned_value,
                    &applied_at,
                );
            }
        }

        // Write back modified snapshots in one partial-update call
        let to_write: Vec<crate::layout::node_snapshot::NodeSnapshot> =
            updated_snapshots.into_values().collect();
        if !to_write.is_empty() {
            if let Err(e) = crate::layout::update_node_snapshots(base_file, &to_write) {
                errors.push(format!("Failed to persist snapshot updates: {}", e));
            }
        }
    }

    errors
}

/// What a Save's bus-write phase did.
pub(crate) struct RecordedWriteReport {
    pub counts: writer::SaveWriteCounts,
    /// Persistence or Update Complete failures; the per-row results stand.
    pub errors: Vec<String>,
    /// Nodes whose config trees the writes changed (the frontend reloads them
    /// before it drops the drafts).
    pub written_node_ids: Vec<String>,
}

/// Write the Config rows a Save recorded (`recorded_ids`) through the one
/// writer, read them back, and fold the results into `LayoutState` and the
/// layout files at `root_path`. Rows not in `recorded_ids` are not touched.
pub(crate) async fn write_recorded_rows(
    state: &AppState,
    app: &tauri::AppHandle,
    root_path: &str,
    recorded_ids: &std::collections::HashSet<String>,
) -> RecordedWriteReport {
    let rows = current_pending_changes(state).await;
    let port = LivePort { state, root_path, app };
    let outcome = writer::write_recorded_changes(&port, &rows, recorded_ids).await;
    let written_node_ids = writer::changed_node_keys(&outcome.leaf_updates);
    let errors = apply_write_effects(
        state,
        app,
        root_path,
        WriteEffects {
            leaf_updates: &outcome.leaf_updates,
            nodes_written: &outcome.nodes_written,
            baseline_updates: &outcome.baseline_updates,
            updated_rows: outcome.updated_rows,
            cleared_ids: &outcome.cleared_ids,
        },
    )
    .await;
    RecordedWriteReport { counts: outcome.counts, errors, written_node_ids }
}

/// Number of Pending Change rows still waiting in the open layout.
pub(crate) async fn waiting_pending_change_count(state: &AppState) -> usize {
    current_pending_changes(state)
        .await
        .iter()
        .filter(|r| r.status.is_waiting())
        .count()
}

#[tauri::command]
pub async fn apply_sync_changes(
    apply_change_ids: Vec<String>,
    skip_change_ids: Vec<String>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<ApplySyncResult, String> {
    // Must have an active layout
    let context = {
        let guard = state.active_layout.read().await;
        guard
            .as_ref()
            .cloned()
            .ok_or_else(|| "No layout is active".to_string())?
    };

    // Must be connected
    if !state.is_connected().await {
        return Err("Not connected to network".to_string());
    }

    let changes = current_pending_changes(&state).await;
    let port = LivePort { state: &state, root_path: &context.root_path, app: &app };
    let outcome = writer::apply_changes(&port, &changes, &apply_change_ids, &skip_change_ids).await;

    let cleared_ids = outcome.cleared_ids();
    let errors = apply_write_effects(
        &state,
        &app,
        &context.root_path,
        WriteEffects {
            leaf_updates: &outcome.leaf_updates,
            nodes_written: &outcome.nodes_written,
            baseline_updates: &outcome.baseline_updates,
            updated_rows: Vec::new(),
            cleared_ids: &cleared_ids,
        },
    )
    .await;
    for e in errors {
        eprintln!("[sync] {}", e);
    }

    Ok(outcome.result)
}
