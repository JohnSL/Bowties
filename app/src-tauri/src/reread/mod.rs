//! Re-read workflow (Spec 022): read one saved node's configuration again,
//! compare it with the saved values, and decide what (if anything) changes.
//!
//! Owner of the rule "a failed or cancelled re-read changes nothing" and of
//! the post-read decision for an unchanged read. The read stage itself is
//! `commands::cdi::read_config_stage`; the IPC boundary is `commands::reread`.
//! Applying changes to the captured layer belongs to a later slice (S4).

use bowties_core::layout::capture::flatten_tree_leaves;
use bowties_core::layout::node_snapshot::NodeSnapshot;
use bowties_core::layout::state::LayoutState;
use bowties_core::node_key::NodeKey;
use bowties_core::reread::{reconcile_reread, RereadOutcome};
use lcc_rs::cdi::Cdi;
use serde::Serialize;

use crate::config_read::{ReadBuffer, ReadFailureReason, ReadOutcome};

/// Why a re-read did not complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RereadFailure {
    Offline,
    Timeout,
    ReadError,
    CdiNotCached,
    NotEligible,
    Busy,
    NoLayout,
}

/// One changed field in the outcome DTO. Later slices fill `group`/`hidden`
/// from the layout's managed fields; until then every change is `unmanaged`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupedChangeDto {
    pub path: String,
    pub space: Option<u8>,
    pub offset: Option<String>,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub group: String,
    pub hidden: bool,
    pub element_path: Vec<String>,
}

/// Outcome of a complete re-read. Fields filled by later slices are plain JSON
/// arrays for now and can be widened to typed elements then.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RereadOutcomeDto {
    pub node_key: String,
    pub values_read: usize,
    pub cdi_changed: bool,
    pub changes: Vec<GroupedChangeDto>,
    pub added_paths: Vec<String>,
    pub removed_paths: Vec<String>,
    pub dispositions: Vec<serde_json::Value>,
    pub bowtie_effects: Vec<serde_json::Value>,
    pub bowtie_removals: Vec<String>,
    pub has_layout_changes: bool,
}

/// Result of `reread_node_config`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RereadResult {
    Complete {
        outcome: RereadOutcomeDto,
        staged: bool,
        captured_at_persisted: bool,
        /// The whole persisted snapshot; `Some` only when `captured_at_persisted`.
        node_snapshot: Option<NodeSnapshot>,
    },
    Failed { reason: RereadFailure, message: String },
    Cancelled,
}

/// `node-reread-progress` event payload.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RereadProgress {
    pub node_id: String,
    pub elements_read: usize,
    pub total_elements: usize,
    pub percentage: u8,
}

fn failed(reason: RereadFailure, message: &str) -> RereadResult {
    RereadResult::Failed { reason, message: message.to_string() }
}

/// Pre-read eligibility: a layout must be open and the node must be a real
/// node with no unsaved captured changes.
pub fn check_eligibility(ls: Option<&LayoutState>, node_id: &str) -> Result<NodeKey, RereadResult> {
    let Some(ls) = ls else {
        return Err(failed(RereadFailure::NoLayout, "No layout is open."));
    };
    let key = match NodeKey::parse(node_id) {
        Ok(key) if key.is_live() => key,
        _ => return Err(failed(RereadFailure::NotEligible, "Only a real node can be re-read.")),
    };
    if ls.has_unsaved_capture(&key) {
        return Err(failed(
            RereadFailure::NotEligible,
            "This node has unsaved captured changes. Save or discard them first.",
        ));
    }
    Ok(key)
}

fn outcome_dto(key: &NodeKey, outcome: RereadOutcome) -> RereadOutcomeDto {
    RereadOutcomeDto {
        node_key: key.to_string(),
        values_read: outcome.values_read,
        cdi_changed: false,
        changes: outcome
            .changes
            .into_iter()
            .map(|c| GroupedChangeDto {
                element_path: c.path.split('/').map(str::to_string).collect(),
                path: c.path,
                space: c.space,
                offset: c.offset,
                old_value: c.old_value,
                new_value: c.new_value,
                group: "unmanaged".to_string(),
                hidden: false,
            })
            .collect(),
        added_paths: Vec::new(),
        removed_paths: Vec::new(),
        dispositions: Vec::new(),
        bowtie_effects: Vec::new(),
        bowtie_removals: Vec::new(),
        has_layout_changes: outcome.has_layout_changes,
    }
}

/// Post-read decision (read stage already finished): classify the buffer and,
/// for an unchanged complete read, record the new read time. A failed or
/// cancelled buffer, or one with changes, writes nothing.
pub fn apply_reread_read(
    ls: &mut LayoutState,
    key: &NodeKey,
    node_id: &str,
    cdi: &Cdi,
    buffer: &ReadBuffer,
    now: &str,
) -> RereadResult {
    match &buffer.outcome {
        ReadOutcome::Cancelled => return RereadResult::Cancelled,
        ReadOutcome::Failed { reason, message } => {
            let reason = match reason {
                ReadFailureReason::Timeout => RereadFailure::Timeout,
                ReadFailureReason::Offline => RereadFailure::Offline,
                ReadFailureReason::ReadError => RereadFailure::ReadError,
            };
            return failed(reason, message);
        }
        ReadOutcome::Complete => {}
    }

    // The fresh tree is only for comparison; it is not installed.
    let fresh_tree = bowties_core::node_tree::build_tree_from_values(node_id, cdi, &buffer.raw);
    let saved = ls.saved_node(key);
    let previous = match saved {
        Some(saved) => saved.snapshot.flattened_config_entries(),
        None => ls.config_tree(key).map(flatten_tree_leaves).unwrap_or_default(),
    };
    let is_saved = saved.is_some();
    let outcome = reconcile_reread(&previous, &flatten_tree_leaves(&fresh_tree));

    if outcome.has_layout_changes {
        return RereadResult::Complete {
            outcome: outcome_dto(key, outcome),
            staged: false,
            captured_at_persisted: false,
            node_snapshot: None,
        };
    }

    let mut persisted: Option<NodeSnapshot> = None;
    if is_saved {
        match bowties_core::layout::update_node_captured_at(ls.root(), &key.to_string(), now) {
            Ok(snapshot) => {
                ls.set_saved_captured_at(key, &snapshot.captured_at);
                persisted = Some(snapshot);
            }
            Err(e) => {
                return failed(
                    RereadFailure::ReadError,
                    &format!("Could not record the read time: {e}"),
                );
            }
        }
    }
    ls.set_captured_read_time(key, now);
    RereadResult::Complete {
        outcome: outcome_dto(key, outcome),
        staged: false,
        captured_at_persisted: persisted.is_some(),
        node_snapshot: persisted,
    }
}

/// Run a re-read of one node: eligibility, read stage with
/// `node-reread-progress`, then the post-read decision. Owns the sequencing;
/// the IPC command only validates and translates.
pub async fn run_reread(
    state: &tauri::State<'_, crate::state::AppState>,
    app_handle: &tauri::AppHandle,
    node_id: &str,
    read_id: String,
    timeout_ms: Option<u64>,
) -> RereadResult {
    use crate::commands::cdi::{
        build_read_plan, extract_all_elements_with_addresses, get_cdi_from_cache,
        get_node_display_name, has_cdi_available, read_config_stage,
    };
    use tauri::Emitter;

    let key = {
        let guard = state.layout_state.read().await;
        match check_eligibility(guard.as_ref(), node_id) {
            Ok(key) => key,
            Err(result) => return result,
        }
    };
    let Some(parsed_node_id) = key.as_node_id() else {
        return failed(RereadFailure::NotEligible, "Only a real node can be re-read.");
    };

    let Some(proxy) = state.node_registry.get(&parsed_node_id).await else {
        return failed(RereadFailure::Offline, "The node is not on the bus.");
    };
    let Ok(node) = proxy.get_snapshot().await else {
        return failed(RereadFailure::Offline, "The node is not on the bus.");
    };
    if !has_cdi_available(&node, app_handle).await {
        return failed(RereadFailure::CdiNotCached, "The node's CDI is not cached.");
    }
    let cdi = match get_cdi_from_cache(node_id, app_handle, state).await {
        Ok(cdi) => cdi,
        Err(e) => return failed(RereadFailure::CdiNotCached, &e),
    };
    let session = match state.peer_session(parsed_node_id).await {
        Ok(session) => session,
        Err(e) => return failed(RereadFailure::Offline, &e),
    };

    let token = match state.config_read_guard.try_acquire(read_id) {
        Ok(token) => token,
        Err(busy) => return failed(RereadFailure::Busy, &busy.to_string()),
    };

    let node_name = get_node_display_name(&node);
    let all_elements = extract_all_elements_with_addresses(&cdi);
    let total = all_elements.len();
    let plan = build_read_plan(&all_elements);
    let timeout = timeout_ms.unwrap_or(lcc_rs::constants::READ_MEMORY_TIMEOUT_MS);
    let buffer = read_config_stage(
        state.inner(),
        &session,
        &token,
        &node_name,
        node_id,
        &all_elements,
        plan,
        timeout,
        |elements_read, _failed, percentage, _status| {
            let _ = app_handle.emit(
                "node-reread-progress",
                RereadProgress {
                    node_id: node_id.to_string(),
                    elements_read,
                    total_elements: total,
                    percentage,
                },
            );
        },
    )
    .await;

    let mut guard = state.layout_state.write().await;
    let Some(ls) = guard.as_mut() else {
        return failed(RereadFailure::NoLayout, "No layout is open.");
    };
    apply_reread_read(ls, &key, node_id, &cdi, &buffer, &chrono::Utc::now().to_rfc3339())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashMap};
    use std::path::{Path, PathBuf};

    use bowties_core::layout::io::LayoutDirectoryReadData;
    use bowties_core::layout::manifest::LayoutManifest;
    use bowties_core::layout::node_snapshot::{
        insert_config_leaf, CaptureStatus, CdiReference, NodeSnapshot, NodeSnapshotLifecycle,
        SnapshotValueNode, SnipSnapshot,
    };
    use bowties_core::layout::{save_capture, LayoutDirectoryWriteData};

    const NODE: &str = "05.02.01.02.03.00";
    const OTHER: &str = "05.02.01.02.03.01";
    const CDI_XML: &str = r#"<cdi>
        <segment space="253" origin="0">
            <name>Config</name>
            <group>
                <name>Line</name>
                <eventid><name>Event</name></eventid>
            </group>
            <int size="1"><name>Mode</name></int>
        </segment>
    </cdi>"#;
    const THEN: &str = "2026-06-28T00:00:00Z";
    const NOW: &str = "2026-12-13T10:00:00Z";

    fn cdi() -> Cdi {
        lcc_rs::cdi::parser::parse_cdi(CDI_XML).unwrap()
    }

    fn key() -> NodeKey {
        NodeKey::parse(NODE).unwrap()
    }

    fn raw(mode: u8) -> HashMap<(u8, u32), Vec<u8>> {
        HashMap::from([((253u8, 0u32), vec![1, 2, 3, 4, 5, 6, 7, 8]), ((253u8, 8u32), vec![mode])])
    }

    fn buffer(outcome: ReadOutcome, mode: u8) -> ReadBuffer {
        ReadBuffer {
            raw: raw(mode),
            values: HashMap::new(),
            total_elements: 2,
            successful_elements: 2,
            failed_elements: 0,
            batch_stats: Vec::new(),
            outcome,
        }
    }

    fn snapshot(node: &str, mode: u8) -> NodeSnapshot {
        let nid = lcc_rs::NodeID::from_hex_string(node).unwrap();
        let tree = bowties_core::node_tree::build_tree_from_values(node, &cdi(), &raw(mode));
        let mut config: BTreeMap<String, SnapshotValueNode> = BTreeMap::new();
        for entry in flatten_tree_leaves(&tree) {
            insert_config_leaf(&mut config, &entry.path, entry.leaf);
        }
        NodeSnapshot {
            node_key: nid.to_canonical(),
            node_id: Some(nid),
            profile_stem: None,
            lifecycle: NodeSnapshotLifecycle::Persisted,
            captured_at: THEN.to_string(),
            capture_status: CaptureStatus::Complete,
            missing: Vec::new(),
            snip: SnipSnapshot {
                user_name: String::new(),
                user_description: String::new(),
                manufacturer_name: "Acme".into(),
                model_name: "Widget".into(),
            },
            cdi_ref: CdiReference {
                cache_key: "Acme_Widget".into(),
                version: "1.0".into(),
                fingerprint: "abc".into(),
            },
            config,
            producer_identified_events: Vec::new(),
        }
    }

    /// Writes a layout directory holding NODE (saved Mode=1) and OTHER, and a
    /// LayoutState over NODE. Returns (dir, state).
    fn saved_layout(name: &str) -> (PathBuf, LayoutState) {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = LayoutManifest::new("id".into(), "t".into(), "t".into());
        let snaps = vec![snapshot(NODE, 1), snapshot(OTHER, 1)];
        save_capture(
            &dir,
            &LayoutDirectoryWriteData {
                manifest: manifest.clone(),
                node_snapshots: snaps.clone(),
                bowties: Default::default(),
                pending_changes: Vec::new(),
                cdi_files: Vec::new(),
                channels: Default::default(),
                facilities: Default::default(),
            },
        )
        .unwrap();
        let tree = bowties_core::node_tree::build_tree_from_values(NODE, &cdi(), &raw(1));
        let ls = LayoutState::from_loaded(
            dir.clone(),
            LayoutDirectoryReadData {
                manifest,
                node_snapshots: vec![snaps[0].clone()],
                bowties: Default::default(),
                pending_changes: vec![],
                recovery_occurred: false,
                channels: Default::default(),
                facilities: Default::default(),
                load_warnings: vec![],
                panel_migration: None,
            },
            HashMap::new(),
            HashMap::from([(key(), tree)]),
        );
        (dir, ls)
    }

    fn files(dir: &Path) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    out.insert(
                        p.strip_prefix(dir).unwrap().display().to_string(),
                        std::fs::read_to_string(&p).unwrap_or_default(),
                    );
                }
            }
        }
        out
    }

    fn without_captured_at(text: &str) -> String {
        text.lines().filter(|l| !l.contains("capturedAt")).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn identical_complete_read_stamps_only_the_captured_at_line() {
        let (dir, mut ls) = saved_layout("bowties_s2b4_identical");
        let before = files(&dir);

        let result = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 1), NOW);

        match result {
            RereadResult::Complete { outcome, staged, captured_at_persisted, node_snapshot } => {
                assert!(!outcome.has_layout_changes);
                assert!(outcome.changes.is_empty());
                assert!(!staged);
                assert!(captured_at_persisted);
                let snap = node_snapshot.expect("persisted snapshot is returned");
                assert_eq!(snap.captured_at, NOW);
                let saved = &ls.saved_node(&key()).unwrap().snapshot;
                assert_eq!(snap.node_key, saved.node_key);
                assert_eq!(snap.config.len(), saved.config.len());
                assert_eq!(snap.snip.model_name, saved.snip.model_name);
                assert_eq!(snap.cdi_ref.fingerprint, saved.cdi_ref.fingerprint);
            }
            other => panic!("expected Complete, got {other:?}"),
        }
        let after = files(&dir);
        assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>());
        let mut differing = Vec::new();
        for (name, text) in &before {
            if text != &after[name] {
                differing.push(name.clone());
                assert_eq!(without_captured_at(text), without_captured_at(&after[name]));
            }
        }
        assert_eq!(differing.len(), 1, "only the re-read node's file changes: {differing:?}");
        assert!(differing[0].to_uppercase().contains("050201020300"), "{differing:?}");
        assert_eq!(ls.saved_node(&key()).unwrap().snapshot.captured_at, NOW);
        assert!(ls.captured_node(&key()).map_or(true, |c| c.tree.is_none()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unchanged_read_after_a_first_read_this_session_keeps_the_captured_time_in_step() {
        let (dir, mut ls) = saved_layout("bowties_s2b4_session");
        let tree = bowties_core::node_tree::build_tree_from_values(NODE, &cdi(), &raw(1));
        ls.install_read_tree(&key(), tree, "2026-07-01T00:00:00Z");

        let result = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 1), NOW);

        assert!(matches!(result, RereadResult::Complete { captured_at_persisted: true, .. }));
        assert_eq!(ls.captured_node(&key()).unwrap().captured_at.as_deref(), Some(NOW));
        assert!(!ls.has_unsaved_capture(&key()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn differing_complete_read_lists_the_change_and_applies_nothing() {
        let (dir, mut ls) = saved_layout("bowties_s2b4_differs");
        let before = files(&dir);

        let result = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 9), NOW);

        match result {
            RereadResult::Complete { outcome, staged, captured_at_persisted, node_snapshot } => {
                assert!(outcome.has_layout_changes);
                assert_eq!(outcome.changes.len(), 1);
                let change = &outcome.changes[0];
                assert_eq!(change.old_value.as_deref(), Some("1"));
                assert_eq!(change.new_value.as_deref(), Some("9"));
                assert_eq!(change.group, "unmanaged");
                assert_eq!(change.element_path, change.path.split('/').collect::<Vec<_>>());
                assert!(!staged && !captured_at_persisted && node_snapshot.is_none());
            }
            other => panic!("expected Complete, got {other:?}"),
        }
        assert_eq!(before, files(&dir));
        assert_eq!(ls.saved_node(&key()).unwrap().snapshot.captured_at, THEN);
        assert!(ls.captured_node(&key()).map_or(true, |c| c.tree.is_none() && c.captured_at.is_none()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_or_cancelled_read_changes_nothing_and_reports_its_reason() {
        let cases = [
            (ReadOutcome::Failed { reason: ReadFailureReason::Timeout, message: "t".into() }, Some(RereadFailure::Timeout)),
            (ReadOutcome::Failed { reason: ReadFailureReason::Offline, message: "o".into() }, Some(RereadFailure::Offline)),
            (ReadOutcome::Failed { reason: ReadFailureReason::ReadError, message: "r".into() }, Some(RereadFailure::ReadError)),
            (ReadOutcome::Cancelled, None),
        ];
        for (outcome, expected) in cases {
            let (dir, mut ls) = saved_layout("bowties_s2b4_failed");
            let before = files(&dir);

            let result = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(outcome, 9), NOW);

            match (expected, result) {
                (Some(reason), RereadResult::Failed { reason: got, .. }) => assert_eq!(got, reason),
                (None, RereadResult::Cancelled) => {}
                (_, other) => panic!("unexpected result {other:?}"),
            }
            assert_eq!(before, files(&dir));
            assert_eq!(ls.saved_node(&key()).unwrap().snapshot.captured_at, THEN);
            assert!(ls.captured_node(&key()).map_or(true, |c| c.tree.is_none() && c.captured_at.is_none()));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn unsaved_node_unchanged_read_updates_only_in_memory_state() {
        let (dir, mut ls) = saved_layout("bowties_s2b4_unsaved");
        let stranger = NodeKey::parse("05.02.01.02.03.07").unwrap();
        let before = files(&dir);

        let result = apply_reread_read(&mut ls, &stranger, "05.02.01.02.03.07", &cdi(), &buffer(ReadOutcome::Complete, 1), NOW);

        assert!(matches!(
            result,
            RereadResult::Complete { captured_at_persisted: false, node_snapshot: None, staged: false, .. }
        ));
        assert_eq!(before, files(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn eligibility_rejects_missing_layout_placeholder_and_unsaved_capture() {
        let err = check_eligibility(None, NODE).unwrap_err();
        assert!(matches!(err, RereadResult::Failed { reason: RereadFailure::NoLayout, .. }));

        let (dir, mut ls) = saved_layout("bowties_s2b4_elig");
        let placeholder = "placeholder:3f2c1a0e-5b7d-4c8e-9a1b-2d3e4f506172";
        let err = check_eligibility(Some(&ls), placeholder).unwrap_err();
        assert!(matches!(err, RereadResult::Failed { reason: RereadFailure::NotEligible, .. }));

        assert_eq!(check_eligibility(Some(&ls), NODE).unwrap(), key());

        let tree = bowties_core::node_tree::build_tree_from_values(NODE, &cdi(), &raw(9));
        ls.install_read_tree(&key(), tree, NOW);
        assert!(ls.has_unsaved_capture(&key()));
        let err = check_eligibility(Some(&ls), NODE).unwrap_err();
        assert!(matches!(err, RereadResult::Failed { reason: RereadFailure::NotEligible, .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn result_serializes_with_the_contract_shape() {
        let cancelled = serde_json::to_value(RereadResult::Cancelled).unwrap();
        assert_eq!(cancelled, serde_json::json!({ "kind": "cancelled" }));

        let failed = serde_json::to_value(failed(RereadFailure::CdiNotCached, "m")).unwrap();
        assert_eq!(failed, serde_json::json!({ "kind": "failed", "reason": "cdiNotCached", "message": "m" }));

        let (dir, mut ls) = saved_layout("bowties_s2b4_ser");
        let result = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 1), NOW);
        let v = serde_json::to_value(result).unwrap();
        assert_eq!(v["kind"], "complete");
        assert_eq!(v["staged"], false);
        assert_eq!(v["capturedAtPersisted"], true);
        assert_eq!(v["nodeSnapshot"]["capturedAt"], NOW);
        assert!(v.get("capturedAt").is_none());
        let o = &v["outcome"];
        assert_eq!(o["nodeKey"], key().to_string());
        assert!(o["valuesRead"].is_number());
        assert_eq!(o["cdiChanged"], false);
        for field in ["changes", "addedPaths", "removedPaths", "dispositions", "bowtieEffects", "bowtieRemovals"] {
            assert_eq!(o[field], serde_json::json!([]), "{field}");
        }
        assert_eq!(o["hasLayoutChanges"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
