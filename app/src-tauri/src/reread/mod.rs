//! Re-read workflow (Spec 022): read one saved node's configuration again,
//! compare it with the saved values, and decide what (if anything) changes.
//!
//! Owner of the rule "a failed or cancelled re-read changes nothing" and of
//! the post-read decision for an unchanged read. The read stage itself is
//! `commands::cdi::read_config_stage`; the IPC boundary is `commands::reread`.
//! A read that differs is staged into the captured layer (ADR-0015); nothing
//! is persisted until Save.

use bowties_core::layout::layout_values::{
    layout_values_from_snapshot, layout_values_from_tree, split_live_values, LiveValues,
};
use bowties_core::layout::node_snapshot::NodeSnapshot;
use bowties_core::layout::pending_changes::DispositionStatus;
use bowties_core::node_tree::{ConfigNode, NodeConfigTree};
use bowties_core::layout::state::LayoutState;
use bowties_core::signaling::compiler::FieldRole;
use bowties_core::node_key::NodeKey;
use bowties_core::node_registry::NodeRegistry;
use bowties_core::facility_check::CannotCheckReason;
use bowties_core::managed_fields::{
    check_expectations, derive_layout_mismatches, hidden_leaf_paths, layout_expectations, managed_field_summary,
    ExpectationOwner, ExpectationRule, LayoutCheck, Mismatch, MismatchKind, Resolution,
};
use bowties_core::signaling::PinClaimant;
use bowties_core::node_tree::ConnectorScalarValue;
use bowties_core::reread::{reconcile_reread, ChangeGroup, RereadOutcome};
use lcc_rs::cdi::Cdi;
use serde::Serialize;

use crate::config_read::{ProfileContext, ReadBuffer, ReadFailureReason, ReadOutcome};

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

/// Who requires a managed field's value (contract `OwnerDto`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum OwnerDto {
    Channel { channel_id: String, name: String, style: String },
    /// `part_id` names the facility part (ABS signalId, Panel entryId) that
    /// produced a mismatch and `role` the domain role of the field (for example
    /// "Red lamp · Stop"); both are absent on managed-field groups and changes.
    Facility {
        facility_id: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        part_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        role: Option<FieldRole>,
    },
}

impl From<&ExpectationOwner> for OwnerDto {
    fn from(owner: &ExpectationOwner) -> Self {
        match owner {
            ExpectationOwner::Channel { channel_id, name, style } => {
                OwnerDto::Channel { channel_id: channel_id.clone(), name: name.clone(), style: style.clone() }
            }
            ExpectationOwner::Facility { facility_id, name } => {
                OwnerDto::Facility { facility_id: facility_id.clone(), name: name.clone(), part_id: None, role: None }
            }
        }
    }
}

/// One changed field in the outcome DTO, grouped against the node's managed
/// fields (`group`, `hidden`, `owner`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupedChangeDto {
    pub path: String,
    pub space: Option<u8>,
    pub offset: Option<String>,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
    pub group: ChangeGroup,
    pub hidden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<OwnerDto>,
    pub element_path: Vec<String>,
    pub tree_path: Vec<String>,
}

/// How the re-read classified one waiting Pending Change row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DispositionDto {
    pub change_id: String,
    pub status: DispositionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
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
    pub dispositions: Vec<DispositionDto>,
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

/// Tree paths (the `seg:N/elem:N` segments the config UI focuses by) of every
/// leaf in `tree`, keyed by memory space and address.
fn leaf_tree_paths(tree: &NodeConfigTree) -> std::collections::HashMap<(u8, u32), Vec<String>> {
    fn walk(nodes: &[ConfigNode], out: &mut std::collections::HashMap<(u8, u32), Vec<String>>) {
        for node in nodes {
            match node {
                ConfigNode::Leaf(l) => {
                    out.insert((l.space, l.address), l.path.clone());
                }
                ConfigNode::Group(g) => walk(&g.children, out),
            }
        }
    }
    let mut out = std::collections::HashMap::new();
    for segment in &tree.segments {
        walk(&segment.children, &mut out);
    }
    out
}

/// One managed-field mismatch (contract `MismatchDto`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MismatchDto {
    pub node_key: String,
    pub path: String,
    pub space: u8,
    pub offset: String,
    pub element_path: Option<Vec<String>>,
    pub kind: &'static str,
    pub effective_value: Option<String>,
    pub rule: RuleDto,
    pub owner: OwnerDto,
    pub restore_value: Option<String>,
    pub resolutions: Vec<&'static str>,
    pub explanations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RuleDto {
    Fixed { value: String },
    Restricted { allowed: Vec<String> },
    NotIn { denied: Vec<String> },
}

fn scalar_string(value: &ConnectorScalarValue) -> String {
    match value {
        ConnectorScalarValue::String(s) => s.clone(),
        ConnectorScalarValue::Integer(n) => n.to_string(),
    }
}

fn scalars(values: &[ConnectorScalarValue]) -> Vec<String> {
    values.iter().map(scalar_string).collect()
}

fn mismatch_dto(
    m: &Mismatch,
    tree_paths: &std::collections::HashMap<(u8, u32), Vec<String>>,
) -> MismatchDto {
    let e = &m.expectation;
    let (kind, effective_value, element_path) = match &m.kind {
        MismatchKind::ValueBreaksRule { effective_value } => (
            "valueBreaksRule",
            Some(effective_value.clone()),
            tree_paths.get(&(e.space, e.offset)).cloned(),
        ),
        MismatchKind::FieldMissing => ("fieldMissing", None, None),
    };
    MismatchDto {
        node_key: e.node_key.clone(),
        path: e.path.clone(),
        space: e.space,
        offset: format!("0x{:08X}", e.offset),
        element_path,
        kind,
        effective_value,
        rule: match &e.rule {
            ExpectationRule::Fixed(v) => RuleDto::Fixed { value: scalar_string(v) },
            ExpectationRule::Restricted { allowed } => RuleDto::Restricted { allowed: scalars(allowed) },
            ExpectationRule::NotIn { denied } => RuleDto::NotIn { denied: scalars(denied) },
        },
        owner: match OwnerDto::from(&e.owner) {
            OwnerDto::Facility { facility_id, name, .. } => {
                OwnerDto::Facility { facility_id, name, part_id: e.part_id.clone(), role: e.role.clone() }
            }
            owner => owner,
        },
        restore_value: e.restore_value.as_ref().map(scalar_string),
        resolutions: m
            .resolutions
            .iter()
            .map(|r| match r {
                Resolution::Restore => "restore",
                Resolution::ChangeSetup => "changeSetup",
                Resolution::Leave => "leave",
            })
            .collect(),
        explanations: e.explanations.clone(),
    }
}

/// A facility the check could not compile (contract `UncheckedFacilityDto`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UncheckedFacilityDto {
    pub facility_id: String,
    pub name: String,
    pub node_keys: Vec<String>,
    pub reason: CannotCheckReason,
    pub detail: String,
    /// The signal the reason is about, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part_id: Option<String>,
    /// The lamp (`red` / `green`) the reason is about, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp: Option<bowties_core::signaling::compiler::SignalLamp>,
}

/// A panel lamp whose pin another owner also selects (contract `PinClashDto`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinClashDto {
    pub facility_id: String,
    pub entry_id: String,
    pub node_key: String,
    pub pin: u32,
    pub claimant: PinClaimant,
}

/// Result of `get_layout_mismatches` (contract `LayoutCheckDto`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutCheckDto {
    pub mismatches: Vec<MismatchDto>,
    pub unchecked: Vec<UncheckedFacilityDto>,
    pub pin_clashes: Vec<PinClashDto>,
    /// Each ABS signal channel's lamp pins on its board, keyed by channel id.
    pub signal_board_pins: std::collections::BTreeMap<String, bowties_core::facility_check::SignalBoardPins>,
}

/// Map a derived layout check to its DTO; `ls` supplies each mismatch's tree path.
pub fn layout_check_dto_from(check: &LayoutCheck, ls: &LayoutState) -> LayoutCheckDto {
    LayoutCheckDto {
        mismatches: check
            .mismatches
            .iter()
            .map(|m| {
                let tree_paths = NodeKey::parse(&m.expectation.node_key)
                    .ok()
                    .and_then(|key| ls.effective_config_tree(&key).map(|t| leaf_tree_paths(&t)))
                    .unwrap_or_default();
                mismatch_dto(m, &tree_paths)
            })
            .collect(),
        unchecked: check
            .unchecked
            .iter()
            .map(|u| UncheckedFacilityDto {
                facility_id: u.facility_id.clone(),
                name: u.name.clone(),
                node_keys: u.node_keys.clone(),
                reason: u.reason,
                detail: u.detail.clone(),
                part_id: u.part.as_ref().map(|p| p.part_id.clone()),
                lamp: u.part.as_ref().map(|p| p.lamp),
            })
            .collect(),
        pin_clashes: check
            .pin_clashes
            .iter()
            .map(|c| PinClashDto {
                facility_id: c.facility_id.clone(),
                entry_id: c.entry_id.clone(),
                node_key: c.node_key.clone(),
                pin: c.pin,
                claimant: c.claimant.clone(),
            })
            .collect(),
        signal_board_pins: check.signal_board_pins.iter().map(|(id, pins)| (id.clone(), *pins)).collect(),
    }
}

/// The check for the open layout; empty when none is open.
pub fn layout_check_dto(ls: Option<&LayoutState>) -> LayoutCheckDto {
    match ls {
        Some(ls) => layout_check_dto_from(&derive_layout_mismatches(ls), ls),
        None => LayoutCheckDto {
            mismatches: Vec::new(),
            unchecked: Vec::new(),
            pin_clashes: Vec::new(),
            signal_board_pins: Default::default(),
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManagedFieldDto {
    pub path: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OwnerFieldsDto {
    pub owner: OwnerDto,
    pub fields: Vec<ManagedFieldDto>,
}

/// Contract `ManagedFieldSummaryDto`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManagedFieldSummaryDto {
    pub owners: Vec<OwnerFieldsDto>,
}

/// The node's managed fields grouped by owner; empty without a layout or for
/// a node key that does not parse.
pub fn managed_fields_dto(ls: Option<&LayoutState>, node_key: &str) -> ManagedFieldSummaryDto {
    let (Some(ls), Ok(key)) = (ls, NodeKey::parse(node_key)) else {
        return ManagedFieldSummaryDto { owners: Vec::new() };
    };
    ManagedFieldSummaryDto {
        owners: managed_field_summary(ls, &key)
            .groups
            .iter()
            .map(|g| OwnerFieldsDto {
                owner: OwnerDto::from(&g.owner),
                fields: g
                    .fields
                    .iter()
                    .map(|f| ManagedFieldDto { path: f.path.clone(), label: f.label.clone() })
                    .collect(),
            })
            .collect(),
    }
}

fn outcome_dto(key: &NodeKey, outcome: RereadOutcome, fresh_tree: &NodeConfigTree) -> RereadOutcomeDto {
    let tree_paths = leaf_tree_paths(fresh_tree);
    RereadOutcomeDto {
        node_key: key.to_string(),
        values_read: outcome.values_read,
        cdi_changed: false,
        changes: outcome
            .changes
            .into_iter()
            .map(|c| {
                let address = c
                    .offset
                    .as_deref()
                    .and_then(|o| u32::from_str_radix(o.trim_start_matches("0x"), 16).ok());
                let tree_path = match (c.space, address) {
                    (Some(space), Some(address)) => tree_paths.get(&(space, address)).cloned().unwrap_or_default(),
                    _ => Vec::new(),
                };
                GroupedChangeDto {
                    element_path: c.path.split('/').map(str::to_string).collect(),
                    path: c.path,
                    space: c.space,
                    offset: c.offset,
                    old_value: c.old_value,
                    new_value: c.new_value,
                    group: c.group,
                    hidden: c.hidden,
                    owner: c.owner.as_ref().map(OwnerDto::from),
                    tree_path,
                }
            })
            .collect(),
        added_paths: Vec::new(),
        removed_paths: Vec::new(),
        dispositions: outcome
            .dispositions
            .into_iter()
            .map(|d| DispositionDto { change_id: d.change_id, status: d.status, reason: d.reason })
            .collect(),
        bowtie_effects: Vec::new(),
        bowtie_removals: Vec::new(),
        has_layout_changes: outcome.has_layout_changes,
    }
}

/// Post-read decision (read stage already finished): classify the buffer and,
/// for an unchanged complete read, record the new read time. A failed or
/// cancelled buffer writes nothing; a read with changes stages the annotated
/// fresh tree and its dispositions into the captured layer (not persisted).
/// Only layout values are compared (spec 023, S5/D3).
///
/// A complete read also returns the values of excluded fields, staged or not.
pub fn apply_reread_read(
    ls: &mut LayoutState,
    key: &NodeKey,
    node_id: &str,
    cdi: &Cdi,
    buffer: &ReadBuffer,
    profile_ctx: Option<ProfileContext<'_>>,
    now: &str,
) -> (RereadResult, Option<LiveValues>) {
    match &buffer.outcome {
        ReadOutcome::Cancelled => return (RereadResult::Cancelled, None),
        ReadOutcome::Failed { reason, message } => {
            let reason = match reason {
                ReadFailureReason::Timeout => RereadFailure::Timeout,
                ReadFailureReason::Offline => RereadFailure::Offline,
                ReadFailureReason::ReadError => RereadFailure::ReadError,
            };
            return (failed(reason, message), None);
        }
        ReadOutcome::Complete => {}
    }

    // Annotated before comparing: the profile says which fields are excluded.
    let mut fresh_tree = crate::config_read::build_annotated_tree(node_id, cdi, &buffer.raw, profile_ctx);
    let saved = ls.saved_node(key);
    let previous = match saved {
        Some(saved) => layout_values_from_snapshot(&saved.snapshot, &fresh_tree),
        None => ls.config_tree(key).map(layout_values_from_tree).unwrap_or_default(),
    };
    let is_saved = saved.is_some();
    let node_pending: Vec<_> = ls
        .pending_changes()
        .iter()
        .filter(|c| c.node_key.as_deref().and_then(|k| NodeKey::parse(k).ok()).as_ref() == Some(key))
        .cloned()
        .collect();
    // The CDI is unchanged in a re-read, so expectations from the current
    // layout hold for the fresh tree.
    let expectations = layout_expectations(ls).for_node(key).to_vec();
    let hidden_paths = hidden_leaf_paths(ls, key);
    let mismatches = check_expectations(&expectations, &fresh_tree);
    let outcome = reconcile_reread(
        &previous,
        &layout_values_from_tree(&fresh_tree),
        &node_pending,
        &expectations,
        &mismatches,
        &hidden_paths,
    );

    if outcome.has_layout_changes {
        let mut dto = outcome_dto(key, outcome.clone(), &fresh_tree);
        let live = ls.install_reread(key, fresh_tree, now, outcome.dispositions);
        dto.values_read += live.len();
        let result = RereadResult::Complete {
            outcome: dto,
            staged: true,
            captured_at_persisted: false,
            node_snapshot: None,
        };
        return (result, Some(live));
    }

    let mut persisted: Option<NodeSnapshot> = None;
    if is_saved {
        match bowties_core::layout::update_node_captured_at(ls.root(), &key.to_string(), now) {
            Ok(snapshot) => {
                ls.set_saved_captured_at(key, &snapshot.captured_at);
                persisted = Some(snapshot);
            }
            Err(e) => {
                let result = failed(
                    RereadFailure::ReadError,
                    &format!("Could not record the read time: {e}"),
                );
                return (result, None);
            }
        }
    }
    ls.set_captured_read_time(key, now);
    let live = split_live_values(&mut fresh_tree);
    let mut dto = outcome_dto(key, outcome, &fresh_tree);
    dto.values_read += live.len();
    let result = RereadResult::Complete {
        outcome: dto,
        staged: false,
        captured_at_persisted: persisted.is_some(),
        node_snapshot: persisted,
    };
    (result, Some(live))
}

/// Hand a re-read's live values to the board. True when the editor must reload
/// the board's tree: a change was staged, or there are new live values.
pub async fn deliver_reread(
    registry: &NodeRegistry,
    key: &NodeKey,
    result: &RereadResult,
    live: Option<LiveValues>,
) -> bool {
    let new_values = match live {
        Some(live) => crate::live_values::store_live_values(registry, key, live).await,
        None => false,
    };
    new_values || matches!(result, RereadResult::Complete { staged: true, .. })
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

    // Profile inputs are resolved before taking the layout write lock.
    let profile_inputs = crate::commands::cdi::load_profile_inputs(&cdi, node_id, app_handle, state.inner()).await;

    let (result, live) = {
        let mut guard = state.layout_write().await;
        let Some(ls) = guard.as_mut() else {
            return failed(RereadFailure::NoLayout, "No layout is open.");
        };
        let ctx = profile_inputs
            .as_ref()
            .map(|(profile, selections, shared)| (profile, selections, shared.as_ref()));
        apply_reread_read(ls, &key, node_id, &cdi, &buffer, ctx, &chrono::Utc::now().to_rfc3339())
    };
    // Outside the lock: hand over the live values, then have the cards reload.
    if deliver_reread(&state.node_registry, &key, &result, live).await {
        crate::live_values::emit_board_tree_updated(app_handle, state.inner(), &key).await;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashMap};
    use std::path::{Path, PathBuf};
    use bowties_core::layout::capture::flatten_tree_leaves;
    use bowties_core::memory_image::MemoryImage;
    use bowties_core::signaling::compiler::{SignalAspect, SignalLamp};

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

    fn raw(mode: u8) -> MemoryImage {
        let mut image = MemoryImage::default();
        image.insert(253, 0, &[1, 2, 3, 4, 5, 6, 7, 8]);
        image.insert(253, 8, &[mode]);
        image
    }

    fn buffer(outcome: ReadOutcome, mode: u8) -> ReadBuffer {
        ReadBuffer {
            raw: raw(mode),
            total_elements: 2,
            successful_elements: 2,
            failed_elements: 0,
            batch_stats: Vec::new(),
            outcome,
        }
    }

    fn snapshot(node: &str, mode: u8) -> NodeSnapshot {
        snapshot_of(node, &bowties_core::node_tree::build_tree_from_values(node, &cdi(), &raw(mode)))
    }

    fn snapshot_of(node: &str, tree: &bowties_core::node_tree::NodeConfigTree) -> NodeSnapshot {
        let nid = lcc_rs::NodeID::from_hex_string(node).unwrap();
        let mut config: BTreeMap<String, SnapshotValueNode> = BTreeMap::new();
        for entry in flatten_tree_leaves(tree) {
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

        let (result, _) = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 1), None, NOW);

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
        let _ = ls.install_read_tree(&key(), tree, "2026-07-01T00:00:00Z");

        let (result, _) = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 1), None, NOW);

        assert!(matches!(result, RereadResult::Complete { captured_at_persisted: true, .. }));
        assert_eq!(ls.captured_node(&key()).unwrap().captured_at.as_deref(), Some(NOW));
        assert!(!ls.has_unsaved_capture(&key()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn leaf_value(ls: &LayoutState, key: &NodeKey, address: u32) -> Option<String> {
        let offset = format!("0x{address:08X}");
        flatten_tree_leaves(ls.config_tree(key)?)
            .into_iter()
            .find(|e| e.leaf.offset.as_deref() == Some(offset.as_str()))
            .map(|e| e.leaf.value)
    }

    #[test]
    fn differing_complete_read_stages_the_fresh_tree_without_touching_the_saved_layer() {
        let (dir, mut ls) = saved_layout("bowties_s4b1_differs");
        let before = files(&dir);

        let (result, _) = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 9), None, NOW);

        match result {
            RereadResult::Complete { outcome, staged, captured_at_persisted, node_snapshot } => {
                assert!(outcome.has_layout_changes);
                assert_eq!(outcome.changes.len(), 1);
                let change = &outcome.changes[0];
                assert_eq!(change.old_value.as_deref(), Some("1"));
                assert_eq!(change.new_value.as_deref(), Some("9"));
                assert_eq!(change.group, ChangeGroup::Unmanaged);
                assert!(!change.hidden && change.owner.is_none());
                assert_eq!(change.element_path, change.path.split('/').collect::<Vec<_>>());
                assert!(!change.tree_path.is_empty());
                assert!(staged && !captured_at_persisted && node_snapshot.is_none());
                let tree = ls.config_tree(&key()).unwrap();
                let mode_path = tree.segments[0]
                    .children
                    .iter()
                    .find_map(|n| match n {
                        bowties_core::node_tree::ConfigNode::Leaf(l) if l.address == 8 => Some(l.path.clone()),
                        _ => None,
                    })
                    .unwrap();
                assert_eq!(change.tree_path, mode_path);
            }
            other => panic!("expected Complete, got {other:?}"),
        }
        assert_eq!(before, files(&dir));
        assert_eq!(ls.saved_node(&key()).unwrap().snapshot.captured_at, THEN);
        assert!(ls.has_unsaved_capture(&key()));
        assert_eq!(ls.captured_node(&key()).unwrap().captured_at.as_deref(), Some(NOW));
        assert_eq!(leaf_value(&ls, &key(), 8).as_deref(), Some("9"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn staged_read_holds_dispositions_and_reports_them_in_the_dto() {
        use bowties_core::layout::pending_changes::{PendingChange, PendingChangeKind, PendingChangeStatus};
        let (dir, mut ls) = saved_layout("bowties_s4b1_dispositions");
        ls.set_pending_changes(vec![PendingChange {
            change_id: "c1".into(),
            kind: PendingChangeKind::Config,
            node_key: Some(key().to_string()),
            space: Some(253),
            offset: Some("0x00000008".into()),
            baseline_value: "1".into(),
            planned_value: "9".into(),
            status: PendingChangeStatus::Pending,
            error: None,
            updated_at: THEN.into(),
            origin: None,
        }]);

        let (result, _) = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 9), None, NOW);

        let RereadResult::Complete { outcome, staged, .. } = result else { panic!("expected Complete") };
        assert!(staged);
        assert_eq!(ls.captured_node(&key()).unwrap().dispositions.len(), 1);
        let v = serde_json::to_value(&outcome).unwrap();
        assert_eq!(
            v["dispositions"],
            serde_json::json!([{ "changeId": "c1", "status": "alreadyApplied" }])
        );
        assert!(v["changes"][0]["treePath"].is_array());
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

            let (result, _) = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(outcome, 9), None, NOW);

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
        let tree = bowties_core::node_tree::build_tree_from_values("05.02.01.02.03.07", &cdi(), &raw(1));
        let _ = ls.install_read_tree(&stranger, tree, THEN);
        let before = files(&dir);

        let (result, _) = apply_reread_read(&mut ls, &stranger, "05.02.01.02.03.07", &cdi(), &buffer(ReadOutcome::Complete, 1), None, NOW);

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
        let _ = ls.install_read_tree(&key(), tree, NOW);
        assert!(ls.has_unsaved_capture(&key()));
        let err = check_eligibility(Some(&ls), NODE).unwrap_err();
        assert!(matches!(err, RereadResult::Failed { reason: RereadFailure::NotEligible, .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A node on a mock bus that serves `memory` (space 0xFD, from address 0)
    /// in replies of at most `max_reply` bytes, read through the real read
    /// stage.
    async fn read_from_fake_node(cdi: &Cdi, memory: Vec<u8>, max_reply: usize) -> ReadBuffer {
        use lcc_rs::protocol::{AddressSpace, GridConnectFrame, MemoryConfigCmd, MTI};
        use lcc_rs::transport::mock::MockTransport;
        const OUR_ALIAS: u16 = 0x825;
        const NODE_ALIAS: u16 = 0x3AE;

        let transport = MockTransport::new();
        let mut bus = transport.clone();
        let responder = tokio::spawn(async move {
            let mut seen = 0;
            loop {
                let sent = bus.get_sent_frames();
                for text in &sent[seen..] {
                    let frame = GridConnectFrame::parse(text).unwrap();
                    let is_request = matches!(
                        MTI::from_datagram_header(frame.header),
                        Ok((MTI::DatagramOnly, _, _))
                    ) && frame.data.starts_with(&[0x20, 0x41]);
                    if is_request {
                        let address = u32::from_be_bytes(frame.data[2..6].try_into().unwrap());
                        let from = address as usize;
                        let to = from + usize::from(frame.data[6]).min(max_reply);
                        let reply = MemoryConfigCmd::build_read_reply_success(
                            AddressSpace::Configuration,
                            address,
                            &memory[from..to.min(memory.len())],
                        );
                        for f in GridConnectFrame::create_datagram_frames(NODE_ALIAS, OUR_ALIAS, reply)
                            .unwrap()
                        {
                            bus.add_receive_frame(f.to_string());
                        }
                    }
                }
                seen = sent.len();
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        });

        let mut actor = lcc_rs::TransportActor::new(Box::new(transport));
        let session = lcc_rs::PeerSession::spawn(
            lcc_rs::NodeID::from_hex_string(NODE).unwrap(),
            NODE_ALIAS,
            OUR_ALIAS,
            actor.handle(),
        );
        let elements = crate::commands::cdi::extract_all_elements_with_addresses(cdi);
        let token = crate::config_read_guard::ConfigReadGuard::new()
            .try_acquire("test".to_string())
            .unwrap();
        let buffer = crate::commands::cdi::read_config_stage(
            &crate::state::AppState::new(),
            &session,
            &token,
            "Fake",
            &elements,
            crate::commands::cdi::build_read_plan(&elements),
            2000,
            |_, _, _, _| {},
        )
        .await;
        responder.abort();
        actor.shutdown().await;
        buffer
    }

    /// A 256-byte string followed by a one-byte int, so the string takes four reads.
    fn long_string_cdi() -> Cdi {
        lcc_rs::cdi::parser::parse_cdi(
            r#"<cdi><segment space="253" origin="0"><name>C</name>
                <string size="256"><name>Conditionals</name></string>
                <int size="1"><name>Mode</name></int>
            </segment></cdi>"#,
        )
        .unwrap()
    }

    /// The bytes of `long_string_cdi` holding `text`, with Mode = 7.
    fn long_string_memory(text: &str) -> Vec<u8> {
        let mut memory = text.as_bytes().to_vec();
        memory.resize(256, 0);
        memory.push(7);
        memory
    }

    fn loaded_layout(
        dir: &str,
        node_snapshots: Vec<NodeSnapshot>,
        trees: HashMap<NodeKey, bowties_core::node_tree::NodeConfigTree>,
    ) -> LayoutState {
        LayoutState::from_loaded(
            std::env::temp_dir().join(dir),
            LayoutDirectoryReadData {
                manifest: LayoutManifest::new("id".into(), "t".into(), "t".into()),
                node_snapshots,
                bowties: Default::default(),
                pending_changes: vec![],
                recovery_occurred: false,
                channels: Default::default(),
                facilities: Default::default(),
                load_warnings: vec![],
                panel_migration: None,
            },
            HashMap::new(),
            trees,
        )
    }

    /// Commit `buffer` as the first read into a layout that lacks the node.
    fn after_first_read(dir: &str, cdi: &Cdi, buffer: &ReadBuffer) -> LayoutState {
        let mut ls = loaded_layout(dir, vec![], HashMap::new());
        assert!(crate::config_read::commit_first_read(
            &mut ls, &key(), NODE, cdi, buffer, None, NOW
        )
        .is_some());
        ls
    }

    /// Re-read `buffer` over a layout saved with `saved` bytes, and require the
    /// one staged change of the string from `old` to `new`.
    fn reread_repairs_string(dir: &str, cdi: &Cdi, saved: &[u8], buffer: &ReadBuffer, old: &str, new: &str) {
        let mut saved_memory = MemoryImage::default();
        saved_memory.insert(253, 0, saved);
        let saved_tree = bowties_core::node_tree::build_tree_from_values(NODE, cdi, &saved_memory);
        let mut ls = loaded_layout(
            dir,
            vec![snapshot_of(NODE, &saved_tree)],
            HashMap::from([(key(), saved_tree)]),
        );

        let (result, _) = apply_reread_read(&mut ls, &key(), NODE, cdi, buffer, None, NOW);

        let RereadResult::Complete { outcome, staged: true, .. } = result else {
            panic!("expected a staged re-read, got {result:?}")
        };
        assert_eq!(outcome.changes.len(), 1);
        assert_eq!(outcome.changes[0].old_value.as_deref(), Some(old));
        assert_eq!(outcome.changes[0].new_value.as_deref(), Some(new));
        assert_eq!(leaf_value(&ls, &key(), 0).as_deref(), Some(new));
    }

    #[tokio::test]
    async fn a_string_longer_than_one_reply_is_complete_after_first_read_and_reread() {
        let cdi = long_string_cdi();
        let full = "0123456789".repeat(15);
        let memory = long_string_memory(&full);

        // The fake node also answers short of the 64 bytes asked for.
        for max_reply in [64, 40] {
            let buffer = read_from_fake_node(&cdi, memory.clone(), max_reply).await;
            assert_eq!(buffer.outcome, ReadOutcome::Complete);

            let first = after_first_read("bowties_long_string_first", &cdi, &buffer);
            assert_eq!(leaf_value(&first, &key(), 0).as_ref(), Some(&full));
            assert_eq!(leaf_value(&first, &key(), 256).as_deref(), Some("7"));

            // A layout saved with only the first 64 characters is repaired.
            let saved = long_string_memory(&full[..64]);
            reread_repairs_string("bowties_long_string_reread", &cdi, &saved, &buffer, &full[..64], &full);
        }
    }

    #[tokio::test]
    async fn non_ascii_text_split_across_reads_is_correct_after_first_read_and_reread() {
        let cdi = long_string_cdi();
        // "\u{fc}" is two bytes, at offsets 63 and 64: one in each of the first two reads.
        let text = format!("{}\u{fc} Gleis", "a".repeat(63));
        let memory = long_string_memory(&text);
        assert_eq!(&memory[63..65], [0xC3, 0xBC]);

        let buffer = read_from_fake_node(&cdi, memory, 64).await;
        assert_eq!(buffer.outcome, ReadOutcome::Complete);

        let first = after_first_read("bowties_non_ascii_first", &cdi, &buffer);
        assert_eq!(leaf_value(&first, &key(), 0).as_ref(), Some(&text));

        // A layout saved with each UTF-8 byte taken as one character is repaired.
        let garbled = text.replace('\u{fc}', "\u{c3}\u{bc}");
        let saved = long_string_memory(&garbled);
        reread_repairs_string("bowties_non_ascii_reread", &cdi, &saved, &buffer, &garbled, &text);
    }

    #[tokio::test]
    async fn every_readable_element_type_counts_as_read_successfully() {
        let cdi = lcc_rs::cdi::parser::parse_cdi(
            r#"<cdi><segment space="253" origin="0"><name>C</name>
                <int size="1"><name>Mode</name></int>
                <int size="8"><name>Count</name></int>
                <string size="100"><name>Label</name></string>
                <eventid><name>Event</name></eventid>
                <float size="2"><name>Half</name></float>
                <float size="4"><name>Single</name></float>
                <action size="4"><name>Reset</name></action>
                <float size="8"><name>Double</name></float>
                <int size="2"><name>Trailing</name></int>
            </segment></cdi>"#,
        )
        .unwrap();

        // Exactly the CDI's extent: a read past it comes back short.
        let mut memory = vec![7];
        memory.extend_from_slice(&11u64.to_be_bytes());
        memory.extend_from_slice(b"Label");
        memory.resize(109, 0);
        memory.extend_from_slice(&[0x05, 0x02, 0x01, 0x02, 0x03, 0x00, 0x00, 0x01]);
        memory.extend_from_slice(&0x3E00u16.to_be_bytes()); // Half 1.5
        memory.extend_from_slice(&2.5f32.to_be_bytes());
        memory.extend_from_slice(&[0xAA; 4]); // the action
        memory.extend_from_slice(&(-3.25f64).to_be_bytes());
        memory.extend_from_slice(&513u16.to_be_bytes());
        assert_eq!(memory.len(), 137);

        let buffer = read_from_fake_node(&cdi, memory, 64).await;

        assert_eq!(buffer.outcome, ReadOutcome::Complete);
        assert_eq!(buffer.total_elements, 8);
        assert_eq!(buffer.successful_elements, 8);
        assert_eq!(buffer.failed_elements, 0);

        let ls = after_first_read("bowties_every_element_type", &cdi, &buffer);
        assert_eq!(leaf_value(&ls, &key(), 117).as_deref(), Some("1.5"), "Half");
        assert_eq!(leaf_value(&ls, &key(), 119).as_deref(), Some("2.5"), "Single");
        assert_eq!(leaf_value(&ls, &key(), 127).as_deref(), Some("-3.25"), "Double");
        assert_eq!(leaf_value(&ls, &key(), 135).as_deref(), Some("513"), "Trailing");
    }

    #[test]
    fn result_serializes_with_the_contract_shape() {
        let cancelled = serde_json::to_value(RereadResult::Cancelled).unwrap();
        assert_eq!(cancelled, serde_json::json!({ "kind": "cancelled" }));

        let failed = serde_json::to_value(failed(RereadFailure::CdiNotCached, "m")).unwrap();
        assert_eq!(failed, serde_json::json!({ "kind": "failed", "reason": "cdiNotCached", "message": "m" }));

        let (dir, mut ls) = saved_layout("bowties_s2b4_ser");
        let (result, _) = apply_reread_read(&mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 1), None, NOW);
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

    fn bad_mode_mismatch() -> Mismatch {
        use bowties_core::managed_fields::Expectation;
        Mismatch {
            expectation: Expectation {
                node_key: NODE.to_string(),
                path: "Config/Mode".to_string(),
                space: 253,
                offset: 8,
                rule: ExpectationRule::Fixed(ConnectorScalarValue::Integer(1)),
                owner: ExpectationOwner::Channel {
                    channel_id: "ch1".into(),
                    name: "Signal".into(),
                    style: "bod4".into(),
                },
                part_id: None,
                role: None,
                restore_value: Some(ConnectorScalarValue::Integer(1)),
                explanations: vec!["because".into()],
            },
            kind: MismatchKind::ValueBreaksRule { effective_value: "9".into() },
            resolutions: [Resolution::Restore, Resolution::ChangeSetup, Resolution::Leave].into(),
        }
    }

    #[test]
    fn mismatch_maps_to_the_contract_dto() {
        let (dir, ls) = saved_layout("bowties_s6b4_dto");
        let tree = ls.config_tree(&key()).unwrap();
        let dto = mismatch_dto(&bad_mode_mismatch(), &leaf_tree_paths(tree));
        let v = serde_json::to_value(&dto).unwrap();
        assert_eq!(v["nodeKey"], NODE);
        assert_eq!(v["path"], "Config/Mode");
        assert_eq!(v["space"], 253);
        assert_eq!(v["offset"], "0x00000008");
        assert!(v["elementPath"].as_array().is_some_and(|a| !a.is_empty()));
        assert_eq!(v["kind"], "valueBreaksRule");
        assert_eq!(v["effectiveValue"], "9");
        assert_eq!(v["rule"], serde_json::json!({ "kind": "fixed", "value": "1" }));
        assert_eq!(
            v["owner"],
            serde_json::json!({ "kind": "channel", "channelId": "ch1", "name": "Signal", "style": "bod4" })
        );
        assert_eq!(v["restoreValue"], "1");
        assert_eq!(v["resolutions"], serde_json::json!(["restore", "changeSetup", "leave"]));
        assert_eq!(v["explanations"], serde_json::json!(["because"]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_facility_mismatch_owner_carries_the_producing_part() {
        let mut mismatch = bad_mode_mismatch();
        mismatch.expectation.owner = ExpectationOwner::Facility { facility_id: "f1".into(), name: "Main".into() };
        mismatch.expectation.part_id = Some("sig-a".into());
        let v = serde_json::to_value(mismatch_dto(&mismatch, &Default::default())).unwrap();
        assert_eq!(
            v["owner"],
            serde_json::json!({ "kind": "facility", "facilityId": "f1", "name": "Main", "partId": "sig-a" })
        );
        mismatch.expectation.part_id = None;
        let v = serde_json::to_value(mismatch_dto(&mismatch, &Default::default())).unwrap();
        assert!(v["owner"].get("partId").is_none());
    }

    #[test]
    fn a_facility_mismatch_owner_carries_the_field_role() {
        let mut mismatch = bad_mode_mismatch();
        mismatch.expectation.owner = ExpectationOwner::Facility { facility_id: "f1".into(), name: "Main".into() };
        mismatch.expectation.role =
            Some(FieldRole::SignalLamp { lamp: SignalLamp::Red, lamp_index: 1, aspect: SignalAspect::Stop });
        let v = serde_json::to_value(mismatch_dto(&mismatch, &Default::default())).unwrap();
        assert_eq!(
            v["owner"],
            serde_json::json!({
                "kind": "facility", "facilityId": "f1", "name": "Main",
                "role": { "kind": "signalLamp", "lamp": "red", "lampIndex": 1, "aspect": "stop" }
            })
        );
        mismatch.expectation.role = None;
        let v = serde_json::to_value(mismatch_dto(&mismatch, &Default::default())).unwrap();
        assert!(v["owner"].get("role").is_none());
    }

    #[test]
    fn no_layout_yields_no_mismatches_or_managed_fields() {
        assert!(layout_check_dto(None).mismatches.is_empty());
        assert!(managed_fields_dto(None, NODE).owners.is_empty());
        let (dir, ls) = saved_layout("bowties_s6b4_none");
        assert!(layout_check_dto(Some(&ls)).mismatches.is_empty());
        assert!(managed_fields_dto(Some(&ls), NODE).owners.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_ships_each_signal_channels_board_pins_camel_case_with_only_settled_lamps() {
        use bowties_core::facility_check::SignalBoardPins;
        use bowties_core::managed_fields::LayoutCheck;
        let (dir, ls) = saved_layout("bowties_s8e_pins");
        let mut check = LayoutCheck::default();
        check.signal_board_pins.insert("ch-sig-a".into(), SignalBoardPins { red: Some(8), green: None });

        let v = serde_json::to_value(layout_check_dto_from(&check, &ls)).unwrap();

        assert_eq!(v["signalBoardPins"], serde_json::json!({ "ch-sig-a": { "red": 8 } }));
        assert_eq!(serde_json::to_value(layout_check_dto(None)).unwrap()["signalBoardPins"], serde_json::json!({}));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_maps_facility_mismatches_unchecked_facilities_and_pin_clashes() {
        use bowties_core::facility_check::{CannotCheckReason, PinClash};
        use bowties_core::managed_fields::{LayoutCheck, UncheckedFacility};
        use bowties_core::signaling::{compiler::SignalLamp, OutputFacility, PinClaimant};
        let (dir, ls) = saved_layout("bowties_s8b7a_check");
        let mut drifted = bad_mode_mismatch();
        drifted.expectation.owner = ExpectationOwner::Facility { facility_id: "f1".into(), name: "Main Line".into() };
        let clash = |claimant| PinClash { facility_id: "p1".into(), entry_id: "e1".into(), node_key: NODE.into(), pin: 4, claimant };
        let check = LayoutCheck {
            mismatches: vec![drifted],
            unchecked: vec![UncheckedFacility {
                facility_id: "f2".into(),
                name: "Yard".into(),
                node_keys: vec![NODE.into()],
                reason: CannotCheckReason::SignalLampMixed,
                detail: "mixed".into(),
                part: Some(bowties_core::facility_check::UncheckedPart { part_id: "sig-1".into(), lamp: SignalLamp::Red }),
            }],
            pin_clashes: vec![
                clash(PinClaimant::Mast {
                    mast: 2,
                    facility: Some(OutputFacility { facility_id: "f1".into(), name: "Main Line".into() }),
                    part_id: Some("sig-1".into()),
                    lamp: Some(SignalLamp::Red),
                }),
                clash(PinClaimant::Mast { mast: 3, facility: None, part_id: None, lamp: None }),
                clash(PinClaimant::DirectLamp {
                    row: 5,
                    facility: Some(OutputFacility { facility_id: "f3".into(), name: "Other".into() }),
                    part_id: Some("e9".into()),
                    description: None,
                }),
                clash(PinClaimant::DirectLamp { row: 7, facility: None, part_id: None, description: Some("Depot".into()) }),
            ],
            ..Default::default()
        };

        let v = serde_json::to_value(layout_check_dto_from(&check, &ls)).unwrap();

        assert_eq!(v["mismatches"].as_array().unwrap().len(), 1);
        assert_eq!(v["mismatches"][0]["owner"], serde_json::json!({ "kind": "facility", "facilityId": "f1", "name": "Main Line" }));
        assert_eq!(
            v["unchecked"],
            serde_json::json!([{ "facilityId": "f2", "name": "Yard", "nodeKeys": [NODE], "reason": "signalLampMixed", "detail": "mixed", "partId": "sig-1", "lamp": "red" }])
        );
        let claimants: Vec<_> = v["pinClashes"].as_array().unwrap().iter().map(|c| c["claimant"].clone()).collect();
        assert_eq!(
            claimants,
            vec![
                serde_json::json!({
                    "kind": "mast", "mast": 2, "facility": { "facilityId": "f1", "name": "Main Line" },
                    "partId": "sig-1", "lamp": "red"
                }),
                serde_json::json!({ "kind": "mast", "mast": 3 }),
                serde_json::json!({
                    "kind": "directLamp", "row": 5, "facility": { "facilityId": "f3", "name": "Other" }, "partId": "e9"
                }),
                serde_json::json!({ "kind": "directLamp", "row": 7, "description": "Depot" }),
            ]
        );
        assert_eq!(
            v["pinClashes"][0],
            serde_json::json!({ "facilityId": "p1", "entryId": "e1", "nodeKey": NODE, "pin": 4, "claimant": claimants[0] })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mismatch_change_dto_carries_group_and_owner() {
        let (dir, ls) = saved_layout("bowties_s6b4_change");
        let outcome = RereadOutcome {
            values_read: 1,
            changes: vec![bowties_core::reread::FieldChange {
                path: "Config/Mode".into(),
                space: Some(253),
                offset: Some("0x00000008".into()),
                old_value: Some("1".into()),
                new_value: Some("9".into()),
                group: ChangeGroup::Mismatch,
                hidden: false,
                owner: Some(bad_mode_mismatch().expectation.owner),
            }],
            dispositions: Vec::new(),
            has_layout_changes: true,
        };
        let dto = outcome_dto(&key(), outcome, ls.config_tree(&key()).unwrap());
        let v = serde_json::to_value(&dto).unwrap();
        assert_eq!(v["changes"][0]["group"], "mismatch");
        assert_eq!(v["changes"][0]["owner"]["kind"], "channel");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── Fields excluded from the layout (Spec 023 S5) ──────────────────────

    const STATUS_CDI_XML: &str = r#"<cdi>
        <segment space="253" origin="0">
            <name>Config</name>
            <int size="1"><name>Mode</name></int>
            <int size="1"><name>Link</name></int>
        </segment>
        <segment space="249" origin="0">
            <name>Status</name>
            <int size="1"><name>Volts</name></int>
        </segment>
    </cdi>"#;

    fn status_cdi() -> Cdi {
        lcc_rs::cdi::parser::parse_cdi(STATUS_CDI_XML).unwrap()
    }

    /// `Status` is excluded from the layout; `Config/Link` is only read-only.
    fn status_profile() -> crate::profile::StructureProfile {
        serde_json::from_value(serde_json::json!({
            "schemaVersion": "1.0",
            "nodeType": { "manufacturer": "Acme", "model": "Widget" },
            "fieldAccess": [
                { "fieldPath": "Status", "readOnly": true, "excludedFromLayout": true },
                { "fieldPath": "Config/Link", "readOnly": true }
            ]
        }))
        .unwrap()
    }

    fn status_image(mode: u8, link: u8, volts: u8) -> MemoryImage {
        let mut image = MemoryImage::default();
        image.insert(253, 0, &[mode, link]);
        image.insert(249, 0, &[volts]);
        image
    }

    fn status_buffer(outcome: ReadOutcome, image: MemoryImage) -> ReadBuffer {
        ReadBuffer { raw: image, total_elements: 3, successful_elements: 3, ..buffer(outcome, 0) }
    }

    /// A saved layout whose snapshot, as an older version wrote it, holds Mode=1,
    /// Link=2 and the Status value Volts=14.
    fn status_layout(name: &str) -> (PathBuf, LayoutState) {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = LayoutManifest::new("id".into(), "t".into(), "t".into());
        let old = bowties_core::node_tree::build_tree_from_values(NODE, &status_cdi(), &status_image(1, 2, 14));
        let snap = snapshot_of(NODE, &old);
        save_capture(
            &dir,
            &LayoutDirectoryWriteData {
                manifest: manifest.clone(),
                node_snapshots: vec![snap.clone()],
                bowties: Default::default(),
                pending_changes: Vec::new(),
                cdi_files: Vec::new(),
                channels: Default::default(),
                facilities: Default::default(),
            },
        )
        .unwrap();
        let profile = status_profile();
        let selections = BTreeMap::new();
        let tree = crate::config_read::build_annotated_tree(
            NODE, &status_cdi(), &status_image(1, 2, 14), Some((&profile, &selections, None)),
        );
        let ls = LayoutState::from_loaded(
            dir.clone(),
            LayoutDirectoryReadData {
                manifest,
                node_snapshots: vec![snap],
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

    fn reread_status(
        ls: &mut LayoutState,
        buffer: &ReadBuffer,
    ) -> (RereadResult, Option<LiveValues>) {
        let profile = status_profile();
        let selections = BTreeMap::new();
        apply_reread_read(
            ls, &key(), NODE, &status_cdi(), buffer, Some((&profile, &selections, None)), NOW,
        )
    }

    fn live_volts(live: Option<LiveValues>) -> Option<i64> {
        let profile = status_profile();
        let selections = BTreeMap::new();
        let mut tree = crate::config_read::build_annotated_tree(
            NODE, &status_cdi(), &MemoryImage::default(), Some((&profile, &selections, None)),
        );
        bowties_core::layout::layout_values::overlay_live_values(&mut tree, &live?);
        flatten_tree_leaves(&tree)
            .into_iter()
            .find(|e| e.path.join("/") == "Status/Volts")
            .map(|e| e.leaf.value.parse().unwrap())
    }

    #[test]
    fn a_reread_where_only_excluded_fields_differ_stages_nothing() {
        let (dir, mut ls) = status_layout("bowties_s5b3_status_only");

        let (result, live) = reread_status(&mut ls, &status_buffer(ReadOutcome::Complete, status_image(1, 2, 15)));

        assert_eq!(live_volts(live), Some(15));
        let RereadResult::Complete { outcome, staged, captured_at_persisted, .. } = result else {
            panic!("expected Complete, got {result:?}")
        };
        assert!(outcome.changes.is_empty(), "{:?}", outcome.changes);
        assert!(!outcome.has_layout_changes && !staged && captured_at_persisted);
        assert_eq!(outcome.values_read, 3);
        assert!(!ls.has_unsaved_capture(&key()));
        assert_eq!(ls.saved_node(&key()).unwrap().snapshot.captured_at, NOW);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reread_with_a_changed_setting_lists_only_the_setting() {
        let (dir, mut ls) = status_layout("bowties_s5b3_setting");

        let (result, live) = reread_status(&mut ls, &status_buffer(ReadOutcome::Complete, status_image(9, 2, 15)));

        let RereadResult::Complete { outcome, staged: true, .. } = result else {
            panic!("expected a staged re-read, got {result:?}")
        };
        let paths: Vec<_> = outcome.changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, vec!["Config/Mode"]);
        assert_eq!(outcome.values_read, 3);
        assert_eq!(live_volts(live), Some(15));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_or_cancelled_reread_yields_no_live_values() {
        for outcome in [
            ReadOutcome::Failed { reason: ReadFailureReason::Timeout, message: "t".into() },
            ReadOutcome::Cancelled,
        ] {
            let (dir, mut ls) = status_layout("bowties_s5b3_failed");
            let (_, live) = reread_status(&mut ls, &status_buffer(outcome, status_image(1, 2, 15)));
            assert!(live.is_none());
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_read_only_field_that_is_not_excluded_stays_part_of_the_layout() {
        let (dir, mut ls) = status_layout("bowties_s5b3_read_only");
        let link = |tree: &bowties_core::node_tree::NodeConfigTree| {
            layout_values_from_tree(tree)
                .entries()
                .iter()
                .find(|e| e.path.join("/") == "Config/Link")
                .map(|e| e.leaf.value.clone())
        };
        let from_saved = ls.effective_config_tree(&key()).unwrap().into_owned();
        assert_eq!(link(&from_saved).as_deref(), Some("2"));

        let (result, _) = reread_status(&mut ls, &status_buffer(ReadOutcome::Complete, status_image(1, 3, 14)));

        let RereadResult::Complete { outcome, staged: true, .. } = result else {
            panic!("expected a staged re-read, got {result:?}")
        };
        let paths: Vec<_> = outcome.changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, vec!["Config/Link"]);
        assert_eq!(link(ls.config_tree(&key()).unwrap()).as_deref(), Some("3"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- delivering a re-read's live values (spec 023, S5-T1) ----

    async fn served_volts(ls: &LayoutState, registry: &NodeRegistry) -> Option<i64> {
        let layout_tree = ls.config_tree(&key()).unwrap().clone();
        let proxy = registry.get_by_node_key(&key()).await;
        let served = crate::live_values::with_live_values(layout_tree, proxy.as_ref()).await;
        flatten_tree_leaves(&served)
            .into_iter()
            .find(|e| e.path.join("/") == "Status/Volts")
            .map(|e| e.leaf.value.parse().unwrap())
    }

    #[tokio::test]
    async fn a_status_only_reread_leaves_nothing_to_save_and_serves_the_new_values() {
        let (dir, mut ls) = status_layout("bowties_s5b4_status_only");
        let registry = NodeRegistry::new();
        registry.insert(key(), crate::live_values::tests::live_proxy()).await;

        let (result, live) = reread_status(&mut ls, &status_buffer(ReadOutcome::Complete, status_image(1, 2, 15)));
        let reload = deliver_reread(&registry, &key(), &result, live).await;

        assert!(reload, "nothing staged, but the editor has new values to show");
        assert!(matches!(result, RereadResult::Complete { staged: false, .. }), "{result:?}");
        assert!(!ls.has_unsaved_capture(&key()));
        assert_eq!(served_volts(&ls, &registry).await, Some(15));
        assert!(layout_values_from_tree(ls.config_tree(&key()).unwrap())
            .entries()
            .iter()
            .all(|e| e.path[0] != "Status"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_reread_of_a_board_that_went_away_or_failed_delivers_nothing() {
        let (dir, mut ls) = status_layout("bowties_s5b4_gone");
        let registry = NodeRegistry::new();
        registry.insert(key(), crate::live_values::tests::live_proxy()).await;

        let (result, live) = reread_status(&mut ls, &status_buffer(ReadOutcome::Cancelled, status_image(1, 2, 15)));
        assert!(!deliver_reread(&registry, &key(), &result, live).await);
        assert_eq!(served_volts(&ls, &registry).await, None);

        // Disconnected during the read: the values are dropped.
        let (result, live) = reread_status(&mut ls, &status_buffer(ReadOutcome::Complete, status_image(1, 2, 15)));
        registry.remove(&key().as_node_id().unwrap()).await;
        assert!(!deliver_reread(&registry, &key(), &result, live).await);
        assert_eq!(served_volts(&ls, &registry).await, None);

        // A staged change still reloads the editor.
        let (result, live) = reread_status(&mut ls, &status_buffer(ReadOutcome::Complete, status_image(9, 2, 15)));
        assert!(deliver_reread(&registry, &key(), &result, live).await);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
