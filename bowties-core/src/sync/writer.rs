//! The single configuration writer, behind a [`MemoryPort`]: classifies
//! Pending Change rows against the bus, applies chosen rows, writes the rows a
//! Save recorded, and writes a compared board's differences.
//!
//! Extracted from `app/src-tauri/src/commands/sync_panel.rs` so the decision
//! logic (which rows are already applied, clean, conflicting or missing; which
//! rows a write clears; which leaf and baseline updates follow) is testable
//! without a bus or Tauri. The Tauri commands adapt the live connection to the
//! port, call this module, and own disk persistence and event emission.

use std::collections::{HashMap, HashSet};

use lcc_rs::cdi::Cdi;

use crate::field_codec;
use crate::layout::node_snapshot::NodeSnapshot;
use crate::memory_image::MemoryImage;
use crate::layout::pending_changes::{PendingChange, PendingChangeKind, PendingChangeStatus};
use crate::node_tree::{ConfigValue, LeafType};

use crate::board_compare::FieldDifference;

use super::classifier::{
    build_sync_row, classify_sync_row, ApplySyncFailure, ApplySyncResult, SyncClassification,
    SyncRow, SyncSession,
};
use super::field_meta::{
    fallback_field_label, field_meta_to_leaf, find_field_meta_in_cdi, find_snapshot_field_label,
    parse_offset, raw_bytes_to_value_string, resolve_snapshot_node_name, string_to_config_value,
    FieldMeta,
};
use super::read_plan::{plan_reads, ReadItem};

/// Timeout for each targeted read and each write in the Sync Panel.
pub const SYNC_MEMORY_TIMEOUT_MS: u64 = 3000;

/// Why a node key could not be resolved to a node on the bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusNodeError {
    /// The key does not parse as a node key.
    InvalidNodeKey,
    /// No real (non-placeholder) node with this key is known on the bus.
    NotOnBus,
}

/// Saved snapshot and parsed CDI for a node in the active layout.
#[derive(Debug, Clone)]
pub struct LayoutNodeResources {
    pub snapshot: NodeSnapshot,
    pub cdi: Cdi,
}

/// Why a board did not take a write, with the message to show for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteFailure {
    /// The board refused because the address is read-only.
    ReadOnly { message: String },
    /// The board refused for another permanent reason.
    Refused { message: String },
    /// The write did not get through, or may succeed if sent again.
    Other { message: String },
}

impl From<lcc_rs::PeerError> for WriteFailure {
    fn from(error: lcc_rs::PeerError) -> Self {
        let message = error.to_string();
        if error.is_read_only_refusal() {
            Self::ReadOnly { message }
        } else if error.is_permanent_refusal() {
            Self::Refused { message }
        } else {
            Self::Other { message }
        }
    }
}

/// Boundary to the live network and the layout files. The app adapts its peer
/// sessions, node registry and layout directory to this.
#[allow(async_fn_in_trait)]
pub trait MemoryPort {
    /// Load the saved snapshot and CDI for `node_key` from the active layout.
    fn load_layout_resources(&self, node_key: &str) -> Result<LayoutNodeResources, String>;

    /// Confirm `node_key` is a node currently on the bus.
    async fn resolve_bus_node(&self, node_key: &str) -> Result<(), BusNodeError>;

    /// Confirm a peer session is available for the node.
    async fn peer_session_ready(&self, node_key: &str) -> Result<(), String>;

    async fn read_memory(
        &self,
        node_key: &str,
        space: u8,
        address: u32,
        size: u8,
        timeout_ms: u64,
    ) -> Result<Vec<u8>, String>;

    async fn write_memory(
        &self,
        node_key: &str,
        space: u8,
        address: u32,
        data: Vec<u8>,
        timeout_ms: u64,
    ) -> Result<(), WriteFailure>;
}

/// Result of classifying the pending rows against the bus.
#[derive(Debug, Clone)]
pub struct SessionOutcome {
    pub session: SyncSession,
    /// Rows whose bus value already equals the planned value; the caller
    /// removes them from the pending rows and persists.
    pub already_applied_ids: HashSet<String>,
    /// Leaf commits for the already-applied rows: the board holds the planned
    /// value, so the tree shows it (same shape a write produces).
    pub leaf_updates: Vec<LeafUpdate>,
    /// Snapshot baselines for the already-applied rows, as a write would move them.
    pub baseline_updates: Vec<BaselineUpdate>,
}

fn sync_row(
    change: &PendingChange,
    node_name: Option<String>,
    field_label: Option<String>,
    bus_value: Option<String>,
    error: Option<String>,
) -> SyncRow {
    build_sync_row(
        &change.change_id,
        change.node_key.as_deref(),
        node_name,
        field_label,
        &change.baseline_value,
        &change.planned_value,
        bus_value,
        error,
    )
}

/// Read one whole field from the bus, continuing after short replies. Fails
/// rather than return part of the field.
async fn read_field<P: MemoryPort>(
    port: &P,
    node_key: &str,
    space: u8,
    address: u32,
    length: u32,
) -> Result<Vec<u8>, String> {
    let mut image = MemoryImage::default();
    for read in plan_reads(&[ReadItem { space, address, length, key: () }]) {
        let mut done = 0;
        while done < read.length {
            let at = read.address + done;
            let wanted = read.length - done;
            // `plan_reads` caps every read at 64 bytes, so this fits in a u8.
            let data = port
                .read_memory(node_key, space, at, wanted as u8, SYNC_MEMORY_TIMEOUT_MS)
                .await?;
            if data.is_empty() {
                return Err(format!("empty reply at address {:#010x}", at));
            }
            let taken = data.len().min(wanted as usize);
            image.insert(space, at, &data[..taken]);
            done += taken as u32;
        }
    }
    image
        .read(space, address, length)
        .ok_or_else(|| format!("incomplete read at address {:#010x}", address))
}

/// Read each pending row's field from the bus and classify it.
pub async fn classify_session<P: MemoryPort>(
    port: &P,
    changes: &[PendingChange],
) -> SessionOutcome {
    let mut conflict_rows = Vec::new();
    let mut clean_rows = Vec::new();
    let mut already_applied_count: usize = 0;
    let mut already_applied_ids = HashSet::new();
    let mut leaf_updates = Vec::new();
    let mut baseline_updates = Vec::new();
    let mut node_missing_rows = Vec::new();

    // Cache snapshot + parsed CDI per node to avoid reloading for each change.
    let mut resources_cache: HashMap<String, LayoutNodeResources> = HashMap::new();

    for change in changes.iter().filter(|c| c.status.is_waiting()) {
        // Only config changes go through bus comparison; bowtie metadata
        // changes are always clean (they don't live on the bus).
        if change.kind != PendingChangeKind::Config {
            clean_rows.push(sync_row(change, None, None, None, None));
            continue;
        }

        let node_key = match &change.node_key {
            Some(key) => key.clone(),
            None => {
                node_missing_rows.push(sync_row(
                    change,
                    None,
                    fallback_field_label(change.space, change.offset.as_deref()),
                    None,
                    Some("No node ID".to_string()),
                ));
                continue;
            }
        };

        if !resources_cache.contains_key(&node_key) {
            if let Ok(resources) = port.load_layout_resources(&node_key) {
                resources_cache.insert(node_key.clone(), resources);
            }
        }
        let resources = resources_cache.get(&node_key);
        let node_name = resources
            .map(|res| resolve_snapshot_node_name(&res.snapshot, &node_key))
            .or_else(|| Some(node_key.clone()));
        let field_label = if let (Some(space), Some(offset)) = (change.space, change.offset.as_deref()) {
            resources
                .and_then(|res| {
                    find_snapshot_field_label(&res.snapshot, space, offset).or_else(|| {
                        parse_offset(offset).and_then(|address| {
                            find_field_meta_in_cdi(&res.cdi, space, address).map(|meta| meta.field_label)
                        })
                    })
                })
                .or_else(|| fallback_field_label(change.space, change.offset.as_deref()))
        } else {
            fallback_field_label(change.space, change.offset.as_deref())
        };

        // Synthesized (placeholder) nodes are not on the bus — treat as missing.
        if port.resolve_bus_node(&node_key).await.is_err() {
            node_missing_rows.push(sync_row(change, node_name, field_label, None, None));
            continue;
        }

        let Some((space, address)) = change_address(change) else {
            node_missing_rows.push(sync_row(
                change,
                node_name,
                field_label,
                None,
                Some(NO_ADDRESS.to_string()),
            ));
            continue;
        };

        let cdi = match resources {
            Some(resources) => &resources.cdi,
            None => {
                node_missing_rows.push(sync_row(
                    change,
                    node_name,
                    field_label,
                    None,
                    Some("CDI unavailable for sync row".to_string()),
                ));
                continue;
            }
        };

        // Find the field metadata (type, size) from CDI
        let meta = match find_field_meta_in_cdi(cdi, space, address) {
            Some(m) => m,
            None => {
                node_missing_rows.push(sync_row(
                    change,
                    node_name,
                    field_label,
                    None,
                    Some(format!(
                        "Field not found in CDI at space={} address={:#010x}",
                        space, address
                    )),
                ));
                continue;
            }
        };

        // Targeted read: fetch only this field from the live bus.
        let raw = match read_field(port, &node_key, space, address, meta.size).await {
            Ok(data) => data,
            Err(e) => {
                node_missing_rows.push(sync_row(
                    change,
                    node_name,
                    field_label,
                    None,
                    Some(format!("Read failed: {}", e)),
                ));
                continue;
            }
        };

        let bus_value = match raw_bytes_to_value_string(&meta, &raw) {
            Some(v) => v,
            None => {
                node_missing_rows.push(sync_row(
                    change,
                    node_name,
                    field_label,
                    None,
                    Some("Cannot parse bus value".to_string()),
                ));
                continue;
            }
        };

        match classify_sync_row(&bus_value, &change.baseline_value, &change.planned_value) {
            SyncClassification::AlreadyApplied => {
                already_applied_count += 1;
                already_applied_ids.insert(change.change_id.clone());
                if let Some(value) = planned_config_value(&meta, space, address, &change.planned_value) {
                    leaf_updates.push(LeafUpdate::Commit {
                        node_key: node_key.clone(),
                        space,
                        address,
                        value,
                    });
                    baseline_updates.extend(change.offset.as_ref().map(|offset| BaselineUpdate {
                        node_key: node_key.clone(),
                        space,
                        offset: offset.clone(),
                        planned_value: change.planned_value.clone(),
                    }));
                }
            }
            SyncClassification::Clean => {
                clean_rows.push(sync_row(
                    change,
                    node_name,
                    Some(field_label.unwrap_or_else(|| meta.field_label.clone())),
                    Some(bus_value),
                    None,
                ));
            }
            SyncClassification::Conflict => {
                conflict_rows.push(sync_row(
                    change,
                    node_name,
                    Some(field_label.unwrap_or_else(|| meta.field_label.clone())),
                    Some(bus_value),
                    None,
                ));
            }
        }
    }

    SessionOutcome {
        session: SyncSession {
            conflict_rows,
            clean_rows,
            already_applied_count,
            node_missing_rows,
        },
        already_applied_ids,
        leaf_updates,
        baseline_updates,
    }
}

/// A change to the in-memory config tree that follows an apply.
#[derive(Debug, Clone, PartialEq)]
pub enum LeafUpdate {
    /// The board took the value: commit it to the tree leaf.
    Commit { node_key: String, space: u8, address: u32, value: ConfigValue },
    /// The board refused the write as read-only: mark the leaf read-only.
    MarkReadOnly { node_key: String, space: u8, address: u32 },
}

/// A saved-snapshot baseline to move to the value just written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaselineUpdate {
    pub node_key: String,
    pub space: u8,
    pub offset: String,
    pub planned_value: String,
}

/// Result of applying chosen rows, with the follow-up updates as data. The
/// caller removes the cleared rows, applies the updates, persists, and sends
/// Update Complete to `nodes_written`.
#[derive(Debug, Clone)]
pub struct ApplyOutcome {
    pub result: ApplySyncResult,
    pub nodes_written: HashSet<String>,
    pub leaf_updates: Vec<LeafUpdate>,
    pub baseline_updates: Vec<BaselineUpdate>,
}

impl ApplyOutcome {
    /// Rows to remove from the pending rows: applied and read-only-cleared.
    pub fn cleared_ids(&self) -> HashSet<String> {
        self.result
            .applied
            .iter()
            .chain(self.result.read_only_cleared.iter())
            .cloned()
            .collect()
    }
}

/// Node keys whose config tree a set of leaf updates changes, each once, in
/// first-seen order. The caller tells the frontend to reload these trees.
pub fn changed_node_keys(updates: &[LeafUpdate]) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for update in updates {
        let (LeafUpdate::Commit { node_key, .. } | LeafUpdate::MarkReadOnly { node_key, .. }) = update;
        if !keys.contains(node_key) {
            keys.push(node_key.clone());
        }
    }
    keys
}

/// One field to write, with everything needed to send its value.
struct ResolvedField<'a> {
    node_key: &'a str,
    space: u8,
    address: u32,
    element_type: LeafType,
    size: u32,
    value: &'a str,
}

/// Why [`write_field`] did not write.
enum FieldWriteError {
    /// Nothing was sent: the board cannot be reached or the value does not convert.
    NotSent(String),
    Failed(WriteFailure),
}

const NO_ADDRESS: &str = "Change has no memory space or address";

/// Where a Config row's field is, or `None` when the row does not say.
fn change_address(change: &PendingChange) -> Option<(u8, u32)> {
    Some((change.space?, parse_offset(change.offset.as_deref()?)?))
}

/// Confirm the node is on the bus with a peer session. Synthesized
/// (placeholder) nodes cannot be written to the bus.
async fn check_reachable<P: MemoryPort>(port: &P, node_key: &str) -> Result<(), String> {
    if let Err(e) = port.resolve_bus_node(node_key).await {
        return Err(match e {
            BusNodeError::NotOnBus => format!("Node not found on bus: {}", node_key),
            BusNodeError::InvalidNodeKey => format!("Invalid node key: {}", node_key),
        });
    }
    port.peer_session_ready(node_key).await
}

/// Find a Config row's field definition in the layout CDI.
fn find_change_field<'a, P: MemoryPort>(
    port: &P,
    change: &'a PendingChange,
    node_key: &'a str,
    cdi_cache: &mut HashMap<String, Cdi>,
) -> Result<ResolvedField<'a>, String> {
    let (space, address) = change_address(change).ok_or_else(|| NO_ADDRESS.to_string())?;

    if !cdi_cache.contains_key(node_key) {
        let res = port
            .load_layout_resources(node_key)
            .map_err(|e| format!("CDI unavailable: {}", e))?;
        cdi_cache.insert(node_key.to_string(), res.cdi);
    }

    let meta = find_field_meta_in_cdi(&cdi_cache[node_key], space, address).ok_or_else(|| {
        format!("Field not found in CDI at space={} address={:#010x}", space, address)
    })?;

    Ok(ResolvedField {
        node_key,
        space,
        address,
        element_type: meta.leaf_type,
        size: meta.size,
        value: &change.planned_value,
    })
}

/// Resolve a Config row for Save and Sync to Bus. A board that cannot be
/// reached is reported ahead of a field that cannot be resolved.
async fn resolve_change<'a, P: MemoryPort>(
    port: &P,
    change: &'a PendingChange,
    cdi_cache: &mut HashMap<String, Cdi>,
) -> Result<ResolvedField<'a>, String> {
    let node_key = change
        .node_key
        .as_deref()
        .ok_or_else(|| "No node ID on change".to_string())?;
    match find_change_field(port, change, node_key, cdi_cache) {
        Ok(field) => Ok(field),
        Err(reason) => {
            check_reachable(port, node_key).await?;
            Err(reason)
        }
    }
}

/// The one step that writes a configuration field: check the board can be
/// reached, convert the value, encode it and send it. Returns the value written.
async fn write_field<P: MemoryPort>(
    port: &P,
    field: &ResolvedField<'_>,
) -> Result<ConfigValue, FieldWriteError> {
    check_reachable(port, field.node_key)
        .await
        .map_err(FieldWriteError::NotSent)?;
    let meta = FieldMeta {
        leaf_type: field.element_type,
        size: field.size,
        field_label: String::new(),
    };
    let value = planned_config_value(&meta, field.space, field.address, field.value).ok_or_else(|| {
        FieldWriteError::NotSent(format!(
            "Cannot convert planned value '{}' to bytes for leaf type {:?}",
            field.value, field.element_type
        ))
    })?;
    port.write_memory(
        field.node_key,
        field.space,
        field.address,
        field_codec::encode(&value, field.size),
        SYNC_MEMORY_TIMEOUT_MS,
    )
    .await
    .map_err(FieldWriteError::Failed)?;
    Ok(value)
}

/// The planned value as the typed config value its field holds, or `None` when
/// it does not convert.
fn planned_config_value(
    meta: &FieldMeta,
    space: u8,
    address: u32,
    planned_value: &str,
) -> Option<ConfigValue> {
    let leaf = field_meta_to_leaf(meta, space, address);
    string_to_config_value(planned_value, &leaf)
}

fn baseline_update_for(change: &PendingChange, field: &ResolvedField) -> Option<BaselineUpdate> {
    change.offset.as_ref().map(|offset| BaselineUpdate {
        node_key: field.node_key.to_string(),
        space: field.space,
        offset: offset.clone(),
        planned_value: change.planned_value.clone(),
    })
}

fn commit_update(field: &ResolvedField, value: ConfigValue) -> LeafUpdate {
    LeafUpdate::Commit {
        node_key: field.node_key.to_string(),
        space: field.space,
        address: field.address,
        value,
    }
}

fn mark_read_only_update(field: &ResolvedField) -> LeafUpdate {
    LeafUpdate::MarkReadOnly {
        node_key: field.node_key.to_string(),
        space: field.space,
        address: field.address,
    }
}

/// Write the chosen rows to the bus. `skip_ids` are only echoed; their rows stay pending.
pub async fn apply_changes<P: MemoryPort>(
    port: &P,
    changes: &[PendingChange],
    apply_ids: &[String],
    skip_ids: &[String],
) -> ApplyOutcome {
    let mut applied = Vec::new();
    let skipped: Vec<String> = skip_ids.to_vec();
    let mut failed = Vec::new();
    let mut read_only_cleared = Vec::new();
    let mut nodes_written = HashSet::new();
    let mut leaf_updates = Vec::new();
    let mut baseline_updates = Vec::new();

    // Cache parsed CDIs per node to avoid re-parsing for each change.
    let mut cdi_cache: HashMap<String, Cdi> = HashMap::new();

    macro_rules! fail {
        ($id:expr, $reason:expr) => {{
            failed.push(ApplySyncFailure { change_id: $id.clone(), reason: $reason });
            continue;
        }};
    }

    for change_id in apply_ids {
        let change = match changes.iter().find(|c| &c.change_id == change_id) {
            Some(c) => c,
            None => fail!(change_id, "Change not found in cache".to_string()),
        };

        // Non-config changes (bowtie metadata) don't require bus writes
        if change.kind != PendingChangeKind::Config {
            applied.push(change_id.clone());
            continue;
        }

        let field = match resolve_change(port, change, &mut cdi_cache).await {
            Ok(field) => field,
            Err(reason) => fail!(change_id, reason),
        };

        match write_field(port, &field).await {
            Ok(value) => {
                applied.push(change_id.clone());
                nodes_written.insert(field.node_key.to_string());
                baseline_updates.extend(baseline_update_for(change, &field));
                leaf_updates.push(commit_update(&field, value));
            }
            // FR-017b: a read-only field is cleared and marked, not failed.
            Err(FieldWriteError::Failed(WriteFailure::ReadOnly { .. })) => {
                read_only_cleared.push(change_id.clone());
                leaf_updates.push(mark_read_only_update(&field));
            }
            Err(
                FieldWriteError::NotSent(reason)
                | FieldWriteError::Failed(
                    WriteFailure::Refused { message: reason }
                    | WriteFailure::Other { message: reason },
                ),
            ) => {
                failed.push(ApplySyncFailure { change_id: change_id.clone(), reason });
            }
        }
    }

    ApplyOutcome {
        result: ApplySyncResult { applied, skipped, failed, read_only_cleared },
        nodes_written,
        leaf_updates,
        baseline_updates,
    }
}

/// Counts for the Save result.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveWriteCounts {
    /// Rows the board accepted a write for (no readback; verification is slice E4).
    pub written: usize,
    /// Rows that could not be written.
    pub failed: usize,
    /// Rows the board refused as read-only (0x1083); cleared.
    pub read_only: usize,
    /// Rows still waiting after this Save, recorded by it or earlier.
    pub waiting: usize,
}

/// Result of [`write_recorded_changes`], as data for the caller to persist and apply.
#[derive(Debug, Clone, Default)]
pub struct SaveWriteOutcome {
    /// Rows whose status or reason changed and which stay pending; persist them.
    pub updated_rows: Vec<PendingChange>,
    /// Rows to remove: written and read-only cleared.
    pub cleared_ids: HashSet<String>,
    pub leaf_updates: Vec<LeafUpdate>,
    pub baseline_updates: Vec<BaselineUpdate>,
    /// Nodes that received a write (for Update Complete).
    pub nodes_written: HashSet<String>,
    pub counts: SaveWriteCounts,
}

/// Write the Config rows a Save recorded (`recorded_ids`) and report per-row
/// results. There is no pre-read and no readback: a write the board accepts is
/// treated as written (verification is slice E4). All other rows are untouched.
pub async fn write_recorded_changes<P: MemoryPort>(
    port: &P,
    rows: &[PendingChange],
    recorded_ids: &HashSet<String>,
) -> SaveWriteOutcome {
    let mut out = SaveWriteOutcome::default();
    let mut cdi_cache: HashMap<String, Cdi> = HashMap::new();
    // Rows whose status changed but stay pending, by change id.
    let mut updated: HashMap<String, PendingChange> = HashMap::new();

    let keep = |updated: &mut HashMap<String, PendingChange>, row: &PendingChange, reason: String| {
        let mut next = row.clone();
        next.status = PendingChangeStatus::Failed;
        next.error = Some(reason);
        updated.insert(row.change_id.clone(), next);
    };

    for row in rows
        .iter()
        .filter(|r| r.kind == PendingChangeKind::Config && recorded_ids.contains(&r.change_id))
    {
        let field = match resolve_change(port, row, &mut cdi_cache).await {
            Ok(field) => field,
            Err(reason) => {
                keep(&mut updated, row, reason);
                out.counts.failed += 1;
                continue;
            }
        };
        match write_field(port, &field).await {
            Ok(value) => {
                out.nodes_written.insert(field.node_key.to_string());
                out.cleared_ids.insert(row.change_id.clone());
                out.baseline_updates.extend(baseline_update_for(row, &field));
                out.leaf_updates.push(commit_update(&field, value));
                out.counts.written += 1;
            }
            Err(FieldWriteError::Failed(WriteFailure::ReadOnly { .. })) => {
                out.cleared_ids.insert(row.change_id.clone());
                out.leaf_updates.push(mark_read_only_update(&field));
                out.counts.read_only += 1;
            }
            Err(
                FieldWriteError::NotSent(reason)
                | FieldWriteError::Failed(
                    WriteFailure::Refused { message: reason }
                    | WriteFailure::Other { message: reason },
                ),
            ) => {
                keep(&mut updated, row, reason);
                out.counts.failed += 1;
            }
        }
    }

    out.counts.waiting = rows
        .iter()
        .filter(|r| !out.cleared_ids.contains(&r.change_id))
        .filter(|r| updated.get(&r.change_id).map_or(&r.status, |u| &u.status).is_waiting())
        .count();
    out.updated_rows = rows
        .iter()
        .filter_map(|r| updated.remove(&r.change_id))
        .collect();
    out
}

/// A field [`write_board_fields`] could not write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldFailure {
    /// Snapshot named path, ending in the leaf name.
    pub path: Vec<String>,
    pub message: String,
}

/// What [`write_board_fields`] did. Fields left untried after the board ended
/// are in neither count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardWriteResult {
    pub written: usize,
    pub failures: Vec<FieldFailure>,
}

/// Write the layout value of each difference to one board, in the given
/// order, using the field definition the comparison used. A permanently refused
/// field is recorded and the next one is tried; any other failure ends the
/// board. `on_progress` gets the fields attempted and the total, starting at 0.
pub async fn write_board_fields<P: MemoryPort>(
    port: &P,
    node_key: &str,
    differences: &[FieldDifference],
    on_progress: impl Fn(usize, usize),
) -> BoardWriteResult {
    let total = differences.len();
    let mut result = BoardWriteResult::default();
    on_progress(0, total);
    for (index, difference) in differences.iter().enumerate() {
        let field = ResolvedField {
            node_key,
            space: difference.space,
            address: difference.address,
            element_type: difference.element_type,
            size: difference.size,
            value: &difference.layout_value,
        };
        let failure = match write_field(port, &field).await {
            Ok(_) => {
                result.written += 1;
                None
            }
            Err(FieldWriteError::Failed(
                WriteFailure::ReadOnly { message } | WriteFailure::Refused { message },
            )) => Some((message, false)),
            Err(
                FieldWriteError::NotSent(message)
                | FieldWriteError::Failed(WriteFailure::Other { message }),
            ) => Some((message, true)),
        };
        on_progress(index + 1, total);
        if let Some((message, ends_board)) = failure {
            result.failures.push(FieldFailure { path: difference.path.clone(), message });
            if ends_board {
                break;
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::node_snapshot::{CaptureStatus, CdiReference, SnipSnapshot};
    use lcc_rs::cdi::{ActionElement, DataElement, FloatElement, IntElement, Segment, StringElement};
    use std::cell::RefCell;

    const NODE: &str = "050201020300";

    fn snapshot(node_key: &str) -> NodeSnapshot {
        NodeSnapshot {
            node_key: node_key.to_string(),
            node_id: None,
            profile_stem: None,
            lifecycle: Default::default(),
            captured_at: "2026-01-01T00:00:00Z".to_string(),
            capture_status: CaptureStatus::Complete,
            missing: Vec::new(),
            snip: SnipSnapshot::default(),
            cdi_ref: CdiReference {
                cache_key: "k".to_string(),
                version: "1".to_string(),
                fingerprint: "f".to_string(),
            },
            config: Default::default(),
            producer_identified_events: Vec::new(),
        }
    }

    /// Segment "Config" in space 253: Int(2) "Value" at 0x10, String(128) "Name" at 0x20.
    fn cdi() -> Cdi {
        Cdi {
            identification: None,
            acdi: None,
            segments: vec![Segment {
                name: Some("Config".to_string()),
                description: None,
                space: 253,
                origin: 0,
                elements: vec![
                    DataElement::Int(IntElement {
                        name: Some("Value".to_string()),
                        description: None,
                        size: 2,
                        offset: 16,
                        min: None,
                        max: None,
                        default: None,
                        map: None,
                        hints: None,
                    }),
                    DataElement::String(StringElement {
                        name: Some("Name".to_string()),
                        description: None,
                        size: 128,
                        offset: 14,
                    }),
                ],
            }],
        }
    }

    fn change(id: &str, offset: &str, baseline: &str, planned: &str) -> PendingChange {
        PendingChange {
            change_id: id.to_string(),
            kind: PendingChangeKind::Config,
            node_key: Some(NODE.to_string()),
            space: Some(253),
            offset: Some(offset.to_string()),
            baseline_value: baseline.to_string(),
            planned_value: planned.to_string(),
            status: PendingChangeStatus::Pending,
            error: None,
            updated_at: "2026-01-01T00:00:00Z".to_string(),
            origin: None,
        }
    }

    #[derive(Default)]
    struct FakePort {
        on_bus: bool,
        reads: HashMap<(u8, u32), Result<Vec<u8>, String>>,
        write_results: HashMap<(u8, u32), Result<(), WriteFailure>>,
        cdi: Option<Cdi>,
        /// Contiguous node memory served by address: start, bytes, and the
        /// most bytes one reply carries.
        memory: Option<(u32, Vec<u8>, usize)>,
        read_calls: RefCell<Vec<(u8, u32, u8, u64)>>,
        write_calls: RefCell<Vec<(u8, u32, Vec<u8>, u64)>>,
        resource_loads: std::cell::Cell<usize>,
        session_error: Option<String>,
    }

    impl FakePort {
        fn on_bus() -> Self {
            Self { on_bus: true, ..Default::default() }
        }
    }

    impl MemoryPort for FakePort {
        fn load_layout_resources(&self, node_key: &str) -> Result<LayoutNodeResources, String> {
            self.resource_loads.set(self.resource_loads.get() + 1);
            Ok(LayoutNodeResources {
                snapshot: snapshot(node_key),
                cdi: self.cdi.clone().unwrap_or_else(cdi),
            })
        }

        async fn resolve_bus_node(&self, _node_key: &str) -> Result<(), BusNodeError> {
            if self.on_bus { Ok(()) } else { Err(BusNodeError::NotOnBus) }
        }

        async fn peer_session_ready(&self, _node_key: &str) -> Result<(), String> {
            self.session_error.clone().map_or(Ok(()), Err)
        }

        async fn read_memory(
            &self,
            _node_key: &str,
            space: u8,
            address: u32,
            size: u8,
            timeout_ms: u64,
        ) -> Result<Vec<u8>, String> {
            self.read_calls.borrow_mut().push((space, address, size, timeout_ms));
            if let Some((start, bytes, max_reply)) = &self.memory {
                let from = ((address - start) as usize).min(bytes.len());
                let to = (from + (size as usize).min(*max_reply)).min(bytes.len());
                return Ok(bytes[from..to].to_vec());
            }
            self.reads.get(&(space, address)).cloned().unwrap_or_else(|| Err("no read scripted".to_string()))
        }

        async fn write_memory(
            &self,
            _node_key: &str,
            space: u8,
            address: u32,
            data: Vec<u8>,
            timeout_ms: u64,
        ) -> Result<(), WriteFailure> {
            self.write_calls.borrow_mut().push((space, address, data.clone(), timeout_ms));
            let result = self.write_results.get(&(space, address)).cloned().unwrap_or(Ok(()));
            result
        }
    }

    fn port_with_value(bytes: Vec<u8>) -> FakePort {
        let mut p = FakePort::on_bus();
        p.reads.insert((253, 0x10), Ok(bytes));
        p
    }

    #[tokio::test]
    async fn bus_equal_to_planned_is_already_applied_and_row_is_not_listed() {
        let port = port_with_value(vec![0, 20]);
        let out = classify_session(&port, &[change("r1", "0x00000010", "10", "20")]).await;

        assert_eq!(out.session.already_applied_count, 1);
        assert!(out.already_applied_ids.contains("r1"));
        assert!(out.session.clean_rows.is_empty());
        assert!(out.session.conflict_rows.is_empty());
        assert!(out.session.node_missing_rows.is_empty());
    }

    #[tokio::test]
    async fn already_applied_row_commits_the_leaf_and_moves_the_baseline_like_a_write() {
        let port = port_with_value(vec![0, 20]);
        let out = classify_session(&port, &[change("r1", "0x00000010", "10", "20")]).await;

        assert_eq!(
            out.leaf_updates,
            vec![LeafUpdate::Commit {
                node_key: NODE.to_string(),
                space: 253,
                address: 0x10,
                value: ConfigValue::Int { value: 20 },
            }]
        );
        assert_eq!(
            out.baseline_updates,
            vec![BaselineUpdate {
                node_key: NODE.to_string(),
                space: 253,
                offset: "0x00000010".to_string(),
                planned_value: "20".to_string(),
            }]
        );
    }

    #[tokio::test]
    async fn bus_equal_to_baseline_is_clean_with_bus_value_and_label() {
        let port = port_with_value(vec![0, 10]);
        let out = classify_session(&port, &[change("r1", "0x00000010", "10", "20")]).await;

        assert_eq!(out.session.clean_rows.len(), 1);
        let row = &out.session.clean_rows[0];
        assert_eq!(row.change_id, "r1");
        assert_eq!(row.bus_value.as_deref(), Some("10"));
        assert_eq!(row.field_label.as_deref(), Some("Config.Value"));
        assert!(out.already_applied_ids.is_empty());
    }

    #[tokio::test]
    async fn bus_differing_from_baseline_and_planned_is_conflict() {
        let port = port_with_value(vec![0, 99]);
        let out = classify_session(&port, &[change("r1", "0x00000010", "10", "20")]).await;

        assert_eq!(out.session.conflict_rows.len(), 1);
        assert_eq!(out.session.conflict_rows[0].bus_value.as_deref(), Some("99"));
        assert!(out.session.clean_rows.is_empty());
        assert_eq!(out.session.already_applied_count, 0);
    }

    #[tokio::test]
    async fn read_failure_marks_node_missing_with_reason() {
        let mut port = FakePort::on_bus();
        port.reads.insert((253, 0x10), Err("timed out".to_string()));
        let out = classify_session(&port, &[change("r1", "0x00000010", "10", "20")]).await;

        assert_eq!(out.session.node_missing_rows.len(), 1);
        let row = &out.session.node_missing_rows[0];
        assert_eq!(row.error.as_deref(), Some("Read failed: timed out"));
        assert_eq!(row.bus_value, None);
    }

    #[tokio::test]
    async fn non_config_rows_go_to_clean_without_reading_the_bus() {
        let port = FakePort::on_bus();
        let mut c = change("r1", "0x00000010", "a", "b");
        c.kind = PendingChangeKind::BowtieMetadata;
        let out = classify_session(&port, &[c]).await;

        assert_eq!(out.session.clean_rows.len(), 1);
        assert_eq!(out.session.clean_rows[0].bus_value, None);
        assert!(port.read_calls.borrow().is_empty());
    }

    #[tokio::test]
    async fn rows_not_pending_are_left_out_of_the_session() {
        let port = port_with_value(vec![0, 10]);
        let mut c = change("r1", "0x00000010", "10", "20");
        c.status = PendingChangeStatus::Applied;
        let out = classify_session(&port, &[c]).await;

        assert!(out.session.clean_rows.is_empty());
        assert!(port.read_calls.borrow().is_empty());
    }

    #[tokio::test]
    async fn failed_and_conflict_rows_are_classified_again_in_the_session() {
        let port = port_with_value(vec![0, 99]);
        let mut failed = change("r1", "0x00000010", "10", "20");
        failed.status = PendingChangeStatus::Failed;
        let mut conflict = change("r2", "0x00000010", "10", "20");
        conflict.status = PendingChangeStatus::Conflict;
        let out = classify_session(&port, &[failed, conflict]).await;

        assert_eq!(out.session.conflict_rows.len(), 2);
    }

    /// The 128-byte "Name" field at 0x20 holding `value`, served in replies of
    /// at most `max_reply` bytes.
    fn port_with_name(value: &str, max_reply: usize) -> FakePort {
        let mut p = FakePort::on_bus();
        let mut bytes = value.as_bytes().to_vec();
        bytes.resize(128, 0);
        p.memory = Some((0x20, bytes, max_reply));
        p
    }

    #[tokio::test]
    async fn long_strings_are_classified_on_their_full_value() {
        let full = "a".repeat(100);
        let edited = format!("{}b{}", "a".repeat(80), "a".repeat(19));
        let first_64 = "a".repeat(64);
        // (bus value, baseline, planned, clean rows, conflict rows)
        let cases = [
            (&full, &full, &edited, 1, 0),
            (&edited, &full, &first_64, 0, 1),
            (&full, &full, &first_64, 1, 0),
        ];
        for max_reply in [64, 40] {
            for (bus, baseline, planned, clean, conflict) in cases {
                let port = port_with_name(bus, max_reply);
                let out =
                    classify_session(&port, &[change("r1", "0x00000020", baseline, planned)]).await;

                assert_eq!(out.session.clean_rows.len(), clean, "planned {planned}");
                assert_eq!(out.session.conflict_rows.len(), conflict, "planned {planned}");
                assert_eq!(out.session.already_applied_count, 0, "planned {planned}");
                let row = out.session.clean_rows.iter().chain(&out.session.conflict_rows).next();
                assert_eq!(row.and_then(|r| r.bus_value.as_ref()), Some(bus));
            }
        }
    }

    #[tokio::test]
    async fn classification_sees_the_same_value_as_the_config_tree() {
        // Segment "Config" plus a float16 "Gain" at 0xA0.
        let mut with_float = cdi();
        with_float.segments[0].elements.push(DataElement::Float(FloatElement {
            name: Some("Gain".to_string()),
            description: None,
            size: 2,
            min: None,
            max: None,
            default: None,
            offset: 0,
        }));
        let mut name = "Zürich".as_bytes().to_vec();
        name.resize(128, 0);
        let gain = vec![0x3E, 0x00]; // 1.5

        // (offset, board bytes, baseline, planned, clean rows, already applied)
        let cases = [
            ("0x00000020", &name, "Zürich", "Bern", 1, 0),
            ("0x00000020", &name, "Bern", "Zürich", 0, 1),
            ("0x000000A0", &gain, "1.5", "2", 1, 0),
            ("0x000000A0", &gain, "1", "1.5", 0, 1),
        ];
        for (offset, board, baseline, planned, clean, applied) in cases {
            let mut port = FakePort::on_bus();
            port.cdi = Some(with_float.clone());
            port.memory = Some((parse_offset(offset).unwrap(), board.clone(), 64));
            let out = classify_session(&port, &[change("r1", offset, baseline, planned)]).await;

            let case = format!("{offset}: baseline {baseline}, planned {planned}");
            assert_eq!(out.session.clean_rows.len(), clean, "{case}");
            assert_eq!(out.already_applied_ids.len(), applied, "{case}");
            assert!(out.session.conflict_rows.is_empty(), "{case}");
            assert!(out.session.node_missing_rows.is_empty(), "{case}");
        }
    }

    #[tokio::test]
    async fn each_read_asks_at_most_64_bytes_with_a_3_second_timeout_until_the_field_is_read() {
        let port = port_with_name("x", 40);
        let _ = classify_session(&port, &[change("r1", "0x00000020", "", "x")]).await;

        assert_eq!(
            port.read_calls.borrow().as_slice(),
            &[
                (253, 0x20, 64, 3000),
                (253, 0x48, 24, 3000),
                (253, 0x60, 64, 3000),
                (253, 0x88, 24, 3000),
            ]
        );
    }

    #[tokio::test]
    async fn a_reply_without_bytes_is_a_read_failure_and_partial_bytes_are_not_classified() {
        let mut port = port_with_name("x", 64);
        // The node stops answering with data after the first 64 bytes.
        port.memory = Some((0x20, vec![b'a'; 64], 64));
        let out = classify_session(&port, &[change("r1", "0x00000020", "", "x")]).await;

        assert_eq!(out.session.node_missing_rows.len(), 1);
        let row = &out.session.node_missing_rows[0];
        assert_eq!(row.error.as_deref(), Some("Read failed: empty reply at address 0x00000060"));
        assert_eq!(row.bus_value, None);
        assert!(out.session.clean_rows.is_empty());
        assert!(out.session.conflict_rows.is_empty());
    }

    #[tokio::test]
    async fn node_not_on_bus_is_missing_without_reason_and_unreadable() {
        let port = FakePort::default();
        let out = classify_session(&port, &[change("r1", "0x00000010", "10", "20")]).await;

        assert_eq!(out.session.node_missing_rows.len(), 1);
        assert_eq!(out.session.node_missing_rows[0].error, None);
        assert!(port.read_calls.borrow().is_empty());
    }

    fn other(message: &str) -> Result<(), WriteFailure> {
        Err(WriteFailure::Other { message: message.to_string() })
    }

    fn rejected(code: u16) -> Result<(), WriteFailure> {
        Err(lcc_rs::PeerError::Rejected { mti: 0x19068, code }.into())
    }

    fn apply_ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[tokio::test]
    async fn skipped_ids_are_only_echoed_and_nothing_is_written() {
        let port = FakePort::on_bus();
        let rows = [change("r1", "0x00000010", "10", "20")];
        let out = apply_changes(&port, &rows, &[], &apply_ids(&["r1"])).await;

        assert_eq!(out.result.skipped, vec!["r1".to_string()]);
        assert!(out.result.applied.is_empty());
        assert!(out.result.failed.is_empty());
        assert!(out.cleared_ids().is_empty());
        assert!(out.leaf_updates.is_empty());
        assert!(port.write_calls.borrow().is_empty());
    }

    #[tokio::test]
    async fn successful_write_clears_row_and_yields_leaf_and_baseline_updates() {
        let port = FakePort::on_bus();
        let rows = [change("r1", "0x00000010", "10", "20")];
        let out = apply_changes(&port, &rows, &apply_ids(&["r1"]), &[]).await;

        assert_eq!(out.result.applied, vec!["r1".to_string()]);
        assert!(out.result.failed.is_empty());
        assert_eq!(out.cleared_ids(), HashSet::from(["r1".to_string()]));
        assert_eq!(port.write_calls.borrow().as_slice(), &[(253, 0x10, vec![0u8, 20], 3000)]);
        assert_eq!(
            out.leaf_updates,
            vec![LeafUpdate::Commit {
                node_key: NODE.to_string(),
                space: 253,
                address: 0x10,
                value: ConfigValue::Int { value: 20 },
            }]
        );
        assert_eq!(
            out.baseline_updates,
            vec![BaselineUpdate {
                node_key: NODE.to_string(),
                space: 253,
                offset: "0x00000010".to_string(),
                planned_value: "20".to_string(),
            }]
        );
        assert_eq!(out.nodes_written, HashSet::from([NODE.to_string()]));
    }

    #[tokio::test]
    async fn a_write_after_a_multi_byte_action_sends_the_fields_own_address_and_length() {
        // Segment "Config" plus a 4-byte action at 0xA0 and a float16 "Gain" at 0xA4.
        let mut with_action = cdi();
        with_action.segments[0].elements.extend([
            DataElement::Action(ActionElement {
                name: Some("Reset".to_string()),
                description: None,
                size: 4,
                value: 1,
                button_text: None,
                dialog_text: None,
                offset: 0,
            }),
            DataElement::Float(FloatElement {
                name: Some("Gain".to_string()),
                description: None,
                size: 2,
                min: None,
                max: None,
                default: None,
                offset: 0,
            }),
        ]);
        let mut port = FakePort::on_bus();
        port.cdi = Some(with_action);

        let rows = [change("r1", "0x000000A4", "1", "1.5")];
        let out = apply_changes(&port, &rows, &apply_ids(&["r1"]), &[]).await;

        assert!(out.result.failed.is_empty());
        assert_eq!(port.write_calls.borrow().as_slice(), &[(253, 0xA4, vec![0x3E, 0x00], 3000)]);
    }

    #[tokio::test]
    async fn error_1083_clears_row_and_marks_field_read_only() {
        let mut port = FakePort::on_bus();
        port.write_results.insert((253, 0x10), rejected(0x1083));
        let rows = [change("r1", "0x00000010", "10", "20")];
        let out = apply_changes(&port, &rows, &apply_ids(&["r1"]), &[]).await;

        assert_eq!(out.result.read_only_cleared, vec!["r1".to_string()]);
        assert!(out.result.applied.is_empty());
        assert!(out.result.failed.is_empty());
        assert_eq!(out.cleared_ids(), HashSet::from(["r1".to_string()]));
        assert_eq!(
            out.leaf_updates,
            vec![LeafUpdate::MarkReadOnly { node_key: NODE.to_string(), space: 253, address: 0x10 }]
        );
        assert!(out.baseline_updates.is_empty());
        assert!(out.nodes_written.is_empty());
    }

    #[tokio::test]
    async fn other_write_error_leaves_row_pending_and_counts_as_failed_with_reason() {
        let mut port = FakePort::on_bus();
        port.write_results.insert((253, 0x10), other("timeout"));
        let rows = [change("r1", "0x00000010", "10", "20")];
        let out = apply_changes(&port, &rows, &apply_ids(&["r1"]), &[]).await;

        assert_eq!(out.result.failed.len(), 1);
        assert_eq!(out.result.failed[0].change_id, "r1");
        assert_eq!(out.result.failed[0].reason, "timeout");
        assert!(out.cleared_ids().is_empty());
        assert!(out.leaf_updates.is_empty());
        assert!(out.baseline_updates.is_empty());
    }

    #[tokio::test]
    async fn unknown_change_id_is_a_failure() {
        let port = FakePort::on_bus();
        let out = apply_changes(&port, &[], &apply_ids(&["nope"]), &[]).await;

        assert_eq!(out.result.failed.len(), 1);
        assert_eq!(out.result.failed[0].change_id, "nope");
        assert_eq!(out.result.failed[0].reason, "Change not found in cache");
    }

    #[tokio::test]
    async fn non_config_rows_apply_without_a_bus_write() {
        let port = FakePort::on_bus();
        let mut c = change("r1", "0x00000010", "a", "b");
        c.kind = PendingChangeKind::BowtieMetadata;
        let out = apply_changes(&port, &[c], &apply_ids(&["r1"]), &[]).await;

        assert_eq!(out.result.applied, vec!["r1".to_string()]);
        assert!(port.write_calls.borrow().is_empty());
        assert!(out.baseline_updates.is_empty());
    }

    #[tokio::test]
    async fn a_failure_that_is_not_a_refusal_keeps_the_row_whatever_its_text_says() {
        let message = "Node not on bus: 050201010830";
        let mut port = FakePort::on_bus();
        port.write_results.insert((253, 0x10), other(message));
        let rows = [change("r1", "0x00000010", "10", "20")];

        let saved = write_recorded_changes(&port, &rows, &ids(&["r1"])).await;
        let synced = apply_changes(&port, &rows, &apply_ids(&["r1"]), &[]).await;

        assert!(saved.cleared_ids.is_empty());
        assert!(saved.leaf_updates.is_empty());
        assert_eq!(saved.updated_rows[0].error.as_deref(), Some(message));
        assert!(synced.cleared_ids().is_empty());
        assert!(synced.leaf_updates.is_empty());
        assert_eq!(synced.result.failed[0].reason, message);
    }

    #[tokio::test]
    async fn a_change_without_a_memory_space_or_address_fails_instead_of_using_zero() {
        const REASON: &str = "Change has no memory space or address";
        let mut no_space = change("r1", "0x00000000", "0", "7");
        no_space.space = None;
        let mut no_offset = change("r2", "0x00000000", "0", "7");
        no_offset.offset = None;
        let bad_offset = change("r3", "soon", "0", "7");
        let rows = [no_space, no_offset, bad_offset];
        let mut port = FakePort::on_bus();
        // A field at space 253, address 0.
        port.cdi = Some(many_int_cdi(1));
        port.reads.insert((253, 0), Ok(vec![0, 0]));

        let saved = write_recorded_changes(&port, &rows, &ids(&["r1", "r2", "r3"])).await;
        let synced = apply_changes(&port, &rows, &apply_ids(&["r1", "r2", "r3"]), &[]).await;
        let session = classify_session(&port, &rows).await.session;

        assert!(port.write_calls.borrow().is_empty());
        assert!(port.read_calls.borrow().is_empty());
        let reasons: Vec<_> = saved.updated_rows.iter().map(|r| r.error.as_deref()).collect();
        assert_eq!(reasons, vec![Some(REASON); 3]);
        let reasons: Vec<_> = synced.result.failed.iter().map(|f| f.reason.as_str()).collect();
        assert_eq!(reasons, vec![REASON; 3]);
        let reasons: Vec<_> = session.node_missing_rows.iter().map(|r| r.error.as_deref()).collect();
        assert_eq!(reasons, vec![Some(REASON); 3]);

        // A board that is not on the bus is still reported first.
        port.on_bus = false;
        let synced = apply_changes(&port, &rows, &apply_ids(&["r2"]), &[]).await;
        assert_eq!(synced.result.failed[0].reason, format!("Node not found on bus: {NODE}"));
    }

    // ---- write_recorded_changes (Save path) ----

    fn ids(list: &[&str]) -> HashSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[tokio::test]
    async fn one_value_save_does_one_write_and_zero_reads_and_commits() {
        let port = FakePort::on_bus();
        let rows = [change("r1", "0x00000010", "10", "20")];
        let out = write_recorded_changes(&port, &rows, &ids(&["r1"])).await;

        assert_eq!(port.write_calls.borrow().len(), 1);
        assert!(port.read_calls.borrow().is_empty(), "no pre-read and no readback");
        assert_eq!(out.cleared_ids, ids(&["r1"]));
        assert!(out.updated_rows.is_empty());
        assert_eq!(
            out.leaf_updates,
            vec![LeafUpdate::Commit {
                node_key: NODE.to_string(),
                space: 253,
                address: 0x10,
                value: ConfigValue::Int { value: 20 },
            }]
        );
        assert_eq!(out.baseline_updates.len(), 1);
        assert_eq!(out.baseline_updates[0].planned_value, "20");
        assert_eq!(out.nodes_written, ids(&[NODE]));
        assert_eq!(out.counts, SaveWriteCounts { written: 1, ..Default::default() });
    }

    #[tokio::test]
    async fn rows_not_recorded_by_this_save_are_untouched_and_counted_waiting() {
        let port = FakePort::on_bus();
        let rows = [
            change("r1", "0x00000010", "10", "20"),
            change("old", "0x00000020", "a", "b"),
        ];
        let out = write_recorded_changes(&port, &rows, &ids(&["r1"])).await;

        assert_eq!(port.write_calls.borrow().len(), 1);
        assert_eq!(out.cleared_ids, ids(&["r1"]));
        assert!(out.updated_rows.iter().all(|r| r.change_id != "old"));
        assert_eq!(out.counts.waiting, 1);
    }

    #[tokio::test]
    async fn error_1083_clears_the_row_and_marks_the_field_read_only() {
        let mut port = FakePort::on_bus();
        port.write_results.insert((253, 0x10), rejected(0x1083));
        let rows = [change("r1", "0x00000010", "10", "20")];
        let out = write_recorded_changes(&port, &rows, &ids(&["r1"])).await;

        assert_eq!(out.cleared_ids, ids(&["r1"]));
        assert_eq!(
            out.leaf_updates,
            vec![LeafUpdate::MarkReadOnly { node_key: NODE.to_string(), space: 253, address: 0x10 }]
        );
        assert!(port.read_calls.borrow().is_empty());
        assert_eq!(out.counts.read_only, 1);
    }

    #[tokio::test]
    async fn other_write_error_keeps_the_row_failed_with_the_reason() {
        let mut port = FakePort::on_bus();
        port.write_results.insert((253, 0x10), other("timeout"));
        let rows = [change("r1", "0x00000010", "10", "20")];
        let out = write_recorded_changes(&port, &rows, &ids(&["r1"])).await;

        assert!(out.cleared_ids.is_empty());
        assert_eq!(out.updated_rows[0].status, PendingChangeStatus::Failed);
        assert_eq!(out.updated_rows[0].error.as_deref(), Some("timeout"));
        assert!(out.leaf_updates.is_empty());
        assert!(out.baseline_updates.is_empty());
        assert_eq!(out.counts.failed, 1);
        assert_eq!(out.counts.waiting, 1);
    }

    // ---- write_board_fields (overwrite path) ----

    fn difference(address: u32, element_type: LeafType, size: u32, value: &str) -> FieldDifference {
        FieldDifference {
            path: vec!["Config".to_string(), format!("F{address}")],
            space: 253,
            address,
            element_type,
            size,
            board_value: "old".to_string(),
            layout_value: value.to_string(),
        }
    }

    fn failure(address: u32, message: &str) -> FieldFailure {
        FieldFailure {
            path: vec!["Config".to_string(), format!("F{address}")],
            message: message.to_string(),
        }
    }

    async fn overwrite(
        port: &FakePort,
        differences: &[FieldDifference],
    ) -> (BoardWriteResult, Vec<(usize, usize)>) {
        let progress = RefCell::new(Vec::new());
        let result = write_board_fields(port, NODE, differences, |done, total| {
            progress.borrow_mut().push((done, total))
        })
        .await;
        (result, progress.into_inner())
    }

    #[tokio::test]
    async fn an_overwrite_writes_the_listed_fields_in_order_as_each_difference_describes_them() {
        let mut port = FakePort::on_bus();
        // The CDI has a 2-byte integer at address 0; the difference says 4.
        port.cdi = Some(many_int_cdi(4));
        let differences = [
            difference(6, LeafType::String, 4, "ab"),
            difference(0, LeafType::Int, 4, "7"),
        ];

        let (result, progress) = overwrite(&port, &differences).await;

        assert_eq!(result, BoardWriteResult { written: 2, failures: vec![] });
        assert_eq!(
            port.write_calls.borrow().as_slice(),
            &[(253, 6, b"ab\0\0".to_vec(), 3000), (253, 0, vec![0, 0, 0, 7], 3000)]
        );
        assert_eq!(progress, vec![(0, 2), (1, 2), (2, 2)]);
        assert_eq!(port.resource_loads.get(), 0);
        assert!(port.read_calls.borrow().is_empty());
    }

    #[tokio::test]
    async fn a_permanently_refused_field_does_not_stop_the_boards_other_fields() {
        let mut port = FakePort::on_bus();
        port.write_results.insert((253, 0), rejected(0x1083));
        port.write_results.insert((253, 2), rejected(0x1081));
        let differences = [0, 2, 4].map(|address| difference(address, LeafType::Int, 2, "7"));

        let (result, progress) = overwrite(&port, &differences).await;

        assert_eq!(result.written, 1);
        assert_eq!(
            result.failures,
            vec![
                failure(0, "peer rejected: mti=0x19068 code=0x1083"),
                failure(2, "peer rejected: mti=0x19068 code=0x1081"),
            ]
        );
        assert_eq!(progress, vec![(0, 3), (1, 3), (2, 3), (3, 3)]);
    }

    #[tokio::test]
    async fn any_other_failure_ends_the_board() {
        let timeout: Result<(), WriteFailure> = Err(lcc_rs::PeerError::Timeout {
            operation: "write".to_string(),
            elapsed_ms: 3000,
        }
        .into());
        let off_bus = FakePort::default();
        let mut no_session = FakePort::on_bus();
        no_session.session_error = Some("no session".to_string());
        let with_write = |result: Result<(), WriteFailure>| {
            let mut port = FakePort::on_bus();
            port.write_results.insert((253, 2), result);
            port
        };
        let not_on_bus = format!("Node not found on bus: {NODE}");
        let not_a_number =
            "Cannot convert planned value 'soon' to bytes for leaf type Int".to_string();
        // (port, second value, written, failing address, message)
        let cases = [
            (with_write(rejected(0x2000)), "7", 1, 2, "peer rejected: mti=0x19068 code=0x2000"),
            (with_write(timeout), "7", 1, 2, "timeout during write after 3000ms"),
            (FakePort::on_bus(), "soon", 1, 2, not_a_number.as_str()),
            (off_bus, "7", 0, 0, not_on_bus.as_str()),
            (no_session, "7", 0, 0, "no session"),
        ];
        for (port, second, written, address, message) in cases {
            let differences = [(0, "7"), (2, second), (4, "7")]
                .map(|(address, value)| difference(address, LeafType::Int, 2, value));

            let (result, progress) = overwrite(&port, &differences).await;

            let expected =
                BoardWriteResult { written, failures: vec![failure(address, message)] };
            assert_eq!(result, expected, "{message}");
            assert_eq!(progress.last(), Some(&(written + 1, 3)), "{message}");
            assert!(port.write_calls.borrow().iter().all(|call| call.1 != 4), "{message}");
        }
    }

    fn many_int_cdi(n: usize) -> Cdi {
        let element = |i: usize| {
            DataElement::Int(IntElement {
                name: Some(format!("F{i}")),
                description: None,
                size: 2,
                offset: 0,
                min: None,
                max: None,
                default: None,
                map: None,
                hints: None,
            })
        };
        Cdi {
            identification: None,
            acdi: None,
            segments: vec![Segment {
                name: Some("Config".to_string()),
                description: None,
                space: 253,
                origin: 0,
                elements: (0..n).map(element).collect(),
            }],
        }
    }

    #[tokio::test]
    async fn fifty_fields_are_fifty_writes_and_zero_reads() {
        let mut port = FakePort::on_bus();
        port.cdi = Some(many_int_cdi(50));
        let rows: Vec<PendingChange> = (0..50)
            .map(|i| change(&format!("r{i}"), &format!("0x{:08x}", i * 2), "0", "7"))
            .collect();
        let recorded: HashSet<String> = rows.iter().map(|r| r.change_id.clone()).collect();
        let out = write_recorded_changes(&port, &rows, &recorded).await;

        assert_eq!(port.write_calls.borrow().len(), 50);
        assert!(port.read_calls.borrow().is_empty());
        assert_eq!(out.cleared_ids.len(), 50);
        assert_eq!(out.counts.written, 50);
        assert_eq!(out.counts.waiting, 0);
    }
}

#[cfg(test)]
mod changed_nodes_tests {
    use super::*;

    #[test]
    fn nodes_whose_trees_changed_are_listed_once_each() {
        let commit = |node: &str, address: u32| LeafUpdate::Commit {
            node_key: node.to_string(),
            space: 253,
            address,
            value: ConfigValue::Int { value: 1 },
        };
        let updates = vec![
            commit("050201020300", 0x10),
            LeafUpdate::MarkReadOnly { node_key: "050201020301".to_string(), space: 253, address: 0x20 },
            commit("050201020300", 0x12),
        ];

        assert_eq!(
            changed_node_keys(&updates),
            vec!["050201020300".to_string(), "050201020301".to_string()]
        );
    }
}
