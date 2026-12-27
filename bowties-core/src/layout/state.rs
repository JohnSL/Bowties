//! `LayoutState` — single in-memory owner of the open layout.
//!
//! Holds the three-layer projection (saved → captured → drafts) for one open
//! layout directory. The saved layer mirrors what is on disk; the captured
//! layer carries data freshly read from the bus but not yet persisted; the
//! drafts layer carries frontend-side edits that will be merged on the next
//! save.
//!
//! See ADR-0015 (`product/architecture/adr/0015-backend-layout-state-single-owner.md`)
//! for the single-owner decision and invariants. The save path consults
//! `cdi_xml(key)` / `config_tree(key)` (captured-over-saved precedence) when
//! building a `NodeSnapshot`, and the offline catalog rebuild derives its
//! projections from the saved layer.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::layout::channels::ChannelsDocument;
use crate::layout::facilities::FacilitiesDocument;
use crate::layout::io::LayoutDirectoryReadData;
use crate::layout::layout_values::{
    layout_values_from_tree, split_live_values, LayoutValues, LiveValues,
};
use crate::layout::manifest::LayoutManifest;
use crate::layout::node_snapshot::NodeSnapshot;
use crate::layout::pending_changes::{
    DispositionStatus, PendingChange, PendingChangeDisposition, PendingChangeStatus,
};
use crate::layout::types::LayoutFile;
use crate::node_key::NodeKey;
use crate::node_tree::{ConfigNode, LeafNode, NodeConfigTree};
use crate::signaling::slots::DraftEdit;

/// Persisted-on-disk data for one node in the open layout.
///
/// The `snapshot` is the YAML round-trip shape. `cdi_xml` and `tree` are
/// the resolved derived data — `None` when the node's CDI is unavailable
/// (placeholder before reconstitute, or a real node whose CDI download
/// has not yet been replayed into memory).
#[derive(Debug, Clone)]
pub struct SavedNode {
    pub snapshot: NodeSnapshot,
    pub cdi_xml: Option<String>,
    pub tree: Option<NodeConfigTree>,
}

/// Freshly-captured live data for one node, not yet persisted.
///
/// Each field is `Option` so partial captures (e.g. SNIP arrived but
/// CDI download still in flight) are representable.
#[derive(Debug, Clone, Default)]
pub struct CapturedNode {
    pub snip: Option<lcc_rs::SNIPData>,
    pub pip_flags: Option<lcc_rs::ProtocolFlags>,
    pub cdi_xml: Option<String>,
    pub config_values: HashMap<String, [u8; 8]>,
    pub tree: Option<NodeConfigTree>,
    /// RFC 3339 time the node's configuration was last read from the bus.
    pub captured_at: Option<String>,
    /// Unsaved classifications of the node's waiting Pending Change rows from
    /// a re-read (Spec 022). Overlaid on the saved rows by
    /// [`LayoutState::effective_pending_changes`]; persisted only by Save.
    pub dispositions: Vec<PendingChangeDisposition>,
}

/// Frontend-side draft edits mirrored into the backend so backend
/// read paths (Spec 018 / S6 composition and future consumers) can
/// observe a merged saved + drafts view without waiting for save.
///
/// The frontend collects `LayoutEditDelta`s from its own draft stores
/// and pushes them through `sync_layout_drafts`; the backend applies
/// them to a *clone* of the saved documents and stashes the result
/// here. The `saved` layer is never mutated by the drafts path.
///
/// Only the documents that today have consumers of the merged view
/// are materialised (`facilities`, `channels`, node mode selections). Bowtie metadata drafts
/// stay frontend-only until a read path needs them here.
#[derive(Debug, Clone, Default)]
pub struct DraftLayer {
    pub pending_facilities: Option<FacilitiesDocument>,
    pub pending_channels: Option<ChannelsDocument>,
    /// Unsaved configuration edits (frontend `configChangesStore` drafts),
    /// addressed by node + space + address. Laid over the stored trees by
    /// [`LayoutState::effective_config_tree`]; never written into them.
    pub pending_config: Vec<DraftEdit>,
    /// Node Configuration Mode selections with the unsaved
    /// `SetNodeModeSelection` / `ClearNodeModeSelection` deltas applied.
    /// `None` until the first delta sync; read through
    /// [`LayoutState::effective_node_mode_selections`].
    pub pending_node_mode_selections: Option<BTreeMap<String, BTreeMap<String, String>>>,
}

/// Error surface of [`LayoutState::sync_drafts`]. Wraps the two
/// document-scoped apply-error types so callers get one seam to match
/// on regardless of which document rejected the incoming delta.
#[derive(Debug)]
pub enum DraftSyncError {
    Facility(crate::layout::facilities::FacilityApplyError),
    Channel(crate::layout::channels::ChannelApplyError),
}

impl std::fmt::Display for DraftSyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DraftSyncError::Facility(e) => write!(f, "facility draft sync failed: {}", e),
            DraftSyncError::Channel(e) => write!(f, "channel draft sync failed: {}", e),
        }
    }
}

impl std::error::Error for DraftSyncError {}

/// Single in-memory owner of one open layout.
///
/// None of its trees holds a value for a field excluded from the layout: every
/// way in splits those values off (spec 023, S5/D2).
#[derive(Debug, Clone)]
pub struct LayoutState {
    root: PathBuf,
    manifest: LayoutManifest,
    saved: HashMap<NodeKey, SavedNode>,
    bowties: LayoutFile,
    channels: ChannelsDocument,
    facilities: FacilitiesDocument,
    pending_changes: Vec<PendingChange>,
    panel_migration: Option<super::panel_migration::PanelMigration>,
    captured: HashMap<NodeKey, CapturedNode>,
    drafts: DraftLayer,
    discovered_roles: BTreeMap<String, crate::layout::types::RoleClassification>,
    /// Monotonic change counter. Every `&mut self` mutator bumps it through
    /// [`Self::touch`]; see [`Self::revision`].
    revision: u64,
    /// Process-unique id of this in-memory layout, so replacing one layout
    /// with another is distinguishable even when both are at the same revision.
    instance_id: u64,
}

static NEXT_INSTANCE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl LayoutState {
    /// Build a `LayoutState` from data already loaded by
    /// [`crate::layout::read_capture`], plus any per-node CDI XML / tree
    /// the caller has already resolved (today: from the loop in
    /// `open_layout_directory`).
    ///
    /// Snapshots whose `node_key` does not parse as a [`NodeKey`] are
    /// skipped — the read path already validates them, so this is a
    /// defense-in-depth filter only.
    pub fn from_loaded(
        root: PathBuf,
        loaded: LayoutDirectoryReadData,
        cdi_xml_by_key: HashMap<NodeKey, String>,
        trees_by_key: HashMap<NodeKey, NodeConfigTree>,
    ) -> Self {
        let LayoutDirectoryReadData {
            manifest,
            node_snapshots,
            bowties,
            pending_changes,
            recovery_occurred: _,
            channels,
            facilities,
            load_warnings: _,
            panel_migration,
        } = loaded;

        let mut saved: HashMap<NodeKey, SavedNode> = HashMap::with_capacity(node_snapshots.len());
        for snapshot in node_snapshots {
            let key = match NodeKey::parse(&snapshot.node_key) {
                Ok(k) => k,
                Err(_) => continue,
            };
            let cdi_xml = cdi_xml_by_key.get(&key).cloned();
            let mut tree = trees_by_key.get(&key).cloned();
            if let Some(tree) = tree.as_mut() {
                let _ = split_live_values(tree);
            }
            saved.insert(
                key,
                SavedNode {
                    snapshot,
                    cdi_xml,
                    tree,
                },
            );
        }

        LayoutState {
            root,
            manifest,
            saved,
            bowties,
            channels,
            facilities,
            pending_changes,
            panel_migration,
            captured: HashMap::new(),
            drafts: DraftLayer::default(),
            discovered_roles: BTreeMap::new(),
            revision: 0,
            instance_id: NEXT_INSTANCE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    // ── Queries (read paths) ───────────────────────────────────────────────

    /// Monotonic counter that increases on every mutation of this state. The
    /// app layer compares it before and after a write to announce changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Process-unique id of this in-memory layout (see `instance_id` field).
    pub fn instance_id(&self) -> u64 {
        self.instance_id
    }

    /// Record that observable state may have changed. Every `&mut self`
    /// mutator calls this (a source-scan test enforces it).
    fn touch(&mut self) {
        self.revision += 1;
    }

    pub fn panel_migration(&self) -> Option<&super::panel_migration::PanelMigration> {
        self.panel_migration.as_ref()
    }

    pub fn acknowledge_panel_migration(&mut self) {
        self.touch();
        self.panel_migration = None;
    }

    /// Folder path of the open layout on disk.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Point this open layout at another folder holding a copy of it (Save As,
    /// see [`crate::layout::copy_layout`]). Only the folder and the manifest's
    /// `layoutId` change; drafts, pending changes and everything else stay.
    pub fn relocate(&mut self, root: PathBuf, layout_id: String) {
        self.touch();
        self.root = root;
        self.manifest.layout_id = layout_id;
    }

    /// On-disk manifest.
    pub fn manifest(&self) -> &LayoutManifest {
        &self.manifest
    }

    /// Top-level bowtie / role-classification document.
    pub fn bowties(&self) -> &LayoutFile {
        &self.bowties
    }

    pub fn channels(&self) -> &ChannelsDocument {
        &self.channels
    }

    pub fn facilities(&self) -> &FacilitiesDocument {
        &self.facilities
    }

    /// Effective (drafts-over-saved) facilities view.
    ///
    /// Mirrors [`Self::cdi_xml`]'s captured-over-saved precedence for the
    /// drafts layer: any backend read path that must see frontend-side
    /// pending edits (Spec 018 / S6 bowtie composition, and future
    /// callers such as the offline catalog rebuild) consults this
    /// accessor instead of `facilities()`.
    pub fn effective_facilities(&self) -> &FacilitiesDocument {
        self.drafts
            .pending_facilities
            .as_ref()
            .unwrap_or(&self.facilities)
    }

    /// Effective (drafts-over-saved) channels view. See
    /// [`Self::effective_facilities`] for the precedence rationale.
    pub fn effective_channels(&self) -> &ChannelsDocument {
        self.drafts
            .pending_channels
            .as_ref()
            .unwrap_or(&self.channels)
    }

    pub fn pending_changes(&self) -> &[PendingChange] {
        &self.pending_changes
    }

    /// Effective (drafts-over-saved) Configuration Mode selections for one
    /// node: slot id to selected daughterboard id. Empty when the node has
    /// none. See [`Self::effective_facilities`] for the precedence rationale.
    pub fn effective_node_mode_selections(&self, key: &NodeKey) -> BTreeMap<String, String> {
        let all = self
            .drafts
            .pending_node_mode_selections
            .as_ref()
            .unwrap_or(&self.bowties.node_mode_selections);
        all.get(&key.to_string()).cloned().unwrap_or_default()
    }

    /// Iterator over the keys of every node persisted in the open layout
    /// (the saved layer — captured-only nodes are *not* yet persistable).
    pub fn persisted_node_keys(&self) -> impl Iterator<Item = &NodeKey> {
        self.saved.keys()
    }

    /// Keys of every node that has a config tree in either saved or
    /// captured layer (deduplicated).
    pub fn all_tree_keys(&self) -> Vec<NodeKey> {
        let mut keys: std::collections::HashSet<NodeKey> = self
            .saved
            .iter()
            .filter(|(_, s)| s.tree.is_some())
            .map(|(k, _)| *k)
            .collect();
        for (k, c) in &self.captured {
            if c.tree.is_some() {
                keys.insert(*k);
            }
        }
        keys.into_iter().collect()
    }

    pub fn saved_node(&self, key: &NodeKey) -> Option<&SavedNode> {
        self.saved.get(key)
    }

    pub fn captured_node(&self, key: &NodeKey) -> Option<&CapturedNode> {
        self.captured.get(key)
    }

    /// Resolved CDI XML for `key`, preferring captured-fresh-from-bus over
    /// the saved-on-disk copy. Returns `None` when neither layer has it.
    pub fn cdi_xml(&self, key: &NodeKey) -> Option<&str> {
        if let Some(captured) = self.captured.get(key) {
            if let Some(xml) = &captured.cdi_xml {
                return Some(xml);
            }
        }
        self.saved
            .get(key)
            .and_then(|saved| saved.cdi_xml.as_deref())
    }

    /// Resolved config tree for `key`, preferring captured-fresh over saved.
    pub fn config_tree(&self, key: &NodeKey) -> Option<&NodeConfigTree> {
        if let Some(captured) = self.captured.get(key) {
            if let Some(tree) = &captured.tree {
                return Some(tree);
            }
        }
        self.saved
            .get(key)
            .and_then(|saved| saved.tree.as_ref())
    }

    /// Install a freshly read tree into the captured layer only, replacing any
    /// captured tree, and record `read_at`. The saved tree is never touched;
    /// whether the read differs from it is answered by
    /// [`Self::has_unsaved_capture`]. Callers install only complete reads.
    ///
    /// Returns the values of excluded fields, which are not kept here.
    pub fn install_read_tree(
        &mut self,
        key: &NodeKey,
        mut tree: NodeConfigTree,
        read_at: &str,
    ) -> LiveValues {
        self.touch();
        let live = split_live_values(&mut tree);
        let captured = self.captured.entry(*key).or_default();
        captured.tree = Some(tree);
        captured.captured_at = Some(read_at.to_string());
        captured.dispositions.clear();
        live
    }

    /// Install a re-read: [`Self::install_read_tree`] plus the Pending Change
    /// `dispositions` the read produced (ADR-0015 captured layer). Saved rows
    /// are untouched until Save calls [`Self::commit_dispositions`].
    pub fn install_reread(
        &mut self,
        key: &NodeKey,
        tree: NodeConfigTree,
        read_at: &str,
        dispositions: Vec<PendingChangeDisposition>,
    ) -> LiveValues {
        self.touch();
        let live = self.install_read_tree(key, tree, read_at);
        if let Some(captured) = self.captured.get_mut(key) {
            captured.dispositions = dispositions;
        }
        live
    }

    /// Saved Pending Change rows with captured dispositions overlaid: a
    /// Conflict row takes status Conflict and the reason as its error, an
    /// AlreadyApplied row takes status AlreadyApplied. Saved rows are not
    /// mutated.
    pub fn effective_pending_changes(&self) -> Vec<PendingChange> {
        let mut rows = self.pending_changes.clone();
        for captured in self.captured.values() {
            for d in &captured.dispositions {
                if let Some(row) = rows.iter_mut().find(|r| r.change_id == d.change_id) {
                    match d.status {
                        DispositionStatus::Conflict => {
                            row.status = PendingChangeStatus::Conflict;
                            row.error = d.reason.clone();
                        }
                        DispositionStatus::AlreadyApplied => {
                            row.status = PendingChangeStatus::AlreadyApplied;
                        }
                    }
                }
            }
        }
        rows
    }

    /// The rows Save persists: effective rows minus AlreadyApplied ones.
    pub fn pending_changes_to_save(&self) -> Vec<PendingChange> {
        self.effective_pending_changes()
            .into_iter()
            .filter(|r| r.status != PendingChangeStatus::AlreadyApplied)
            .collect()
    }

    /// Fold captured dispositions into the saved rows after Save: the saved
    /// rows become [`Self::pending_changes_to_save`] and every disposition is
    /// cleared. Call alongside [`Self::commit_saved_nodes`].
    pub fn commit_dispositions(&mut self) {
        self.touch();
        self.pending_changes = self.pending_changes_to_save();
        for captured in self.captured.values_mut() {
            captured.dispositions.clear();
        }
    }

    /// Record a newer read time on an existing captured tree, so a later save
    /// does not regress the saved time. Creates nothing: a node with no
    /// captured tree is left as it is.
    pub fn set_captured_read_time(&mut self, key: &NodeKey, read_at: &str) {
        self.touch();
        if let Some(captured) = self.captured.get_mut(key) {
            if captured.tree.is_some() {
                captured.captured_at = Some(read_at.to_string());
            }
        }
    }

    /// True when the node has captured dispositions, or has a saved tree and a
    /// captured tree whose layout values differ from it, matched by space and
    /// address. Fields excluded from the layout, annotations and other
    /// metadata are ignored. A node with no saved tree has nothing to
    /// differ from, so a first read is never an unsaved change.
    pub fn has_unsaved_capture(&self, key: &NodeKey) -> bool {
        if self.captured.get(key).is_some_and(|c| !c.dispositions.is_empty()) {
            return true;
        }
        let saved = self.saved.get(key).and_then(|s| s.tree.as_ref());
        let captured = self.captured.get(key).and_then(|c| c.tree.as_ref());
        match (saved, captured) {
            (Some(saved), Some(captured)) => {
                let saved = layout_values_from_tree(saved);
                let captured = layout_values_from_tree(captured);
                values_by_address(&saved) != values_by_address(&captured)
            }
            _ => false,
        }
    }

    /// Reflect a write the node confirmed. Updates the saved tree leaf, the
    /// captured tree leaf when one is present, and, when `baseline` is given as
    /// `(offset_hex, value_str)`, the saved snapshot baseline. Because every
    /// layer moves together, a confirmed write never creates an unsaved capture.
    pub fn apply_confirmed_write(
        &mut self,
        key: &NodeKey,
        space: u8,
        address: u32,
        value: crate::node_tree::ConfigValue,
        baseline: Option<(&str, &str)>,
    ) {
        self.touch();
        self.annotate_trees(key, |tree| {
            crate::node_tree::update_leaf_value(tree, space, address, value.clone());
        });
        if let Some((offset_hex, value_str)) = baseline {
            self.update_snapshot_config(key, space, offset_hex, value_str);
        }
    }

    /// Revert a leaf the node refused to write and mark it read-only, in every
    /// tree layer present.
    pub fn mark_leaf_read_only(&mut self, key: &NodeKey, space: u8, address: u32) {
        self.touch();
        self.annotate_trees(key, |tree| {
            crate::node_tree::revert_and_mark_leaf_read_only(tree, space, address);
        });
    }

    /// Run `f` on every tree layer present for `key` (saved, then captured).
    /// Any value `f` leaves on an excluded field is dropped.
    pub fn annotate_trees(&mut self, key: &NodeKey, mut f: impl FnMut(&mut NodeConfigTree)) {
        self.touch();
        let saved = self.saved.get_mut(key).and_then(|s| s.tree.as_mut());
        let captured = self.captured.get_mut(key).and_then(|c| c.tree.as_mut());
        for tree in saved.into_iter().chain(captured) {
            f(tree);
            let _ = split_live_values(tree);
        }
    }

    /// Drop captured trees (and their read times) that differ from the saved
    /// values, so those nodes fall back to what is saved. Nodes with no saved
    /// entry and captures equal to the saved values are untouched.
    pub fn discard_unsaved_captures(&mut self) -> Vec<NodeKey> {
        self.touch();
        let unsaved: Vec<NodeKey> = self
            .captured
            .keys()
            .filter(|k| self.has_unsaved_capture(k))
            .copied()
            .collect();
        for key in &unsaved {
            if let Some(captured) = self.captured.get_mut(key) {
                captured.tree = None;
                captured.captured_at = None;
                captured.dispositions.clear();
            }
        }
        unsaved
    }

    /// Set the saved snapshot's `captured_at` for `key`, leaving trees, the
    /// captured layer and the snapshot's config untouched. Mirrors the
    /// single-node stamp written to disk by `update_node_captured_at`.
    pub fn set_saved_captured_at(&mut self, key: &NodeKey, captured_at: &str) {
        self.touch();
        if let Some(saved) = self.saved.get_mut(key) {
            saved.snapshot.captured_at = captured_at.to_string();
        }
    }

    /// Fold what Save wrote into the saved layer: each written snapshot
    /// replaces the saved one, the captured tree (when present) becomes the
    /// saved tree, a missing saved entry is created, and the committed
    /// captured tree and read time are cleared.
    pub fn commit_saved_nodes(&mut self, snapshots: &[NodeSnapshot]) {
        self.touch();
        for snapshot in snapshots {
            let Ok(key) = NodeKey::parse(&snapshot.node_key) else { continue };
            let captured = self.captured.get_mut(&key);
            let (tree, cdi_xml) = match captured {
                Some(c) => {
                    c.captured_at = None;
                    (c.tree.take(), c.cdi_xml.clone())
                }
                None => (None, None),
            };
            match self.saved.get_mut(&key) {
                Some(saved) => {
                    saved.snapshot = snapshot.clone();
                    if tree.is_some() {
                        saved.tree = tree;
                    }
                }
                None => {
                    self.saved.insert(
                        key,
                        SavedNode { snapshot: snapshot.clone(), cdi_xml, tree },
                    );
                }
            }
        }
    }

    /// Store a config tree in the captured layer for `key`, replacing any
    /// captured tree. Use [`Self::install_read_tree`] to install a bus read.
    ///
    /// Subsequent [`Self::config_tree`] calls return the stored tree
    /// (captured-over-saved precedence).
    pub fn set_config_tree(&mut self, key: NodeKey, mut tree: NodeConfigTree) {
        self.touch();
        let _ = split_live_values(&mut tree);
        self.captured.entry(key).or_default().tree = Some(tree);
    }

    /// Update the saved-layer snapshot's config baseline for a single
    /// address. Called after a Save or Sync apply writes a leaf to the bus so
    /// the snapshot stays in sync with the committed tree values. Without
    /// this, a reconcile re-save would overwrite the disk snapshot with the
    /// stale pre-write baseline.
    pub fn update_snapshot_config(
        &mut self,
        key: &NodeKey,
        space: u8,
        offset_hex: &str,
        value_str: &str,
    ) {
        self.touch();
        if let Some(saved) = self.saved.get_mut(key) {
            crate::layout::node_snapshot::update_snapshot_baseline(
                &mut saved.snapshot.config,
                space,
                offset_hex,
                value_str,
            );
        }
    }

    /// Snapshot to be written by the next save for `key`.
    ///
    /// Returns the saved-layer snapshot verbatim, enough to round-trip
    /// "open → save with no edits" without losing nodes. Fresh reads are folded
    /// in by the save flow, which builds new snapshots from the captured layer
    /// and then calls [`Self::commit_saved_nodes`].
    pub fn snapshot_for_save(&self, key: &NodeKey) -> Option<NodeSnapshot> {
        self.saved.get(key).map(|saved| saved.snapshot.clone())
    }

    // ── Mutations ──────────────────────────────────────────────────────────────────────────────────────

    /// Record freshly-captured live data for a node. Subsequent calls
    /// merge field-by-field so a SNIP-only call followed by a CDI-only
    /// call leaves both fields populated.
    pub fn record_captured(&mut self, key: NodeKey, captured: CapturedNode) {
        self.touch();
        let entry = self.captured.entry(key).or_default();
        if let Some(v) = captured.snip {
            entry.snip = Some(v);
        }
        if let Some(v) = captured.pip_flags {
            entry.pip_flags = Some(v);
        }
        if let Some(v) = captured.cdi_xml {
            entry.cdi_xml = Some(v);
        }
        if let Some(mut v) = captured.tree {
            let _ = split_live_values(&mut v);
            entry.tree = Some(v);
        }
        for (k, v) in captured.config_values {
            entry.config_values.insert(k, v);
        }
    }

    /// Replace the drafts layer with the materialised documents that
    /// result from applying `deltas` to a clone of the saved layer.
    ///
    /// The saved layer is not mutated — the frontend is still the
    /// draft-layer owner per ADR-0012; this method mirrors those drafts
    /// into `LayoutState` so [`Self::effective_facilities`] /
    /// [`Self::effective_channels`] can serve merged reads.
    ///
    /// Idempotent w.r.t. any given delta set: calling with the same
    /// deltas twice produces the same `drafts` layer. Callers therefore
    /// send the *complete* current delta set on every sync (not an
    /// incremental extension) — matches the frontend's
    /// `collectDeltas()` semantics.
    pub fn sync_drafts(
        &mut self,
        deltas: &[crate::layout::types::LayoutEditDelta],
    ) -> Result<(), DraftSyncError> {
        self.touch();
        let mut facilities = self.facilities.clone();
        let mut channels = self.channels.clone();
        crate::layout::facilities::apply_facility_deltas(&mut facilities, deltas)
            .map_err(DraftSyncError::Facility)?;
        crate::layout::channels::apply_channel_deltas(&mut channels, deltas)
            .map_err(DraftSyncError::Channel)?;
        let mut layout_file = self.bowties.clone();
        crate::layout::types::apply_layout_deltas(&mut layout_file, deltas.to_vec());
        self.drafts.pending_facilities = Some(facilities);
        self.drafts.pending_channels = Some(channels);
        self.drafts.pending_node_mode_selections = Some(layout_file.node_mode_selections);
        Ok(())
    }

    /// Replace the pending configuration drafts. Callers send the complete
    /// current set on every sync, so repeating a call is idempotent.
    pub fn sync_config_drafts(&mut self, drafts: Vec<DraftEdit>) {
        self.touch();
        self.drafts.pending_config = drafts;
    }

    /// The node's configuration tree as the user currently sees it. Precedence,
    /// lowest first: saved/captured value, pending Config changes, synced config
    /// drafts.
    /// Computed on a clone; the stored tree is never mutated. Borrowed when
    /// nothing overlays the node.
    pub fn effective_config_tree(&self, key: &NodeKey) -> Option<std::borrow::Cow<'_, NodeConfigTree>> {
        use crate::layout::pending_changes::PendingChangeKind;
        let stored = self.config_tree(key)?;
        let is_this_node = |raw: &str| NodeKey::parse(raw).ok().as_ref() == Some(key);
        let offline: Vec<(u8, u32, &str)> = self
            .pending_changes
            .iter()
            .filter(|c| c.kind == PendingChangeKind::Config && c.status.is_waiting())
            .filter(|c| c.node_key.as_deref().is_some_and(is_this_node))
            .filter_map(|c| {
                let offset = c.offset.as_deref()?;
                let address = u32::from_str_radix(
                    offset.trim_start_matches("0x").trim_start_matches("0X"),
                    16,
                )
                .ok()?;
                Some((c.space?, address, c.planned_value.as_str()))
            })
            .collect();
        let drafts: Vec<&DraftEdit> =
            self.drafts.pending_config.iter().filter(|d| is_this_node(&d.node_key)).collect();
        if offline.is_empty() && drafts.is_empty() {
            return Some(std::borrow::Cow::Borrowed(stored));
        }
        let mut tree = stored.clone();
        for (space, address, planned) in offline {
            let parsed = find_leaf_at(&tree, space, address)
                .and_then(|leaf| crate::sync::field_meta::string_to_config_value(planned, leaf));
            if let Some(value) = parsed {
                crate::node_tree::update_leaf_value(&mut tree, space, address, value);
            }
        }
        for draft in drafts {
            crate::node_tree::update_leaf_value(&mut tree, draft.space, draft.address, draft.value.clone());
        }
        // A change staged before its field was excluded must not value it.
        let _ = split_live_values(&mut tree);
        Some(std::borrow::Cow::Owned(tree))
    }

    /// Drop the drafts layer. Called after save (drafts have been folded
    /// into the saved layer + written to disk) and on frontend Discard.
    pub fn clear_drafts(&mut self) {
        self.touch();
        self.drafts = DraftLayer::default();
    }

    // ── Lifecycle (informational; no persisted-data effect) ────────────────

    /// Note that `key` is currently answering on the bus. Slice 1 stores
    /// nothing — included so callers can wire the call site now.
    pub fn note_node_present_on_bus(&mut self, _key: NodeKey, _alias: u16) {
        // Reserved for slice 2+: track live presence for UI status.
    }

    pub fn note_node_off_bus(&mut self, _key: &NodeKey) {
        // Reserved for slice 2+.
    }

    // ── Mutating helpers for slice-2 expansion ─────────────────────────────

    /// Direct mutable access to the saved bowties document for callers
    /// applying layout deltas. Slice 2 will replace this with a higher-
    /// level `apply_layout_deltas` method that owns the merge.
    pub fn bowties_mut(&mut self) -> &mut LayoutFile {
        self.touch();
        &mut self.bowties
    }

    pub fn facilities_mut(&mut self) -> &mut FacilitiesDocument {
        self.touch();
        &mut self.facilities
    }

    pub fn channels_mut(&mut self) -> &mut ChannelsDocument {
        self.touch();
        &mut self.channels
    }

    pub fn set_pending_changes(&mut self, changes: Vec<PendingChange>) {
        self.touch();
        self.pending_changes = changes;
    }

    /// Insert a Pending Change, or reset the existing row for the same target
    /// to Pending with the new planned value (keeping its id). Returns the
    /// id of the row that now holds the change.
    pub fn upsert_pending_change(&mut self, change: PendingChange) -> String {
        self.touch();
        if let Some(existing) = self
            .pending_changes
            .iter_mut()
            .find(|c| crate::sync::changes::same_change_target(c, &change))
        {
            existing.planned_value = change.planned_value;
            existing.updated_at = change.updated_at;
            existing.status = crate::layout::pending_changes::PendingChangeStatus::Pending;
            existing.error = None;
            existing.origin = change.origin;
            existing.change_id.clone()
        } else {
            let id = change.change_id.clone();
            self.pending_changes.push(change);
            id
        }
    }

    /// Remove the rows whose ids are in `ids`; returns how many were removed.
    pub fn remove_pending_changes(&mut self, ids: &std::collections::HashSet<String>) -> usize {
        self.touch();
        crate::sync::changes::remove_changes_by_id(&mut self.pending_changes, ids)
    }

    /// Apply a writer's per-row results: replace each row in `updated` that is
    /// still present (matched by id), then remove the `cleared` rows. Returns
    /// the number of rows left.
    pub fn apply_pending_row_results(
        &mut self,
        updated: Vec<PendingChange>,
        cleared: &std::collections::HashSet<String>,
    ) -> usize {
        self.touch();
        for next in updated {
            if let Some(row) = self.pending_changes.iter_mut().find(|r| r.change_id == next.change_id) {
                *row = next;
            }
        }
        self.remove_pending_changes(cleared);
        self.pending_changes.len()
    }

    /// Record protocol-discovered role classifications.
    /// Called by catalog rebuild sites. Merges into the accumulated set
    /// (last-write-wins per key). Cleared after save.
    pub fn record_discovered_roles(
        &mut self,
        roles: BTreeMap<String, crate::layout::types::RoleClassification>,
    ) {
        self.touch();
        for (key, rc) in roles {
            self.discovered_roles.insert(key, rc);
        }
    }

    /// Protocol-discovered role classifications accumulated since last save.
    pub fn discovered_roles(&self) -> &BTreeMap<String, crate::layout::types::RoleClassification> {
        &self.discovered_roles
    }

    /// Clear accumulated discovered roles (called after save).
    pub fn clear_discovered_roles(&mut self) {
        self.touch();
        self.discovered_roles.clear();
    }
}

/// Layout values as snapshot strings, keyed by space and address.
fn values_by_address(values: &LayoutValues) -> HashMap<(Option<u8>, Option<&str>), &str> {
    values
        .entries()
        .iter()
        .map(|e| ((e.leaf.space, e.leaf.offset.as_deref()), e.leaf.value.as_str()))
        .collect()
}

fn find_leaf_at(tree: &NodeConfigTree, space: u8, address: u32) -> Option<&LeafNode> {
    fn walk(nodes: &[ConfigNode], space: u8, address: u32) -> Option<&LeafNode> {
        nodes.iter().find_map(|node| match node {
            ConfigNode::Leaf(l) if l.space == space && l.address == address => Some(l),
            ConfigNode::Leaf(_) => None,
            ConfigNode::Group(g) => walk(&g.children, space, address),
        })
    }
    tree.segments.iter().find_map(|s| walk(&s.children, space, address))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node_tree::ConfigValue;
    use crate::layout::node_snapshot::{
        CaptureStatus, CdiReference, NodeSnapshot, NodeSnapshotLifecycle, SnipSnapshot,
    };
    use lcc_rs::NodeID;
    use std::collections::BTreeMap;

    fn dummy_snip() -> SnipSnapshot {
        SnipSnapshot {
            user_name: String::new(),
            user_description: String::new(),
            manufacturer_name: "Acme".to_string(),
            model_name: "Widget".to_string(),
        }
    }

    fn dummy_cdi_ref() -> CdiReference {
        CdiReference {
            cache_key: "Acme_Widget".to_string(),
            version: "1.0".to_string(),
            fingerprint: "abc123".to_string(),
        }
    }

    fn live_snapshot(canonical_id: &str) -> NodeSnapshot {
        let node_id = NodeID::from_hex_string(canonical_id).expect("valid node id");
        NodeSnapshot {
            node_key: canonical_id.to_string(),
            node_id: Some(node_id),
            profile_stem: None,
            lifecycle: NodeSnapshotLifecycle::Persisted,
            captured_at: "2026-06-28T00:00:00Z".to_string(),
            capture_status: CaptureStatus::Complete,
            missing: Vec::new(),
            snip: dummy_snip(),
            cdi_ref: dummy_cdi_ref(),
            config: BTreeMap::new(),
            producer_identified_events: Vec::new(),
        }
    }

    fn loaded_with(snapshots: Vec<NodeSnapshot>) -> LayoutDirectoryReadData {
        LayoutDirectoryReadData {
            manifest: LayoutManifest {
                schema_version: 4,
                layout_id: "test".to_string(),
                captured_at: "2026-06-28T00:00:00Z".to_string(),
                last_saved_at: "2026-06-28T00:00:00Z".to_string(),
                active_mode: "offline_file".to_string(),
                match_thresholds: Default::default(),
                connections: Vec::new(),
            },
            node_snapshots: snapshots,
            bowties: LayoutFile::default(),
            pending_changes: Vec::new(),
            recovery_occurred: false,
            channels: ChannelsDocument::default(),
            facilities: FacilitiesDocument::default(),
            load_warnings: Vec::new(),
            panel_migration: None,
        }
    }

    #[test]
    fn from_loaded_indexes_every_snapshot_by_node_key() {
        let snapshots = vec![
            live_snapshot("0201570002D9"),
            live_snapshot("020157100997"),
            live_snapshot("06010000E427"),
        ];
        let loaded = loaded_with(snapshots);

        let state = LayoutState::from_loaded(
            PathBuf::from("/tmp/test-layout"),
            loaded,
            HashMap::new(),
            HashMap::new(),
        );

        let mut keys: Vec<String> = state
            .persisted_node_keys()
            .map(|k| k.to_string())
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            vec![
                "0201570002D9".to_string(),
                "020157100997".to_string(),
                "06010000E427".to_string(),
            ]
        );
    }

    #[test]
    fn snapshot_for_save_round_trips_each_persisted_node() {
        // The slice-1 invariant: if we open a layout and immediately ask
        // `snapshot_for_save` for every persisted key, we get back the
        // same snapshots we loaded — no nodes silently dropped.
        let snapshots = vec![
            live_snapshot("0201570002D9"),
            live_snapshot("020157100997"),
        ];
        let expected: Vec<String> = snapshots.iter().map(|s| s.node_key.clone()).collect();
        let loaded = loaded_with(snapshots);

        let state = LayoutState::from_loaded(
            PathBuf::from("/tmp/test-layout"),
            loaded,
            HashMap::new(),
            HashMap::new(),
        );

        let mut round_tripped: Vec<String> = state
            .persisted_node_keys()
            .map(|k| {
                state
                    .snapshot_for_save(k)
                    .expect("persisted key has a snapshot")
                    .node_key
            })
            .collect();
        round_tripped.sort();
        let mut expected_sorted = expected;
        expected_sorted.sort();
        assert_eq!(round_tripped, expected_sorted);
    }

    #[test]
    fn cdi_xml_prefers_captured_over_saved() {
        let key = NodeKey::parse("0201570002D9").unwrap();
        let mut saved_cdi = HashMap::new();
        saved_cdi.insert(key, "<cdi version=\"saved\"/>".to_string());

        let mut state = LayoutState::from_loaded(
            PathBuf::from("/tmp"),
            loaded_with(vec![live_snapshot("0201570002D9")]),
            saved_cdi,
            HashMap::new(),
        );

        assert_eq!(state.cdi_xml(&key), Some("<cdi version=\"saved\"/>"));

        state.record_captured(
            key,
            CapturedNode {
                cdi_xml: Some("<cdi version=\"fresh\"/>".to_string()),
                ..Default::default()
            },
        );
        assert_eq!(state.cdi_xml(&key), Some("<cdi version=\"fresh\"/>"));
    }

    #[test]
    fn record_captured_merges_fields_across_calls() {
        let key = NodeKey::parse("0201570002D9").unwrap();
        let mut state = LayoutState::from_loaded(
            PathBuf::from("/tmp"),
            loaded_with(vec![live_snapshot("0201570002D9")]),
            HashMap::new(),
            HashMap::new(),
        );

        state.record_captured(
            key,
            CapturedNode {
                cdi_xml: Some("<cdi/>".to_string()),
                ..Default::default()
            },
        );
        state.record_captured(
            key,
            CapturedNode {
                snip: Some(lcc_rs::SNIPData {
                    manufacturer: "Acme".to_string(),
                    model: "Widget".to_string(),
                    hardware_version: String::new(),
                    software_version: "2.0".to_string(),
                    user_name: String::new(),
                    user_description: String::new(),
                }),
                ..Default::default()
            },
        );

        let captured = state.captured_node(&key).expect("captured present");
        assert_eq!(captured.cdi_xml.as_deref(), Some("<cdi/>"));
        assert_eq!(
            captured.snip.as_ref().map(|s| s.software_version.as_str()),
            Some("2.0")
        );
    }

    // ── Slice 2 behavior pins ──────────────────────────────────────────────
    //
    // R1 (open → reconnect → save with no edits silently dropped 4/5 nodes):
    // after `from_loaded` with the per-node CDI map populated, every persisted
    // node has a non-`None` `cdi_xml` lookup. `proxy_snapshot_data` in src-tauri
    // composes this with `proxy.cdi.is_none()` to produce a `Some(len)` for the
    // snapshot fingerprint. Without this guarantee, `cdi_ref.fingerprint`
    // becomes `"missing"` and the legacy `.retain` drops the snapshot at save.

    #[test]
    fn r1_every_persisted_node_resolves_cdi_xml_after_open() {
        let snapshots = vec![
            live_snapshot("0201570002D9"),
            live_snapshot("020157100997"),
            live_snapshot("06010000E427"),
            live_snapshot("060300000033"),
            live_snapshot("0900990501C0"),
        ];
        let mut cdi_map = HashMap::new();
        for snap in &snapshots {
            let key = NodeKey::parse(&snap.node_key).unwrap();
            cdi_map.insert(key, format!("<cdi name=\"{}\"/>", snap.node_key));
        }

        let state = LayoutState::from_loaded(
            PathBuf::from("/tmp/layout-r1"),
            loaded_with(snapshots),
            cdi_map,
            HashMap::new(),
        );

        for key in state.persisted_node_keys() {
            assert!(
                state.cdi_xml(key).is_some(),
                "every persisted node must resolve CDI XML after open; missing for {}",
                key,
            );
            assert!(
                state.cdi_xml(key).unwrap().len() > 0,
                "resolved CDI XML must be non-empty for {}",
                key,
            );
        }
    }

    // R2 (newly-added Tower-LCC dropped because proxy.cdi was None after the
    // bus successfully downloaded CDI): when `record_captured` is called with
    // CDI XML for a node not yet in the saved layer, `cdi_xml` resolves to the
    // captured bytes. This is the mechanism that lets the save path pick up
    // newly-added nodes even when the proxy has lost the data.

    #[test]
    fn r2_captured_cdi_resolves_for_unsaved_node() {
        let key = NodeKey::parse("0201570002D9").unwrap();
        // Start with NO saved nodes — Tower-LCC is freshly added.
        let mut state = LayoutState::from_loaded(
            PathBuf::from("/tmp/layout-r2"),
            loaded_with(Vec::new()),
            HashMap::new(),
            HashMap::new(),
        );
        assert!(
            state.cdi_xml(&key).is_none(),
            "no data anywhere yet",
        );

        // Simulate: CDI download for Tower-LCC completed, src-tauri called
        // record_captured.
        state.record_captured(
            key,
            CapturedNode {
                cdi_xml: Some(
                    "<cdi><identification><manufacturer>Tower</manufacturer></identification></cdi>"
                        .to_string(),
                ),
                ..Default::default()
            },
        );

        let resolved = state.cdi_xml(&key).expect("captured CDI must resolve");
        assert!(
            resolved.contains("Tower"),
            "captured CDI bytes must round-trip through cdi_xml lookup",
        );
    }

    // ── Draft-layer sync (Spec 018 / S6 bugfix: bowtie composition seam) ───
    //
    // `LayoutState.drafts` was sketched by ADR-0015 for exactly this class
    // of read: frontend edits that haven't been saved yet, but that a
    // backend read path (bowtie composition, offline catalog rebuild)
    // needs to see. `sync_drafts` materialises the pending documents
    // from the saved layer + the frontend's collected deltas;
    // `effective_facilities` / `effective_channels` serve the merged
    // view. Save then folds drafts into `saved` and calls `clear_drafts`.

    fn empty_state() -> LayoutState {
        LayoutState::from_loaded(
            PathBuf::from("/tmp/draft-sync"),
            loaded_with(Vec::new()),
            HashMap::new(),
            HashMap::new(),
        )
    }

    fn add_facility_delta(facility_id: &str, name: &str) -> crate::layout::types::LayoutEditDelta {
        crate::layout::types::LayoutEditDelta::AddFacility {
            facility: crate::layout::facilities::Facility {
                facility_id: facility_id.to_string(),
                template_id: "panel".to_string(),
                name: name.to_string(),
                slot_bindings: BTreeMap::from([
                    ("lamps".to_string(), Vec::new()),
                ]),
                block_signals: None,
                panel: None,
            },
        }
    }

    #[test]
    fn relocate_moves_root_and_layout_id_and_keeps_everything_else() {
        let mut state = LayoutState::from_loaded(
            PathBuf::from("/tmp/original"),
            loaded_with(vec![live_snapshot("0201570002D9")]),
            HashMap::new(),
            HashMap::new(),
        );
        state
            .sync_drafts(&[add_facility_delta("fac-1", "Block 5")])
            .expect("sync");
        let before = state.clone();

        state.relocate(PathBuf::from("/tmp/renamed"), "renamed".to_string());

        assert_eq!(state.root(), Path::new("/tmp/renamed"));
        assert_eq!(state.manifest().layout_id, "renamed");
        assert!(state.revision() > before.revision());
        assert_eq!(state.instance_id(), before.instance_id());

        // With root, layoutId and revision put back, nothing else differs.
        let mut undone = state.clone();
        undone.root = before.root.clone();
        undone.manifest.layout_id = before.manifest.layout_id.clone();
        undone.revision = before.revision;
        assert_eq!(format!("{undone:?}"), format!("{before:?}"));
    }

    #[test]
    fn effective_facilities_falls_back_to_saved_when_no_drafts() {
        let state = empty_state();
        assert!(state.effective_facilities().facilities.is_empty());
        assert!(std::ptr::eq(
            state.effective_facilities(),
            state.facilities(),
        ));
    }

    #[test]
    fn sync_drafts_materialises_pending_facilities_from_saved_plus_deltas() {
        let mut state = empty_state();
        assert!(state.effective_facilities().facilities.is_empty());

        state
            .sync_drafts(&[add_facility_delta("fac-1", "Block 5")])
            .expect("sync_drafts succeeds");

        // saved untouched — the drafts path never mutates the saved layer.
        assert!(state.facilities().facilities.is_empty());
        // effective view carries the pending facility.
        assert_eq!(state.effective_facilities().facilities.len(), 1);
        assert_eq!(
            state.effective_facilities().facilities[0].facility_id,
            "fac-1"
        );
    }

    #[test]
    fn sync_drafts_is_idempotent_for_the_same_delta_set() {
        let mut state = empty_state();
        state
            .sync_drafts(&[add_facility_delta("fac-1", "Block 5")])
            .expect("first sync");
        state
            .sync_drafts(&[add_facility_delta("fac-1", "Block 5")])
            .expect("second sync with same deltas");
        // Each sync starts from `saved` and re-applies — no double-append.
        assert_eq!(state.effective_facilities().facilities.len(), 1);
    }

    #[test]
    fn sync_drafts_replaces_previous_pending_view() {
        let mut state = empty_state();
        state
            .sync_drafts(&[add_facility_delta("fac-1", "Block 5")])
            .expect("first sync");
        // Frontend then discards fac-1 and adds fac-2 instead. It resends
        // its full current delta set (which no longer contains fac-1).
        state
            .sync_drafts(&[add_facility_delta("fac-2", "Block 7")])
            .expect("second sync with a different set");
        let ids: Vec<&str> = state
            .effective_facilities()
            .facilities
            .iter()
            .map(|f| f.facility_id.as_str())
            .collect();
        assert_eq!(ids, vec!["fac-2"]);
    }

    #[test]
    fn effective_node_mode_selections_apply_unsaved_set_and_clear_deltas_over_saved() {
        use crate::layout::types::LayoutEditDelta as D;
        let key = NodeKey::parse("0201570002D9").unwrap();
        let mut state = empty_state();
        state.bowties_mut().node_mode_selections.insert(
            "0201570002D9".to_string(),
            BTreeMap::from([("a".to_string(), "bod4".to_string()), ("b".to_string(), "x".to_string())]),
        );
        assert_eq!(state.effective_node_mode_selections(&key).get("a").map(String::as_str), Some("bod4"));

        state
            .sync_drafts(&[
                D::SetNodeModeSelection {
                    node_key: "0201570002D9".to_string(),
                    mode_id: "a".to_string(),
                    variant_id: "bod8".to_string(),
                },
                D::ClearNodeModeSelection { node_key: "0201570002D9".to_string(), mode_id: "b".to_string() },
            ])
            .unwrap();
        let effective = state.effective_node_mode_selections(&key);
        assert_eq!(effective, BTreeMap::from([("a".to_string(), "bod8".to_string())]));
        // The saved layer is untouched.
        assert_eq!(state.bowties().node_mode_selections["0201570002D9"].len(), 2);

        state.clear_drafts();
        assert_eq!(state.effective_node_mode_selections(&key).len(), 2);
    }

    #[test]
    fn clear_drafts_drops_pending_view_back_to_saved() {
        let mut state = empty_state();
        state
            .sync_drafts(&[add_facility_delta("fac-1", "Block 5")])
            .expect("sync");
        assert_eq!(state.effective_facilities().facilities.len(), 1);
        state.clear_drafts();
        assert!(state.effective_facilities().facilities.is_empty());
        assert!(std::ptr::eq(
            state.effective_facilities(),
            state.facilities(),
        ));
    }

    // ── Config tree mutation API ──────────────────────────────────────────

    fn minimal_tree(node_id: &str) -> NodeConfigTree {
        NodeConfigTree {
            node_id: node_id.to_string(),
            identity: None,
            connector_profile: None,
            connector_profile_warning: None,
            unknown_variants: Vec::new(),
            profile_applied: false,
            segments: Vec::new(),
        }
    }

    #[test]
    fn set_config_tree_stores_in_captured_layer() {
        let key = NodeKey::parse("0201570002D9").unwrap();
        let mut state = LayoutState::from_loaded(
            PathBuf::from("/tmp"),
            loaded_with(vec![live_snapshot("0201570002D9")]),
            HashMap::new(),
            HashMap::new(),
        );

        // Initially no tree.
        assert!(state.config_tree(&key).is_none());

        state.set_config_tree(key, minimal_tree("02.01.57.00.02.D9"));

        // Now config_tree returns it via captured-over-saved precedence.
        let tree = state.config_tree(&key).expect("tree stored");
        assert_eq!(tree.node_id, "02.01.57.00.02.D9");
    }

    // ── Effective configuration (saved < pending offline < config drafts) ──

    const CFG_NODE: &str = "0201570002D9";
    const CFG_SPACE: u8 = 253;
    const CFG_ADDR: u32 = 100;

    fn int_leaf_tree(committed: i64) -> NodeConfigTree {
        use crate::node_tree::{ConfigNode, SegmentNode};
        use crate::sync::field_meta::{field_meta_to_leaf, FieldMeta};
        let mut leaf = field_meta_to_leaf(
            &FieldMeta {
                leaf_type: crate::node_tree::LeafType::Int,
                size: 1,
                field_label: String::new(),
            },
            CFG_SPACE,
            CFG_ADDR,
        );
        leaf.name = "Mast Processing".to_string();
        leaf.value = Some(ConfigValue::Int { value: committed });
        let mut tree = minimal_tree("02.01.57.00.02.D9");
        tree.segments.push(SegmentNode {
            name: "Rule to Aspect".to_string(),
            description: None,
            origin: 0,
            space: CFG_SPACE,
            children: vec![ConfigNode::Leaf(leaf)],
        });
        tree
    }

    fn cfg_state(committed: i64) -> LayoutState {
        let key = NodeKey::parse(CFG_NODE).unwrap();
        LayoutState::from_loaded(
            PathBuf::from("/tmp"),
            loaded_with(vec![live_snapshot(CFG_NODE)]),
            HashMap::new(),
            HashMap::from([(key, int_leaf_tree(committed))]),
        )
    }

    fn cfg_draft(node: &str, value: i64) -> crate::signaling::slots::DraftEdit {
        crate::signaling::slots::DraftEdit {
            node_key: node.to_string(),
            space: CFG_SPACE,
            address: CFG_ADDR,
            value: ConfigValue::Int { value },
        }
    }

    fn offline_cfg(
        node: &str,
        planned: &str,
        status: crate::layout::pending_changes::PendingChangeStatus,
    ) -> PendingChange {
        PendingChange {
            change_id: format!("c-{planned}-{status:?}"),
            kind: crate::layout::pending_changes::PendingChangeKind::Config,
            node_key: Some(node.to_string()),
            space: Some(CFG_SPACE),
            offset: Some("0x00000064".to_string()),
            baseline_value: "1".to_string(),
            planned_value: planned.to_string(),
            status,
            error: None,
            updated_at: "2026-06-28T00:00:00Z".to_string(),
            origin: None,
        }
    }

    fn effective_int(state: &LayoutState, node: &str) -> Option<i64> {
        let key = NodeKey::parse(node).unwrap();
        let tree = state.effective_config_tree(&key)?;
        let leaf = match &tree.segments[0].children[0] {
            crate::node_tree::ConfigNode::Leaf(l) => l,
            _ => unreachable!(),
        };
        match leaf.value.as_ref() {
            Some(ConfigValue::Int { value }) => Some(*value),
            _ => None,
        }
    }

    #[test]
    fn effective_config_draft_overrides_saved_without_mutating_stored_tree() {
        let mut state = cfg_state(1);
        state.sync_config_drafts(vec![cfg_draft(CFG_NODE, 0)]);
        assert_eq!(effective_int(&state, CFG_NODE), Some(0));
        let key = NodeKey::parse(CFG_NODE).unwrap();
        match &state.config_tree(&key).unwrap().segments[0].children[0] {
            crate::node_tree::ConfigNode::Leaf(l) => assert_eq!(l.value, Some(ConfigValue::Int { value: 1 })),
            _ => unreachable!(),
        }
        // Idempotent: the same set again yields the same view.
        state.sync_config_drafts(vec![cfg_draft(CFG_NODE, 0)]);
        assert_eq!(effective_int(&state, CFG_NODE), Some(0));
    }

    #[test]
    fn effective_config_pending_change_overrides_saved_and_drafts_override_it() {
        use crate::layout::pending_changes::PendingChangeStatus;
        let mut state = cfg_state(1);
        state.set_pending_changes(vec![offline_cfg(CFG_NODE, "0", PendingChangeStatus::Pending)]);
        assert_eq!(effective_int(&state, CFG_NODE), Some(0));
        state.sync_config_drafts(vec![cfg_draft(CFG_NODE, 2)]);
        assert_eq!(effective_int(&state, CFG_NODE), Some(2));
    }

    #[test]
    fn effective_config_keeps_showing_the_planned_value_of_failed_and_conflict_rows() {
        use crate::layout::pending_changes::PendingChangeStatus;
        for status in [PendingChangeStatus::Failed, PendingChangeStatus::Conflict] {
            let mut state = cfg_state(1);
            state.set_pending_changes(vec![offline_cfg(CFG_NODE, "0", status.clone())]);
            assert_eq!(effective_int(&state, CFG_NODE), Some(0), "{status:?}");
        }
    }

    #[test]
    fn effective_config_ignores_applied_and_other_node_changes() {
        use crate::layout::pending_changes::PendingChangeStatus;
        let mut state = cfg_state(1);
        state.set_pending_changes(vec![
            offline_cfg(CFG_NODE, "0", PendingChangeStatus::Applied),
            offline_cfg("020157100997", "7", PendingChangeStatus::Pending),
        ]);
        state.sync_config_drafts(vec![cfg_draft("020157100997", 9)]);
        assert_eq!(effective_int(&state, CFG_NODE), Some(1));
    }

    // ── Captured dispositions (Spec 022 S4) ───────────────────────────────

    fn disposition_state() -> (LayoutState, NodeKey) {
        use crate::layout::pending_changes::{DispositionStatus, PendingChangeDisposition, PendingChangeStatus};
        let key = NodeKey::parse(CFG_NODE).unwrap();
        let mut state = cfg_state(1);
        let a = offline_cfg(CFG_NODE, "5", PendingChangeStatus::Pending);
        let b = offline_cfg(CFG_NODE, "6", PendingChangeStatus::Pending);
        let untouched = offline_cfg("020157100997", "7", PendingChangeStatus::Pending);
        state.set_pending_changes(vec![a.clone(), b.clone(), untouched]);
        let _ = state.install_reread(
            &key,
            int_leaf_tree(1),
            "2026-12-16T00:00:00Z",
            vec![
                PendingChangeDisposition {
                    change_id: a.change_id,
                    status: DispositionStatus::AlreadyApplied,
                    reason: None,
                },
                PendingChangeDisposition {
                    change_id: b.change_id,
                    status: DispositionStatus::Conflict,
                    reason: Some("changed on the node to 9".to_string()),
                },
            ],
        );
        (state, key)
    }

    #[test]
    fn dispositions_overlay_effective_rows_and_count_as_unsaved_capture() {
        use crate::layout::pending_changes::PendingChangeStatus;
        let (state, key) = disposition_state();
        // Tree values equal the saved tree, yet the capture is unsaved.
        assert!(state.has_unsaved_capture(&key));
        let rows = state.effective_pending_changes();
        assert_eq!(rows[0].status, PendingChangeStatus::AlreadyApplied);
        assert_eq!(rows[1].status, PendingChangeStatus::Conflict);
        assert_eq!(rows[1].error.as_deref(), Some("changed on the node to 9"));
        assert_eq!(rows[2].status, PendingChangeStatus::Pending);
        // Saved rows are untouched.
        assert!(state.pending_changes().iter().all(|r| r.status == PendingChangeStatus::Pending));
        // Save persists everything except AlreadyApplied rows.
        let to_save = state.pending_changes_to_save();
        assert_eq!(to_save.len(), 2);
        assert!(to_save.iter().all(|r| r.status != PendingChangeStatus::AlreadyApplied));
    }

    #[test]
    fn confirmed_write_keeps_dispositions() {
        let (mut state, key) = disposition_state();
        state.apply_confirmed_write(&key, CFG_SPACE, CFG_ADDR, ConfigValue::Int { value: 3 }, None);
        assert_eq!(state.captured_node(&key).unwrap().dispositions.len(), 2);
    }

    #[test]
    fn discard_drops_dispositions_so_effective_rows_equal_saved_rows() {
        let (mut state, key) = disposition_state();
        state.discard_unsaved_captures();
        assert!(!state.has_unsaved_capture(&key));
        let saved: Vec<_> = state.pending_changes().iter().map(|r| (r.change_id.clone(), r.status.clone(), r.error.clone())).collect();
        let effective: Vec<_> = state.effective_pending_changes().iter().map(|r| (r.change_id.clone(), r.status.clone(), r.error.clone())).collect();
        assert_eq!(saved, effective);
    }

    #[test]
    fn commit_dispositions_folds_into_saved_rows_and_clears_them() {
        use crate::layout::pending_changes::PendingChangeStatus;
        let (mut state, key) = disposition_state();
        state.commit_dispositions();
        assert!(state.captured_node(&key).unwrap().dispositions.is_empty());
        let rows = state.pending_changes();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].status, PendingChangeStatus::Conflict);
        assert_eq!(rows[0].error.as_deref(), Some("changed on the node to 9"));
        assert_eq!(state.effective_pending_changes().len(), 2);
    }

    #[test]
    fn upsert_pending_change_resets_same_target_row_to_pending_and_keeps_its_id() {
        use crate::layout::pending_changes::PendingChangeStatus;
        let mut state = cfg_state(1);
        let mut existing = offline_cfg(CFG_NODE, "0", PendingChangeStatus::Skipped);
        existing.error = Some("refused".to_string());
        let existing_id = existing.change_id.clone();
        state.set_pending_changes(vec![existing]);

        let incoming = offline_cfg(CFG_NODE, "3", PendingChangeStatus::Pending);
        let id = state.upsert_pending_change(incoming);

        assert_eq!(id, existing_id);
        assert_eq!(state.pending_changes().len(), 1);
        let row = &state.pending_changes()[0];
        assert_eq!(row.planned_value, "3");
        assert_eq!(row.status, PendingChangeStatus::Pending);
        assert_eq!(row.error, None);
    }

    #[test]
    fn upsert_pending_change_takes_the_incoming_origin_so_a_hand_edit_clears_it() {
        use crate::layout::pending_changes::{PendingChangeOrigin, PendingChangeStatus};
        let mut state = cfg_state(1);
        let mut existing = offline_cfg(CFG_NODE, "0", PendingChangeStatus::Pending);
        existing.origin = Some(PendingChangeOrigin { facility_id: "fac-1".to_string() });
        state.set_pending_changes(vec![existing]);

        state.upsert_pending_change(offline_cfg(CFG_NODE, "3", PendingChangeStatus::Pending));
        assert_eq!(state.pending_changes()[0].origin, None);

        let mut staged = offline_cfg(CFG_NODE, "4", PendingChangeStatus::Pending);
        staged.origin = Some(PendingChangeOrigin { facility_id: "fac-2".to_string() });
        state.upsert_pending_change(staged);
        assert_eq!(
            state.pending_changes()[0].origin,
            Some(PendingChangeOrigin { facility_id: "fac-2".to_string() })
        );
    }

    #[test]
    fn upsert_pending_change_appends_when_target_is_new() {
        use crate::layout::pending_changes::PendingChangeStatus;
        let mut state = cfg_state(1);
        state.set_pending_changes(vec![offline_cfg(CFG_NODE, "0", PendingChangeStatus::Pending)]);

        let incoming = offline_cfg("020157100997", "7", PendingChangeStatus::Pending);
        let incoming_id = incoming.change_id.clone();
        let id = state.upsert_pending_change(incoming);

        assert_eq!(id, incoming_id);
        assert_eq!(state.pending_changes().len(), 2);
    }

    #[test]
    fn remove_pending_changes_drops_only_the_named_rows() {
        use crate::layout::pending_changes::PendingChangeStatus;
        let mut state = cfg_state(1);
        let keep = offline_cfg(CFG_NODE, "0", PendingChangeStatus::Pending);
        let drop_a = offline_cfg(CFG_NODE, "1", PendingChangeStatus::Applied);
        let drop_b = offline_cfg("020157100997", "7", PendingChangeStatus::Pending);
        let ids: std::collections::HashSet<String> =
            [drop_a.change_id.clone(), drop_b.change_id.clone(), "unknown".to_string()].into();
        let keep_id = keep.change_id.clone();
        state.set_pending_changes(vec![keep, drop_a, drop_b]);

        let removed = state.remove_pending_changes(&ids);

        assert_eq!(removed, 2);
        assert_eq!(state.pending_changes().len(), 1);
        assert_eq!(state.pending_changes()[0].change_id, keep_id);
    }

    #[test]
    fn apply_pending_row_results_replaces_updated_rows_and_removes_cleared_ones() {
        use crate::layout::pending_changes::PendingChangeStatus;
        let mut state = cfg_state(1);
        let untouched = offline_cfg(CFG_NODE, "0", PendingChangeStatus::Pending);
        let refused = offline_cfg(CFG_NODE, "1", PendingChangeStatus::Pending);
        let done = offline_cfg(CFG_NODE, "2", PendingChangeStatus::Pending);
        let mut refused_after = refused.clone();
        refused_after.status = PendingChangeStatus::Conflict;
        refused_after.error = Some("The board kept 5".to_string());
        let cleared: std::collections::HashSet<String> = [done.change_id.clone()].into();
        state.set_pending_changes(vec![untouched.clone(), refused, done]);

        let remaining = state.apply_pending_row_results(vec![refused_after], &cleared);

        assert_eq!(remaining, 2);
        let rows = state.pending_changes();
        assert_eq!(rows[0].change_id, untouched.change_id);
        assert_eq!(rows[0].status, PendingChangeStatus::Pending);
        assert_eq!(rows[1].status, PendingChangeStatus::Conflict);
        assert_eq!(rows[1].error.as_deref(), Some("The board kept 5"));
    }

    #[test]
    fn clear_drafts_drops_config_drafts() {
        let mut state = cfg_state(1);
        state.sync_config_drafts(vec![cfg_draft(CFG_NODE, 0)]);
        state.clear_drafts();
        assert_eq!(effective_int(&state, CFG_NODE), Some(1));
    }

    // ── Captured layer contract (Spec 022 S3) ──────────────────────────────

    fn cfg_key() -> NodeKey {
        NodeKey::parse(CFG_NODE).unwrap()
    }

    fn read_values(value: u8) -> crate::memory_image::MemoryImage {
        let mut image = crate::memory_image::MemoryImage::default();
        image.insert(CFG_SPACE, CFG_ADDR, &[value]);
        image
    }

    fn read_tree(value: u8) -> NodeConfigTree {
        let mut tree = int_leaf_tree(0);
        crate::node_tree::merge_config_values_by_space(&mut tree, &read_values(value));
        tree
    }

    fn tree_int(tree: &NodeConfigTree) -> Option<i64> {
        match &tree.segments[0].children[0] {
            crate::node_tree::ConfigNode::Leaf(l) => match l.value.as_ref() {
                Some(ConfigValue::Int { value }) => Some(*value),
                _ => None,
            },
            _ => unreachable!(),
        }
    }

    fn saved_int(state: &LayoutState) -> Option<i64> {
        tree_int(state.saved_node(&cfg_key()).unwrap().tree.as_ref().unwrap())
    }

    fn captured_int(state: &LayoutState) -> Option<i64> {
        tree_int(state.captured_node(&cfg_key()).unwrap().tree.as_ref().unwrap())
    }

    #[test]
    fn first_read_into_node_without_saved_entry_is_captured_but_not_unsaved() {
        let mut state = empty_state();
        let _ = state.install_read_tree(&cfg_key(), read_tree(7), "2026-12-13T10:00:00Z");

        assert!(!state.has_unsaved_capture(&cfg_key()));
        assert_eq!(captured_int(&state), Some(7));
        assert_eq!(
            state.captured_node(&cfg_key()).unwrap().captured_at.as_deref(),
            Some("2026-12-13T10:00:00Z")
        );
    }

    #[test]
    fn read_of_identical_values_into_saved_node_is_not_unsaved_and_leaves_saved_tree_alone() {
        let mut state = cfg_state(1);
        let _ = state.install_read_tree(&cfg_key(), read_tree(1), "2026-12-13T10:00:00Z");

        assert!(!state.has_unsaved_capture(&cfg_key()));
        assert_eq!(saved_int(&state), Some(1));
        assert_eq!(captured_int(&state), Some(1));
        assert!(state.captured_node(&cfg_key()).unwrap().captured_at.is_some());
    }

    #[test]
    fn read_of_differing_value_into_saved_node_is_unsaved_and_saved_tree_keeps_old_value() {
        let mut state = cfg_state(1);
        let _ = state.install_read_tree(&cfg_key(), read_tree(9), "2026-12-13T10:00:00Z");

        assert!(state.has_unsaved_capture(&cfg_key()));
        assert_eq!(saved_int(&state), Some(1));
        assert_eq!(captured_int(&state), Some(9));
        assert_eq!(tree_int(state.config_tree(&cfg_key()).unwrap()), Some(9));
    }

    fn cfg_state_with_baseline(committed: i64) -> LayoutState {
        use crate::layout::node_snapshot::{SnapshotLeafValue, SnapshotValueNode};
        let mut snapshot = live_snapshot(CFG_NODE);
        snapshot.config.insert(
            "mast".to_string(),
            SnapshotValueNode::Leaf(SnapshotLeafValue {
                value: committed.to_string(),
                space: Some(CFG_SPACE),
                offset: Some("0x00000064".to_string()),
            }),
        );
        LayoutState::from_loaded(
            PathBuf::from("/tmp"),
            loaded_with(vec![snapshot]),
            HashMap::new(),
            HashMap::from([(cfg_key(), int_leaf_tree(committed))]),
        )
    }

    fn two_leaf_tree(first: i64, second: i64) -> NodeConfigTree {
        let mut tree = int_leaf_tree(first);
        let mut extra = match &tree.segments[0].children[0] {
            crate::node_tree::ConfigNode::Leaf(l) => l.clone(),
            _ => unreachable!(),
        };
        extra.address = CFG_ADDR + 1;
        extra.value = Some(ConfigValue::Int { value: second });
        tree.segments[0].children.push(crate::node_tree::ConfigNode::Leaf(extra));
        tree
    }

    fn baseline_value(state: &LayoutState) -> String {
        match &state.saved_node(&cfg_key()).unwrap().snapshot.config["mast"] {
            crate::layout::node_snapshot::SnapshotValueNode::Leaf(l) => l.value.clone(),
            _ => unreachable!(),
        }
    }

    #[test]
    fn confirmed_write_updates_saved_tree_baseline_and_captured_tree_without_creating_an_unsaved_capture() {
        let int = |value| ConfigValue::Int { value };

        // No captured tree: saved tree and baseline move, nothing becomes unsaved.
        let mut state = cfg_state_with_baseline(1);
        state.apply_confirmed_write(&cfg_key(), CFG_SPACE, CFG_ADDR, int(5), Some(("0x00000064", "5")));
        assert_eq!(saved_int(&state), Some(5));
        assert_eq!(baseline_value(&state), "5");
        assert!(state.captured_node(&cfg_key()).is_none());
        assert!(!state.has_unsaved_capture(&cfg_key()));

        // Captured tree present and equal: all three layers move together.
        let mut state = cfg_state_with_baseline(1);
        let _ = state.install_read_tree(&cfg_key(), read_tree(1), "2026-12-13T10:00:00Z");
        state.apply_confirmed_write(&cfg_key(), CFG_SPACE, CFG_ADDR, int(5), Some(("0x00000064", "5")));
        assert_eq!(saved_int(&state), Some(5));
        assert_eq!(captured_int(&state), Some(5));
        assert_eq!(baseline_value(&state), "5");
        assert!(!state.has_unsaved_capture(&cfg_key()));

        // Captured already differed on another leaf: the write does not change the predicate.
        let mut state = cfg_state_with_baseline(1);
        state.saved.get_mut(&cfg_key()).unwrap().tree = Some(two_leaf_tree(1, 2));
        state.set_config_tree(cfg_key(), two_leaf_tree(1, 3));
        assert!(state.has_unsaved_capture(&cfg_key()));
        state.apply_confirmed_write(&cfg_key(), CFG_SPACE, CFG_ADDR, int(5), None);
        assert!(state.has_unsaved_capture(&cfg_key()));
        assert_eq!(saved_int(&state), Some(5));
        assert_eq!(captured_int(&state), Some(5));
    }

    #[test]
    fn annotation_and_read_only_mark_reach_every_tree_layer_present() {
        let mut state = cfg_state(1);
        let _ = state.install_read_tree(&cfg_key(), read_tree(9), "2026-12-13T10:00:00Z");

        state.annotate_trees(&cfg_key(), |tree| tree.profile_applied = true);
        assert!(state.saved_node(&cfg_key()).unwrap().tree.as_ref().unwrap().profile_applied);
        assert!(state.captured_node(&cfg_key()).unwrap().tree.as_ref().unwrap().profile_applied);

        state.mark_leaf_read_only(&cfg_key(), CFG_SPACE, CFG_ADDR);
        let read_only = |tree: &NodeConfigTree| match &tree.segments[0].children[0] {
            crate::node_tree::ConfigNode::Leaf(l) => l.read_only,
            _ => unreachable!(),
        };
        assert!(read_only(state.saved_node(&cfg_key()).unwrap().tree.as_ref().unwrap()));
        assert!(read_only(state.captured_node(&cfg_key()).unwrap().tree.as_ref().unwrap()));
    }

    #[test]
    fn discard_drops_only_unsaved_captures_and_falls_back_to_saved_values() {
        let other = "020157100997";
        let other_key = NodeKey::parse(other).unwrap();
        let mut state = LayoutState::from_loaded(
            PathBuf::from("/tmp"),
            loaded_with(vec![live_snapshot(CFG_NODE), live_snapshot(other)]),
            HashMap::new(),
            HashMap::from([(cfg_key(), int_leaf_tree(1)), (other_key, int_leaf_tree(1))]),
        );
        let new_key = NodeKey::parse("06010000E427").unwrap();
        let _ = state.install_read_tree(&cfg_key(), read_tree(9), "2026-12-13T10:00:00Z");
        let _ = state.install_read_tree(&other_key, read_tree(1), "2026-12-13T10:00:00Z");
        let _ = state.install_read_tree(&new_key, read_tree(4), "2026-12-13T10:00:00Z");
        state.record_captured(
            cfg_key(),
            CapturedNode { cdi_xml: Some("<cdi/>".to_string()), ..Default::default() },
        );

        state.discard_unsaved_captures();

        let dropped = state.captured_node(&cfg_key()).unwrap();
        assert!(dropped.tree.is_none() && dropped.captured_at.is_none());
        assert_eq!(dropped.cdi_xml.as_deref(), Some("<cdi/>"));
        assert_eq!(tree_int(state.config_tree(&cfg_key()).unwrap()), Some(1));
        // Equal-valued capture and node with no saved entry are untouched.
        assert!(state.captured_node(&other_key).unwrap().tree.is_some());
        assert!(state.captured_node(&new_key).unwrap().captured_at.is_some());
    }

    #[test]
    fn set_saved_captured_at_changes_only_the_saved_stamp() {
        let mut state = cfg_state(1);
        let _ = state.install_read_tree(&cfg_key(), read_tree(1), "2026-12-13T10:00:00Z");

        state.set_saved_captured_at(&cfg_key(), "2026-12-13T11:00:00Z");

        let saved = state.saved_node(&cfg_key()).unwrap();
        assert_eq!(saved.snapshot.captured_at, "2026-12-13T11:00:00Z");
        assert_eq!(saved_int(&state), Some(1));
        assert_eq!(captured_int(&state), Some(1));
        assert_eq!(
            state.captured_node(&cfg_key()).unwrap().captured_at.as_deref(),
            Some("2026-12-13T10:00:00Z")
        );
        assert!(!state.has_unsaved_capture(&cfg_key()));
    }

    #[test]
    fn commit_saved_nodes_promotes_captured_tree_and_clears_the_capture() {
        let mut state = cfg_state_with_baseline(1);
        let _ = state.install_read_tree(&cfg_key(), read_tree(9), "2026-12-13T10:00:00Z");
        assert!(state.has_unsaved_capture(&cfg_key()));
        let before = tree_int(state.config_tree(&cfg_key()).unwrap());

        let mut written = live_snapshot(CFG_NODE);
        written.captured_at = "2026-12-13T10:00:00Z".to_string();
        state.commit_saved_nodes(std::slice::from_ref(&written));

        assert!(!state.has_unsaved_capture(&cfg_key()));
        assert_eq!(tree_int(state.config_tree(&cfg_key()).unwrap()), before);
        assert_eq!(saved_int(&state), Some(9));
        let captured = state.captured_node(&cfg_key()).unwrap();
        assert!(captured.tree.is_none() && captured.captured_at.is_none());
        assert_eq!(
            state.saved_node(&cfg_key()).unwrap().snapshot.captured_at,
            "2026-12-13T10:00:00Z"
        );
    }

    #[test]
    fn commit_saved_nodes_creates_the_saved_entry_for_a_first_read_node() {
        let mut state = empty_state();
        let _ = state.install_read_tree(&cfg_key(), read_tree(7), "2026-12-13T10:00:00Z");
        state.record_captured(
            cfg_key(),
            CapturedNode { cdi_xml: Some("<cdi/>".to_string()), ..Default::default() },
        );

        state.commit_saved_nodes(&[live_snapshot(CFG_NODE)]);

        let saved = state.saved_node(&cfg_key()).expect("saved entry created");
        assert_eq!(saved.cdi_xml.as_deref(), Some("<cdi/>"));
        assert_eq!(saved_int(&state), Some(7));
        assert!(state.captured_node(&cfg_key()).unwrap().tree.is_none());
    }

    // ── Discovered roles (catalog-merge elimination) ───────────────────────

    #[test]
    fn discovered_roles_accumulates_and_clears() {
        use crate::layout::types::RoleClassification;

        let mut state = empty_state();
        assert!(state.discovered_roles().is_empty());

        // First batch: one role.
        let mut batch1 = std::collections::BTreeMap::new();
        batch1.insert(
            "node:path1".to_string(),
            RoleClassification { role: "Producer".to_string() },
        );
        state.record_discovered_roles(batch1);
        assert_eq!(state.discovered_roles().len(), 1);
        assert_eq!(state.discovered_roles()["node:path1"].role, "Producer");

        // Second batch: a new key + overwrite of the first.
        let mut batch2 = std::collections::BTreeMap::new();
        batch2.insert(
            "node:path1".to_string(),
            RoleClassification { role: "Both".to_string() },
        );
        batch2.insert(
            "node:path2".to_string(),
            RoleClassification { role: "Consumer".to_string() },
        );
        state.record_discovered_roles(batch2);
        assert_eq!(state.discovered_roles().len(), 2);
        assert_eq!(state.discovered_roles()["node:path1"].role, "Both");
        assert_eq!(state.discovered_roles()["node:path2"].role, "Consumer");

        // Clear.
        state.clear_discovered_roles();
        assert!(state.discovered_roles().is_empty());
    }

    // ── Revision (change announcement) ─────────────────────────────────────

    #[test]
    fn every_mutating_method_bumps_the_revision() {
        let key = NodeKey::parse("0201570002D9").unwrap();
        let mut state = LayoutState::from_loaded(
            PathBuf::from("/tmp/rev"),
            loaded_with(vec![live_snapshot("0201570002D9")]),
            HashMap::new(),
            HashMap::new(),
        );
        let tree = || minimal_tree("0201570002D9");
        let expect_bump = |name: &str, state: &mut LayoutState, f: &mut dyn FnMut(&mut LayoutState)| {
            let before = state.revision();
            f(state);
            assert!(state.revision() > before, "{name} did not bump the revision");
        };
        expect_bump("acknowledge_panel_migration", &mut state, &mut |s| s.acknowledge_panel_migration());
        expect_bump("install_read_tree", &mut state, &mut |s| { let _ = s.install_read_tree(&key, tree(), "t"); });
        expect_bump("install_reread", &mut state, &mut |s| { let _ = s.install_reread(&key, tree(), "t", Vec::new()); });
        expect_bump("commit_dispositions", &mut state, &mut |s| s.commit_dispositions());
        expect_bump("set_captured_read_time", &mut state, &mut |s| s.set_captured_read_time(&key, "t2"));
        expect_bump("apply_confirmed_write", &mut state, &mut |s| {
            s.apply_confirmed_write(&key, 253, 0, ConfigValue::Int { value: 1 }, None)
        });
        expect_bump("mark_leaf_read_only", &mut state, &mut |s| s.mark_leaf_read_only(&key, 253, 0));
        expect_bump("annotate_trees", &mut state, &mut |s| s.annotate_trees(&key, |_| {}));
        expect_bump("discard_unsaved_captures", &mut state, &mut |s| {
            s.discard_unsaved_captures();
        });
        expect_bump("set_saved_captured_at", &mut state, &mut |s| s.set_saved_captured_at(&key, "t3"));
        expect_bump("commit_saved_nodes", &mut state, &mut |s| s.commit_saved_nodes(&[]));
        expect_bump("set_config_tree", &mut state, &mut |s| s.set_config_tree(key, tree()));
        expect_bump("update_snapshot_config", &mut state, &mut |s| {
            s.update_snapshot_config(&key, 253, "0x0", "1")
        });
        expect_bump("record_captured", &mut state, &mut |s| s.record_captured(key, CapturedNode::default()));
        expect_bump("sync_drafts", &mut state, &mut |s| {
            s.sync_drafts(&[]).unwrap();
        });
        expect_bump("sync_config_drafts", &mut state, &mut |s| s.sync_config_drafts(Vec::new()));
        expect_bump("clear_drafts", &mut state, &mut |s| s.clear_drafts());
        expect_bump("bowties_mut", &mut state, &mut |s| {
            s.bowties_mut();
        });
        expect_bump("facilities_mut", &mut state, &mut |s| {
            s.facilities_mut();
        });
        expect_bump("channels_mut", &mut state, &mut |s| {
            s.channels_mut();
        });
        expect_bump("set_pending_changes", &mut state, &mut |s| s.set_pending_changes(Vec::new()));
        expect_bump("remove_pending_changes", &mut state, &mut |s| {
            s.remove_pending_changes(&std::collections::HashSet::new());
        });
        expect_bump("apply_pending_row_results", &mut state, &mut |s| {
            s.apply_pending_row_results(Vec::new(), &std::collections::HashSet::new());
        });
        expect_bump("record_discovered_roles", &mut state, &mut |s| s.record_discovered_roles(BTreeMap::new()));
        expect_bump("clear_discovered_roles", &mut state, &mut |s| s.clear_discovered_roles());
    }

    #[test]
    fn upsert_pending_change_bumps_the_revision() {
        let mut state = empty_state();
        let before = state.revision();
        state.upsert_pending_change(offline_cfg(
            "0201570002D9",
            "1",
            crate::layout::pending_changes::PendingChangeStatus::Pending,
        ));
        assert!(state.revision() > before);
    }

    #[test]
    fn read_only_methods_do_not_bump_the_revision() {
        let key = NodeKey::parse("0201570002D9").unwrap();
        let state = cfg_state(1);
        let before = state.revision();
        let _ = (
            state.config_tree(&key),
            state.effective_config_tree(&key),
            state.effective_pending_changes(),
            state.pending_changes_to_save(),
            state.has_unsaved_capture(&key),
            state.effective_facilities(),
            state.effective_channels(),
            state.cdi_xml(&key),
            state.snapshot_for_save(&key),
        );
        assert_eq!(state.revision(), before);
    }

    #[test]
    fn every_pub_mutator_in_source_calls_touch() {
        // A new `pub fn ... (&mut self ...)` that forgets `self.touch()` makes
        // the revision lie; this scan makes forgetting a test failure.
        const NO_STATE_EFFECT: [&str; 2] = ["note_node_present_on_bus", "note_node_off_bus"];
        let src = include_str!("state.rs");
        let prod = &src[..src.find("#[cfg(test)]").unwrap()];
        let mut missing = Vec::new();
        let mut checked = 0;
        for chunk in prod.split("\n    pub fn ").skip(1) {
            let end = chunk.find("\n    }\n").unwrap_or(chunk.len());
            let chunk = &chunk[..end];
            let sig = &chunk[..chunk.find('{').unwrap()];
            if !sig.contains("&mut self") {
                continue;
            }
            let name = chunk[..chunk.find(|c: char| c == '(' || c == '<').unwrap()].to_string();
            if NO_STATE_EFFECT.contains(&name.as_str()) {
                continue;
            }
            checked += 1;
            if !chunk.contains("self.touch()") {
                missing.push(name);
            }
        }
        assert!(checked >= 20, "scan found only {checked} mutators; the scan is broken");
        assert!(missing.is_empty(), "mutators without self.touch(): {missing:?}");
    }

    // ── Fields excluded from the layout (Spec 023 S5) ──────────────────────

    use crate::layout::layout_values::tests::{leaf_mut, set_int, status_tree};

    fn status_read(mode: i64, volts: i64) -> NodeConfigTree {
        let mut tree = status_tree();
        set_int(&mut tree, "Mode", mode);
        set_int(&mut tree, "Volts", volts);
        tree
    }

    fn values_of(tree: &NodeConfigTree) -> (Option<ConfigValue>, Option<ConfigValue>) {
        let mut tree = tree.clone();
        let mode = leaf_mut(&mut tree, "Mode").value.clone();
        (mode, leaf_mut(&mut tree, "Volts").value.clone())
    }

    fn only_mode(mode: i64) -> (Option<ConfigValue>, Option<ConfigValue>) {
        (Some(ConfigValue::Int { value: mode }), None)
    }

    fn live_volts(live: &LiveValues) -> Option<ConfigValue> {
        let mut tree = status_tree();
        crate::layout::layout_values::overlay_live_values(&mut tree, live);
        leaf_mut(&mut tree, "Volts").value.clone()
    }

    fn status_state(saved: NodeConfigTree) -> LayoutState {
        LayoutState::from_loaded(
            PathBuf::from("/tmp/status"),
            loaded_with(vec![live_snapshot(CFG_NODE)]),
            HashMap::new(),
            HashMap::from([(cfg_key(), saved)]),
        )
    }

    #[test]
    fn no_tree_layer_ever_holds_a_value_for_an_excluded_field() {
        let mut state = status_state(status_read(1, 14));
        assert_eq!(values_of(state.config_tree(&cfg_key()).unwrap()), only_mode(1));

        let live = state.install_read_tree(&cfg_key(), status_read(2, 15), "t");
        assert_eq!(live_volts(&live), Some(ConfigValue::Int { value: 15 }));
        assert_eq!(values_of(state.config_tree(&cfg_key()).unwrap()), only_mode(2));

        let live = state.install_reread(&cfg_key(), status_read(3, 16), "t", Vec::new());
        assert_eq!(live_volts(&live), Some(ConfigValue::Int { value: 16 }));
        assert_eq!(values_of(state.config_tree(&cfg_key()).unwrap()), only_mode(3));

        state.set_config_tree(cfg_key(), status_read(4, 17));
        assert_eq!(values_of(state.config_tree(&cfg_key()).unwrap()), only_mode(4));

        state.record_captured(
            cfg_key(),
            CapturedNode { tree: Some(status_read(5, 18)), ..Default::default() },
        );
        assert_eq!(values_of(state.config_tree(&cfg_key()).unwrap()), only_mode(5));

        // A mark can arrive after the values.
        let mut unmarked = status_read(1, 14);
        leaf_mut(&mut unmarked, "Volts").excluded_from_layout = false;
        let mut late = status_state(unmarked.clone());
        let _ = late.install_read_tree(&cfg_key(), unmarked, "t");
        late.annotate_trees(&cfg_key(), |tree| {
            leaf_mut(tree, "Volts").excluded_from_layout = true;
        });
        assert_eq!(values_of(late.config_tree(&cfg_key()).unwrap()), only_mode(1));
        assert_eq!(values_of(late.saved_node(&cfg_key()).unwrap().tree.as_ref().unwrap()), only_mode(1));
    }

    #[test]
    fn neither_an_old_pending_change_nor_a_confirmed_write_values_an_excluded_field() {
        let mut state = status_state(status_read(1, 14));
        let volts = leaf_mut(&mut status_tree(), "Volts").clone();
        let mut row = offline_cfg(CFG_NODE, "12", PendingChangeStatus::Pending);
        row.space = Some(volts.space);
        row.offset = Some(format!("0x{:08X}", volts.address));
        state.set_pending_changes(vec![row.clone()]);

        assert_eq!(values_of(&state.effective_config_tree(&cfg_key()).unwrap()), only_mode(1));
        let kept = &state.pending_changes()[0];
        assert_eq!((kept.planned_value.as_str(), &kept.status), ("12", &row.status));

        state.apply_confirmed_write(
            &cfg_key(), volts.space, volts.address, ConfigValue::Int { value: 12 }, None,
        );
        assert_eq!(values_of(state.config_tree(&cfg_key()).unwrap()), only_mode(1));
    }

    #[test]
    fn trees_differing_only_in_excluded_fields_are_not_an_unsaved_capture() {
        let mut state = status_state(status_read(1, 14));

        let _ = state.install_read_tree(&cfg_key(), status_read(1, 15), "t");
        assert!(!state.has_unsaved_capture(&cfg_key()));

        let _ = state.install_read_tree(&cfg_key(), status_read(2, 14), "t");
        assert!(state.has_unsaved_capture(&cfg_key()));
    }
}
