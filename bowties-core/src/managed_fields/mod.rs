//! Managed-field expectations (Spec 022): the configuration fields a node's
//! hardware-owned Channels require to hold particular values, and the
//! mismatches where the node's effective value breaks that requirement.
//!
//! Pure derivations over [`LayoutState`]. The constraint semantics are owned
//! by [`crate::profile::constraint_state`]; this module only decides which
//! fields are managed, by whom, and whether the effective value complies.
//!
//! Path form: expectation paths are snapshot named paths
//! (`flatten_tree_leaves`, joined with `/`), the same keys the re-read
//! reconciler uses. A leaf with no value yet has no snapshot path and is
//! therefore not reported.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::channel_events::resolve_connector_input_path_prefix;
use crate::facility_check::{
    compile_saved_facility, panel_pin_clashes, signal_board_pins_by_channel, CannotCheckReason, PinClash, SavedFacilityCompile,
    SignalBoardPin, UncheckedPart,
};
use crate::layout::capture::flatten_tree_leaves;
use crate::layout::channels::{ChannelBinding, InformationChannel};
use crate::layout::state::LayoutState;
use crate::node_key::NodeKey;
use crate::node_tree::{ConfigNode, ConfigValue, ConnectorScalarValue, LeafNode, NodeConfigTree};
use crate::signaling::compiler::{EditValue, FieldRole, NodeConfigEdit};
use crate::signaling::slots::LeafPathIndex;
use crate::profile::constraint_state::{
    evaluate_connector_constraints_for_path, is_value_compatible, ConnectorConstraintState,
};
use crate::sync::field_meta::parse_offset;

/// What an expectation requires of the field's value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExpectationRule {
    Fixed(ConnectorScalarValue),
    Restricted { allowed: Vec<ConnectorScalarValue> },
    NotIn { denied: Vec<ConnectorScalarValue> },
}

/// Who requires the expectation: a saved facility (its produced values) or a
/// hardware-owned Channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExpectationOwner {
    #[serde(rename_all = "camelCase")]
    Facility { facility_id: String, name: String },
    #[serde(rename_all = "camelCase")]
    Channel { channel_id: String, name: String, style: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Expectation {
    pub node_key: String,
    pub path: String,
    pub space: u8,
    pub offset: u32,
    pub rule: ExpectationRule,
    pub owner: ExpectationOwner,
    /// The facility part (ABS signalId, Panel entryId) that produced the
    /// expectation; `None` for Channel expectations.
    pub part_id: Option<String>,
    /// The domain role of the field (for example "Red lamp · Stop"), set by the
    /// facility's emit stage; `None` for Channel expectations and unnamed fields.
    pub role: Option<FieldRole>,
    /// Fixed: the value. Restricted: the first allowed value. NotIn: `None`.
    pub restore_value: Option<ConnectorScalarValue>,
    pub explanations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MismatchKind {
    #[serde(rename_all = "camelCase")]
    ValueBreaksRule { effective_value: String },
    FieldMissing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Resolution {
    Restore,
    ChangeSetup,
    Leave,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mismatch {
    pub expectation: Expectation,
    pub kind: MismatchKind,
    pub resolutions: BTreeSet<Resolution>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedField {
    pub path: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedFieldGroup {
    pub owner: ExpectationOwner,
    pub fields: Vec<ManagedField>,
}

/// The node's expectations grouped by owner (FR-029).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedFieldSummary {
    pub groups: Vec<ManagedFieldGroup>,
}

/// Every leaf of `tree` paired with its snapshot named path. Leaves without a
/// value have no snapshot path and are omitted.
struct IndexedLeaf<'a> {
    path: String,
    leaf: &'a LeafNode,
}

fn indexed_leaves(tree: &NodeConfigTree) -> Vec<IndexedLeaf<'_>> {
    let paths: HashMap<(u8, u32), String> = flatten_tree_leaves(tree)
        .into_iter()
        .filter_map(|entry| {
            let space = entry.leaf.space?;
            let offset = parse_offset(entry.leaf.offset.as_deref()?)?;
            Some(((space, offset), entry.path.join("/")))
        })
        .collect();
    fn walk<'a>(
        nodes: &'a [ConfigNode],
        paths: &HashMap<(u8, u32), String>,
        out: &mut Vec<IndexedLeaf<'a>>,
    ) {
        for node in nodes {
            match node {
                ConfigNode::Leaf(leaf) => {
                    if let Some(path) = paths.get(&(leaf.space, leaf.address)) {
                        out.push(IndexedLeaf { path: path.clone(), leaf });
                    }
                }
                ConfigNode::Group(group) => walk(&group.children, paths, out),
            }
        }
    }
    let mut out = Vec::new();
    for segment in &tree.segments {
        walk(&segment.children, &paths, &mut out);
    }
    out
}

fn scalar_of(value: &ConfigValue) -> Option<ConnectorScalarValue> {
    match value {
        ConfigValue::Int { value } => Some(ConnectorScalarValue::Integer(*value)),
        ConfigValue::String { value } => Some(ConnectorScalarValue::String(value.clone())),
        ConfigValue::EventId { hex, .. } => Some(ConnectorScalarValue::String(hex.clone())),
        ConfigValue::Float { .. } => None,
    }
}

fn map_label(leaf: &LeafNode, value: &ConnectorScalarValue) -> Option<String> {
    let ConnectorScalarValue::Integer(n) = value else { return None };
    leaf.constraints
        .as_ref()?
        .map_entries
        .as_ref()?
        .iter()
        .find(|entry| entry.value == *n)
        .map(|entry| entry.label.clone())
}

/// The requirement a constraint state places on a visible leaf, if any:
/// hidden leaves and states with neither allowed nor denied values carry none.
fn rule_from_state(
    state: &ConnectorConstraintState,
) -> Option<(ExpectationRule, Option<ConnectorScalarValue>)> {
    if state.hidden {
        return None;
    }
    match state.allowed_values.as_deref() {
        Some([only]) => Some((ExpectationRule::Fixed(only.clone()), Some(only.clone()))),
        Some(allowed) if !allowed.is_empty() => Some((
            ExpectationRule::Restricted { allowed: allowed.to_vec() },
            allowed.first().cloned(),
        )),
        _ if !state.denied_values.is_empty() => {
            Some((ExpectationRule::NotIn { denied: state.denied_values.clone() }, None))
        }
        _ => None,
    }
}

/// The constraint state equivalent to an expectation rule, so compliance is
/// decided by [`is_value_compatible`], the single definition of "allowed".
fn state_of_rule(rule: &ExpectationRule) -> ConnectorConstraintState {
    let (allowed_values, denied_values) = match rule {
        ExpectationRule::Fixed(value) => (Some(vec![value.clone()]), Vec::new()),
        ExpectationRule::Restricted { allowed } => (Some(allowed.clone()), Vec::new()),
        ExpectationRule::NotIn { denied } => (None, denied.clone()),
    };
    ConnectorConstraintState {
        slot_id: None,
        hidden: false,
        disabled: false,
        read_only: false,
        allowed_values,
        denied_values,
        explanations: Vec::new(),
    }
}

fn complies(expectation: &Expectation, value: &ConnectorScalarValue, label: Option<&str>) -> bool {
    is_value_compatible(&state_of_rule(&expectation.rule), value, label)
}

fn binds_node(binding_node_key: &str, key: &NodeKey) -> bool {
    NodeKey::parse(binding_node_key).ok().as_ref() == Some(key)
}

/// Expectations the node's hardware-owned Channels place on its fields, from
/// the effective Channels, effective node-mode selections and effective tree.
/// Channel order, then tree order within each bound line.
fn managed_field_expectations(layout: &LayoutState, node_key: &NodeKey) -> Vec<Expectation> {
    let Some(tree) = layout.effective_config_tree(node_key) else { return Vec::new() };
    let Some(profile) = tree.connector_profile.as_ref() else { return Vec::new() };
    let selections = layout.effective_node_mode_selections(node_key);
    let leaves = indexed_leaves(&tree);
    let mut out = Vec::new();
    for channel in &layout.effective_channels().channels {
        let ChannelBinding::ConnectorInput { node_key: bound, connector, input } = &channel.binding
        else {
            continue;
        };
        if !binds_node(bound, node_key) {
            continue;
        }
        let Some(prefix) = resolve_connector_input_path_prefix(&tree, connector, *input) else {
            continue;
        };
        for indexed in leaves.iter().filter(|l| l.leaf.path.starts_with(&prefix)) {
            let state = evaluate_connector_constraints_for_path(profile, &selections, &indexed.leaf.path);
            let Some((rule, restore_value)) = rule_from_state(&state) else { continue };
            out.push(Expectation {
                node_key: node_key.to_string(),
                path: indexed.path.clone(),
                space: indexed.leaf.space,
                offset: indexed.leaf.address,
                rule,
                owner: owner_of(channel),
                part_id: None,
                role: None,
                restore_value,
                explanations: state.explanations,
            });
        }
    }
    out
}

/// A saved facility whose expectations could not be built (S8): reported, never
/// silently treated as having none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UncheckedFacility {
    pub facility_id: String,
    pub name: String,
    /// The nodes the facility's saved inputs name.
    pub node_keys: Vec<String>,
    pub reason: CannotCheckReason,
    pub detail: String,
    /// The signal and lamp the reason is about, when known.
    pub part: Option<UncheckedPart>,
}

/// Every expectation the layout places on its nodes (Channels and saved
/// facilities), by node key, and the facilities that could not be checked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutExpectations {
    by_node: BTreeMap<String, Vec<Expectation>>,
    pub unchecked: Vec<UncheckedFacility>,
}

impl LayoutExpectations {
    /// The node's expectations: Channels first, then facilities in layout order.
    pub fn for_node(&self, node_key: &NodeKey) -> &[Expectation] {
        self.by_node.get(&node_key.to_string()).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Mismatches, the facilities that could not be checked, and the panel pin clashes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutCheck {
    pub mismatches: Vec<Mismatch>,
    pub unchecked: Vec<UncheckedFacility>,
    /// Panel lamps whose pin another owner also selects. Informational only.
    pub pin_clashes: Vec<PinClash>,
    /// The pins each ABS signal channel's lamps use on its board, keyed by channel id.
    pub signal_board_pins: HashMap<String, Vec<SignalBoardPin>>,
}

/// The one layout-level expectation source. Channel expectations come from
/// `managed_field_expectations`. Each produced facility edit becomes a
/// `Fixed` expectation owned by the facility, resolved to its leaf through
/// [`LeafPathIndex`] and reported by the same snapshot path and address the
/// Channel expectations use.
///
/// Left out on purpose: every path in the facility's `node_read` (a path the
/// compile reads from the node is an input, not a requirement: D4), and any
/// edit whose value the record does not fix (`FreshEventId`, a value for the
/// caller to generate), because nothing can be required of it.
pub fn layout_expectations(layout: &LayoutState) -> LayoutExpectations {
    let mut out = LayoutExpectations::default();
    let mut keys = layout.all_tree_keys();
    keys.sort();
    for key in &keys {
        let channel = managed_field_expectations(layout, key);
        if !channel.is_empty() {
            out.by_node.insert(key.to_string(), channel);
        }
    }
    for facility in &layout.effective_facilities().facilities {
        match compile_saved_facility(layout, &facility.facility_id) {
            SavedFacilityCompile::NotApplicable => {}
            SavedFacilityCompile::CannotCheck { facility_id, name, node_keys, reason, detail, part } => {
                out.unchecked.push(UncheckedFacility { facility_id, name, node_keys, reason, detail, part });
            }
            SavedFacilityCompile::Produced { facility_id, name, edits, node_read } => {
                let owner = ExpectationOwner::Facility { facility_id, name };
                add_facility_expectations(layout, &owner, &edits, &node_read, &mut out.by_node);
            }
        }
    }
    out
}

fn fixed_value_of(value: &EditValue) -> Option<ConnectorScalarValue> {
    match value {
        EditValue::Int { value } => Some(ConnectorScalarValue::Integer(*value)),
        EditValue::String { value } => Some(ConnectorScalarValue::String(value.clone())),
        EditValue::EventId { bytes } => Some(ConnectorScalarValue::String(lcc_rs::EventID::new(*bytes).to_canonical())),
        EditValue::FreshEventId => None,
    }
}

fn add_facility_expectations(
    layout: &LayoutState,
    owner: &ExpectationOwner,
    edits: &[NodeConfigEdit],
    node_read: &[(String, String)],
    by_node: &mut BTreeMap<String, Vec<Expectation>>,
) {
    let mut per_node: BTreeMap<NodeKey, Vec<&NodeConfigEdit>> = BTreeMap::new();
    for edit in edits {
        if let Ok(key) = NodeKey::parse(&edit.node_key) {
            per_node.entry(key).or_default().push(edit);
        }
    }
    for (key, node_edits) in per_node {
        let Some(tree) = layout.effective_config_tree(&key) else { continue };
        let index = LeafPathIndex::new(&tree);
        let leaves = indexed_leaves(&tree);
        for edit in node_edits {
            let is_read = node_read
                .iter()
                .any(|(read_key, path)| *path == edit.path && binds_node(read_key, &key));
            let Some(value) = fixed_value_of(&edit.value).filter(|_| !is_read) else { continue };
            let Some(at) = index.leaf(&edit.path).map(|l| (l.space, l.address)) else { continue };
            let Some(indexed) = leaves.iter().find(|l| (l.leaf.space, l.leaf.address) == at) else { continue };
            by_node.entry(key.to_string()).or_default().push(Expectation {
                node_key: key.to_string(),
                path: indexed.path.clone(),
                space: indexed.leaf.space,
                offset: indexed.leaf.address,
                rule: ExpectationRule::Fixed(value.clone()),
                owner: owner.clone(),
                part_id: edit.part_id.clone(),
                role: edit.role.clone(),
                restore_value: Some(value),
                explanations: Vec::new(),
            });
        }
    }
}

fn owner_of(channel: &InformationChannel) -> ExpectationOwner {
    ExpectationOwner::Channel {
        channel_id: channel.id.clone(),
        name: channel.name.clone(),
        style: channel.style.clone(),
    }
}

/// Snapshot paths of every leaf a hide constraint hides under the node's
/// effective selections, on bound and unbound lines alike.
pub fn hidden_leaf_paths(layout: &LayoutState, node_key: &NodeKey) -> BTreeSet<String> {
    let Some(tree) = layout.effective_config_tree(node_key) else { return BTreeSet::new() };
    let Some(profile) = tree.connector_profile.as_ref() else { return BTreeSet::new() };
    let selections = layout.effective_node_mode_selections(node_key);
    indexed_leaves(&tree)
        .into_iter()
        .filter(|l| evaluate_connector_constraints_for_path(profile, &selections, &l.leaf.path).hidden)
        .map(|l| l.path)
        .collect()
}

/// Compare `expectations` with the values in `tree`. A path absent from the
/// tree is `FieldMissing`; a leaf with no scalar value yet is not judged.
pub fn check_expectations(expectations: &[Expectation], tree: &NodeConfigTree) -> Vec<Mismatch> {
    let leaves: HashMap<String, &LeafNode> =
        indexed_leaves(tree).into_iter().map(|l| (l.path, l.leaf)).collect();
    let mut out = Vec::new();
    for expectation in expectations {
        let (kind, resolutions) = match leaves.get(&expectation.path) {
            None => (
                MismatchKind::FieldMissing,
                BTreeSet::from([Resolution::ChangeSetup, Resolution::Leave]),
            ),
            Some(leaf) => {
                let Some(value) = leaf.value.as_ref() else { continue };
                let Some(scalar) = scalar_of(value) else { continue };
                let label = map_label(leaf, &scalar);
                if complies(expectation, &scalar, label.as_deref()) {
                    continue;
                }
                let mut resolutions = BTreeSet::from([Resolution::ChangeSetup, Resolution::Leave]);
                if expectation.restore_value.is_some() {
                    resolutions.insert(Resolution::Restore);
                }
                (
                    MismatchKind::ValueBreaksRule { effective_value: value.to_snapshot_string() },
                    resolutions,
                )
            }
        };
        // Leave means "keep the warning" (FR-021) and applies to every owner. There is
        // no "accept the node's value" resolution for any owner (FR-022).
        out.push(Mismatch { expectation: expectation.clone(), kind, resolutions });
    }
    out
}

/// The node's mismatches: its expectations judged against the effective tree
/// (captured or saved, then waiting Pending Changes, then config drafts).
pub fn derive_mismatches(layout: &LayoutState, node_key: &NodeKey) -> Vec<Mismatch> {
    mismatches_of(layout, &layout_expectations(layout), node_key)
}

fn mismatches_of(layout: &LayoutState, expectations: &LayoutExpectations, node_key: &NodeKey) -> Vec<Mismatch> {
    let Some(tree) = layout.effective_config_tree(node_key) else { return Vec::new() };
    check_expectations(expectations.for_node(node_key), &tree)
}

/// Mismatches for every node with a tree, in node-key order, and the saved
/// facilities that could not be checked.
pub fn derive_layout_mismatches(layout: &LayoutState) -> LayoutCheck {
    let expectations = layout_expectations(layout);
    let mut keys = layout.all_tree_keys();
    keys.sort();
    let mismatches = keys.iter().flat_map(|key| mismatches_of(layout, &expectations, key)).collect();
    LayoutCheck {
        mismatches,
        unchecked: expectations.unchecked,
        pin_clashes: panel_pin_clashes(layout),
        signal_board_pins: signal_board_pins_by_channel(layout),
    }
}

/// The node's expectations (Channels and facilities) grouped by owner, in first-seen owner order. A
/// field's label is its CDI leaf name.
pub fn managed_field_summary(layout: &LayoutState, node_key: &NodeKey) -> ManagedFieldSummary {
    let Some(tree) = layout.effective_config_tree(node_key) else {
        return ManagedFieldSummary::default();
    };
    let labels: HashMap<String, String> =
        indexed_leaves(&tree).into_iter().map(|l| (l.path, l.leaf.name.clone())).collect();
    let mut groups: Vec<ManagedFieldGroup> = Vec::new();
    for expectation in layout_expectations(layout).for_node(node_key).iter().cloned() {
        let field = ManagedField {
            label: labels.get(&expectation.path).cloned().unwrap_or_else(|| expectation.path.clone()),
            path: expectation.path,
        };
        match groups.iter_mut().find(|g| g.owner == expectation.owner) {
            Some(group) => group.fields.push(field),
            None => groups.push(ManagedFieldGroup { owner: expectation.owner, fields: vec![field] }),
        }
    }
    ManagedFieldSummary { groups }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::channels::{ChannelOwnership, ChannelRole};
    use crate::layout::io::LayoutDirectoryReadData;
    use crate::layout::manifest::LayoutManifest;
    use crate::layout::pending_changes::{PendingChange, PendingChangeKind, PendingChangeStatus};
    use crate::layout::types::{LayoutEditDelta, LayoutFile};
    use crate::node_tree::{
        ConnectorConstraint, ConnectorConstraintEffect, ConnectorProfile, ConnectorSlot, GroupNode,
        LeafType, SegmentNode, SlotSupportedDaughterboard,
    };
    use crate::signaling::slots::DraftEdit;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    const NODE: &str = "0201570002D9";
    const SPACE: u8 = 253;

    // Addresses: line n (1-based) has base n*100.
    const MODE: u32 = 0; // Fixed 1 (bod4)
    const LEVEL: u32 = 1; // Restricted 1,2,3
    const BAD: u32 = 2; // NotIn 9
    const HID: u32 = 3; // hidden
    const FREE: u32 = 4; // no rule
    const RO: u32 = 5; // read-only only
    const CMD1: u32 = 10; // Event#1 Fixed 10
    const CMD2: u32 = 20; // Event#2 Fixed 20

    fn int(v: i64) -> ConnectorScalarValue {
        ConnectorScalarValue::Integer(v)
    }

    fn leaf(name: &str, path: Vec<String>, address: u32, value: i64) -> ConfigNode {
        ConfigNode::Leaf(LeafNode {
            name: name.to_string(),
            description: None,
            element_type: LeafType::Int,
            address,
            size: 1,
            space: SPACE,
            path,
            value: Some(ConfigValue::Int { value }),
            event_role: None,
            constraints: None,
            button_text: None,
            dialog_text: None,
            action_value: 0,
            hint_slider: None,
            hint_radio: false,
            read_only: false,
            excluded_from_layout: false,
        })
    }

    fn group(name: &str, instance: u32, count: u32, path: Vec<String>, children: Vec<ConfigNode>) -> ConfigNode {
        ConfigNode::Group(GroupNode {
            name: name.to_string(),
            has_name: true,
            description: None,
            instance,
            instance_label: String::new(),
            replication_of: name.to_string(),
            replication_count: count,
            path,
            children,
            display_name: None,
            hideable: false,
            hidden_by_default: false,
            read_only: false,
        })
    }

    fn p(steps: &[&str]) -> Vec<String> {
        steps.iter().map(|s| s.to_string()).collect()
    }

    /// Two replicated `Line` groups; `values` overrides leaf values by address.
    fn tree(values: &[(u32, i64)]) -> NodeConfigTree {
        let val = |addr: u32, default: i64| {
            values.iter().find(|(a, _)| *a == addr).map(|(_, v)| *v).unwrap_or(default)
        };
        let lines = (1..=2u32)
            .map(|n| {
                let base = n * 100;
                let line = format!("elem:0#{n}");
                let at = |step: &str| p(&["seg:0", &line, step]);
                let event = |k: u32, cmd: u32, default: i64| {
                    group(
                        "Event",
                        k,
                        2,
                        p(&["seg:0", &line, &format!("elem:5#{k}")]),
                        vec![leaf(
                            "Cmd",
                            p(&["seg:0", &line, &format!("elem:5#{k}"), "elem:0"]),
                            base + cmd,
                            val(base + cmd, default),
                        )],
                    )
                };
                group(
                    "Line",
                    n,
                    2,
                    p(&["seg:0", &line]),
                    vec![
                        leaf("Mode", at("elem:0"), base + MODE, val(base + MODE, 1)),
                        leaf("Level", at("elem:1"), base + LEVEL, val(base + LEVEL, 2)),
                        leaf("Bad", at("elem:2"), base + BAD, val(base + BAD, 0)),
                        leaf("Hid", at("elem:3"), base + HID, val(base + HID, 0)),
                        leaf("Free", at("elem:4"), base + FREE, val(base + FREE, 0)),
                        leaf("Ro", at("elem:6"), base + RO, val(base + RO, 0)),
                        event(1, CMD1, 10),
                        event(2, CMD2, 20),
                    ],
                )
            })
            .collect();
        NodeConfigTree {
            node_id: "02.01.57.00.02.D9".to_string(),
            identity: None,
            connector_profile: Some(profile()),
            connector_profile_warning: None,
            unknown_variants: Vec::new(),
            profile_applied: true,
            segments: vec![SegmentNode {
                name: "Port I/O".to_string(),
                description: None,
                origin: 0,
                space: SPACE,
                children: lines,
            }],
        }
    }

    fn rule(
        target: &[&str],
        effect: ConnectorConstraintEffect,
        allowed: Vec<i64>,
        denied: Vec<i64>,
        replication: Vec<u32>,
    ) -> ConnectorConstraint {
        ConnectorConstraint {
            target_path: target.join("/"),
            resolved_path: p(target),
            effect,
            line_ordinals: Vec::new(),
            replication_ordinals: replication,
            allowed_values: allowed.into_iter().map(int).collect(),
            allowed_value_labels: Vec::new(),
            denied_values: denied.into_iter().map(int).collect(),
            explanation: Some("because".to_string()),
        }
    }

    fn profile() -> ConnectorProfile {
        use ConnectorConstraintEffect::*;
        let bod4 = vec![
            rule(&["seg:0", "elem:0", "elem:0"], AllowValues, vec![1], vec![], vec![]),
            rule(&["seg:0", "elem:0", "elem:1"], AllowValues, vec![1, 2, 3], vec![], vec![]),
            rule(&["seg:0", "elem:0", "elem:2"], DenyValues, vec![], vec![9], vec![]),
            rule(&["seg:0", "elem:0", "elem:3"], Hide, vec![], vec![], vec![]),
            rule(&["seg:0", "elem:0", "elem:6"], ReadOnly, vec![], vec![], vec![]),
            rule(&["seg:0", "elem:0", "elem:5", "elem:0"], AllowValues, vec![10], vec![], vec![1]),
            rule(&["seg:0", "elem:0", "elem:5", "elem:0"], AllowValues, vec![20], vec![], vec![2]),
        ];
        let bod8 = vec![rule(&["seg:0", "elem:0", "elem:0"], AllowValues, vec![2], vec![], vec![])];
        ConnectorProfile {
            node_id: NODE.to_string(),
            carrier_key: "carrier".to_string(),
            slots: vec![ConnectorSlot {
                slot_id: "conn-a".to_string(),
                label: "A".to_string(),
                order: 1,
                allow_none_installed: true,
                supported_daughterboard_ids: vec!["bod4".to_string(), "bod8".to_string()],
                affected_paths: Vec::new(),
                resolved_affected_paths: vec![p(&["seg:0", "elem:0#1"]), p(&["seg:0", "elem:0#2"])],
                base_behavior_when_empty: None,
                supported_daughterboard_constraints: vec![
                    SlotSupportedDaughterboard { daughterboard_id: "bod4".to_string(), validity_rules: bod4 },
                    SlotSupportedDaughterboard { daughterboard_id: "bod8".to_string(), validity_rules: bod8 },
                ],
            }],
            supported_daughterboards: Vec::new(),
        }
    }

    fn channel(id: &str, input: u32) -> InformationChannel {
        InformationChannel {
            id: id.to_string(),
            name: format!("Channel {id}"),
            role: ChannelRole::BlockOccupancy,
            style: "bod".to_string(),
            ownership: ChannelOwnership::HardwareOwned,
            binding: ChannelBinding::ConnectorInput {
                node_key: NODE.to_string(),
                connector: "conn-a".to_string(),
                input,
            },
        }
    }

    fn layout_with(values: &[(u32, i64)], channels: Vec<InformationChannel>) -> LayoutState {
        let mut state = LayoutState::from_loaded(
            PathBuf::from("/tmp/managed-fields"),
            LayoutDirectoryReadData {
                manifest: LayoutManifest {
                    schema_version: 4,
                    layout_id: "t".to_string(),
                    captured_at: "2026-06-28T00:00:00Z".to_string(),
                    last_saved_at: "2026-06-28T00:00:00Z".to_string(),
                    active_mode: "offline_file".to_string(),
                    match_thresholds: Default::default(),
                    connections: Vec::new(),
                },
                node_snapshots: Vec::new(),
                bowties: LayoutFile::default(),
                pending_changes: Vec::new(),
                recovery_occurred: false,
                channels: Default::default(),
                facilities: Default::default(),
                load_warnings: Vec::new(),
                panel_migration: None,
            },
            HashMap::new(),
            HashMap::new(),
        );
        state.set_config_tree(key(), tree(values));
        state.channels_mut().channels = channels;
        state
            .bowties_mut()
            .node_mode_selections
            .insert(NODE.to_string(), BTreeMap::from([("conn-a".to_string(), "bod4".to_string())]));
        state
    }

    fn key() -> NodeKey {
        NodeKey::parse(NODE).unwrap()
    }

    fn line1(leaf_name: &str) -> String {
        format!("Port I/O/Line(0)/{leaf_name}")
    }

    fn expectation_at<'a>(all: &'a [Expectation], path: &str) -> Option<&'a Expectation> {
        all.iter().find(|e| e.path == path)
    }

    fn draft(address: u32, value: i64) -> DraftEdit {
        DraftEdit {
            node_key: NODE.to_string(),
            space: SPACE,
            address,
            value: ConfigValue::Int { value },
        }
    }

    fn mismatch_paths(state: &LayoutState) -> Vec<String> {
        derive_mismatches(state, &key()).into_iter().map(|m| m.expectation.path).collect()
    }

    #[test]
    fn only_values_the_record_fixes_can_be_facility_expectations() {
        assert_eq!(fixed_value_of(&EditValue::Int { value: 4 }), Some(int(4)));
        assert_eq!(
            fixed_value_of(&EditValue::String { value: "x".to_string() }),
            Some(ConnectorScalarValue::String("x".to_string()))
        );
        assert_eq!(
            fixed_value_of(&EditValue::EventId { bytes: [1, 2, 3, 4, 5, 6, 7, 8] }),
            Some(ConnectorScalarValue::String("0102030405060708".to_string()))
        );
        // A fresh event ID is generated by the caller: nothing can be required of it.
        assert_eq!(fixed_value_of(&EditValue::FreshEventId), None);
    }

    #[test]
    fn expectations_cover_line_one_leaves_with_rules_and_owner() {
        let state = layout_with(&[], vec![channel("c1", 1)]);
        let all = managed_field_expectations(&state, &key());

        let mode = expectation_at(&all, &line1("Mode")).expect("Mode is managed");
        assert_eq!(mode.rule, ExpectationRule::Fixed(int(1)));
        assert_eq!(mode.restore_value, Some(int(1)));
        assert_eq!((mode.space, mode.offset, mode.node_key.as_str()), (SPACE, 100, NODE));
        assert_eq!(
            mode.owner,
            ExpectationOwner::Channel {
                channel_id: "c1".to_string(),
                name: "Channel c1".to_string(),
                style: "bod".to_string()
            }
        );
        assert_eq!(mode.explanations, vec!["because".to_string()]);

        let level = expectation_at(&all, &line1("Level")).unwrap();
        assert_eq!(level.rule, ExpectationRule::Restricted { allowed: vec![int(1), int(2), int(3)] });
        assert_eq!(level.restore_value, Some(int(1)));

        let bad = expectation_at(&all, &line1("Bad")).unwrap();
        assert_eq!(bad.rule, ExpectationRule::NotIn { denied: vec![int(9)] });
        assert_eq!(bad.restore_value, None);

        // Read-only alone, no rule, and hidden leaves carry no expectation.
        for name in ["Ro", "Free", "Hid"] {
            assert!(expectation_at(&all, &line1(name)).is_none(), "{name}");
        }
    }

    #[test]
    fn a_fixed_value_that_is_broken_is_a_mismatch_with_restore() {
        let state = layout_with(&[(100 + MODE, 0)], vec![channel("c1", 1)]);
        let found = derive_mismatches(&state, &key());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].expectation.path, line1("Mode"));
        assert_eq!(found[0].kind, MismatchKind::ValueBreaksRule { effective_value: "0".to_string() });
        assert_eq!(
            found[0].resolutions,
            BTreeSet::from([Resolution::Restore, Resolution::ChangeSetup, Resolution::Leave])
        );
    }

    #[test]
    fn a_restricted_field_accepts_any_allowed_value_and_restores_to_the_first() {
        let ok = layout_with(&[(100 + LEVEL, 3)], vec![channel("c1", 1)]);
        assert!(mismatch_paths(&ok).is_empty());

        let bad = layout_with(&[(100 + LEVEL, 7)], vec![channel("c1", 1)]);
        let found = derive_mismatches(&bad, &key());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].expectation.restore_value, Some(int(1)));
    }

    #[test]
    fn a_denied_value_is_a_mismatch_without_restore() {
        let state = layout_with(&[(100 + BAD, 9)], vec![channel("c1", 1)]);
        let found = derive_mismatches(&state, &key());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].expectation.path, line1("Bad"));
        assert_eq!(found[0].resolutions, BTreeSet::from([Resolution::ChangeSetup, Resolution::Leave]));
    }

    #[test]
    fn a_waiting_pending_change_carrying_the_expected_value_hides_the_mismatch() {
        let mut state = layout_with(&[(100 + MODE, 0)], vec![channel("c1", 1)]);
        assert_eq!(mismatch_paths(&state).len(), 1);
        state.set_pending_changes(vec![PendingChange {
            change_id: "c".to_string(),
            kind: PendingChangeKind::Config,
            node_key: Some(NODE.to_string()),
            space: Some(SPACE),
            offset: Some("0x00000064".to_string()),
            baseline_value: "0".to_string(),
            planned_value: "1".to_string(),
            status: PendingChangeStatus::Pending,
            error: None,
            updated_at: "2026-06-28T00:00:00Z".to_string(),
            origin: None,
        }]);
        assert!(mismatch_paths(&state).is_empty());
    }

    #[test]
    fn a_config_draft_carrying_the_expected_value_hides_the_mismatch_and_a_bad_draft_creates_one() {
        let mut state = layout_with(&[(100 + MODE, 0)], vec![channel("c1", 1)]);
        state.sync_config_drafts(vec![draft(100 + MODE, 1)]);
        assert!(mismatch_paths(&state).is_empty());

        let mut state = layout_with(&[], vec![channel("c1", 1)]);
        state.sync_config_drafts(vec![draft(100 + MODE, 5)]);
        assert_eq!(mismatch_paths(&state), vec![line1("Mode")]);
    }

    #[test]
    fn every_value_the_constraint_state_allows_is_accepted_and_others_are_not() {
        let base = layout_with(&[], vec![channel("c1", 1)]);
        let expectations = managed_field_expectations(&base, &key());
        assert!(!expectations.is_empty());
        for e in &expectations {
            let (accepted, rejected): (Vec<ConnectorScalarValue>, ConnectorScalarValue) = match &e.rule {
                ExpectationRule::Fixed(v) => (vec![v.clone()], int(77)),
                ExpectationRule::Restricted { allowed } => (allowed.clone(), int(77)),
                ExpectationRule::NotIn { denied } => (vec![int(0), int(5)], denied[0].clone()),
            };
            let as_int = |v: &ConnectorScalarValue| match v {
                ConnectorScalarValue::Integer(i) => *i,
                ConnectorScalarValue::String(_) => unreachable!(),
            };
            for value in accepted {
                let mut state = layout_with(&[], vec![channel("c1", 1)]);
                state.sync_config_drafts(vec![draft(e.offset, as_int(&value))]);
                let found = derive_mismatches(&state, &key());
                assert!(
                    !found.iter().any(|m| m.expectation.path == e.path),
                    "{} accepted {value:?}",
                    e.path
                );
            }
            let mut state = layout_with(&[], vec![channel("c1", 1)]);
            state.sync_config_drafts(vec![draft(e.offset, as_int(&rejected))]);
            assert!(
                derive_mismatches(&state, &key()).iter().any(|m| m.expectation.path == e.path),
                "{} rejected {rejected:?}",
                e.path
            );
        }
    }

    #[test]
    fn a_hidden_field_has_no_expectation_and_is_reported_hidden() {
        let state = layout_with(&[(100 + HID, 5)], vec![channel("c1", 1)]);
        assert!(expectation_at(&managed_field_expectations(&state, &key()), &line1("Hid")).is_none());
        assert!(mismatch_paths(&state).is_empty());
        let hidden = hidden_leaf_paths(&state, &key());
        assert!(hidden.contains(&line1("Hid")));
        // Hidden applies to unbound lines too.
        assert!(hidden.contains("Port I/O/Line(1)/Hid"));
        assert!(!hidden.contains(&line1("Mode")));
    }

    #[test]
    fn a_line_with_no_bound_channel_has_no_expectations() {
        let state = layout_with(&[(100 + MODE, 0), (200 + MODE, 0)], vec![channel("c1", 1)]);
        let all = managed_field_expectations(&state, &key());
        assert!(all.iter().all(|e| e.path.starts_with("Port I/O/Line(0)/")));
        assert_eq!(mismatch_paths(&state), vec![line1("Mode")]);

        let none = layout_with(&[(100 + MODE, 0)], Vec::new());
        assert!(managed_field_expectations(&none, &key()).is_empty());
    }

    #[test]
    fn an_unsaved_node_mode_selection_changes_the_expectations() {
        let mut state = layout_with(&[], vec![channel("c1", 1)]);
        state
            .sync_drafts(&[LayoutEditDelta::SetNodeModeSelection {
                node_key: NODE.to_string(),
                mode_id: "conn-a".to_string(),
                variant_id: "bod8".to_string(),
            }])
            .unwrap();
        let all = managed_field_expectations(&state, &key());
        assert_eq!(
            expectation_at(&all, &line1("Mode")).unwrap().rule,
            ExpectationRule::Fixed(int(2))
        );
        assert!(expectation_at(&all, &line1("Level")).is_none());

        state
            .sync_drafts(&[LayoutEditDelta::ClearNodeModeSelection {
                node_key: NODE.to_string(),
                mode_id: "conn-a".to_string(),
            }])
            .unwrap();
        assert!(managed_field_expectations(&state, &key()).is_empty());
    }

    #[test]
    fn replicated_event_slots_get_their_own_fixed_values() {
        let state = layout_with(&[], vec![channel("c1", 1)]);
        let all = managed_field_expectations(&state, &key());
        assert_eq!(
            expectation_at(&all, &line1("Event(0)/Cmd")).unwrap().rule,
            ExpectationRule::Fixed(int(10))
        );
        assert_eq!(
            expectation_at(&all, &line1("Event(1)/Cmd")).unwrap().rule,
            ExpectationRule::Fixed(int(20))
        );
        // Swapped values break both.
        let swapped = layout_with(&[(100 + CMD1, 20), (100 + CMD2, 10)], vec![channel("c1", 1)]);
        assert_eq!(mismatch_paths(&swapped), vec![line1("Event(0)/Cmd"), line1("Event(1)/Cmd")]);
    }

    #[test]
    fn an_expectation_whose_path_is_not_in_the_tree_is_field_missing_without_restore() {
        let state = layout_with(&[], vec![channel("c1", 1)]);
        let mut e = managed_field_expectations(&state, &key()).remove(0);
        e.path = "Port I/O/Gone/Mode".to_string();
        let found = check_expectations(&[e], &tree(&[]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, MismatchKind::FieldMissing);
        assert_eq!(found[0].resolutions, BTreeSet::from([Resolution::ChangeSetup, Resolution::Leave]));
    }

    #[test]
    fn the_summary_groups_fields_by_owner_and_the_layout_wide_pass_covers_every_node() {
        let state = layout_with(&[(100 + MODE, 0), (200 + MODE, 0)], vec![channel("c1", 1), channel("c2", 2)]);
        let summary = managed_field_summary(&state, &key());
        assert_eq!(summary.groups.len(), 2);
        assert_eq!(
            summary.groups[0].owner,
            ExpectationOwner::Channel {
                channel_id: "c1".to_string(),
                name: "Channel c1".to_string(),
                style: "bod".to_string()
            }
        );
        assert!(summary.groups[0]
            .fields
            .contains(&ManagedField { path: line1("Mode"), label: "Mode".to_string() }));
        assert!(summary.groups[1].fields.iter().all(|f| f.path.starts_with("Port I/O/Line(1)/")));

        let all = derive_layout_mismatches(&state).mismatches;
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn reread_and_check_expectations_agree_on_a_value_allowed_by_its_map_label() {
        use crate::layout::layout_values::layout_values_from_tree;
        use crate::node_tree::{LeafConstraints, MapEntry};
        use crate::reread::{reconcile_reread, ChangeGroup};

        let address = 100 + MODE;
        let build = |value: i64| {
            let mut t = tree(&[(address, value)]);
            fn label_leaf(nodes: &mut [ConfigNode], address: u32) {
                for n in nodes {
                    match n {
                        ConfigNode::Leaf(l) if l.address == address => {
                            l.constraints = Some(LeafConstraints {
                                min: None,
                                max: None,
                                default_value: None,
                                map_entries: Some(vec![MapEntry { value: 3, label: "Closed".to_string() }]),
                            });
                        }
                        ConfigNode::Leaf(_) => {}
                        ConfigNode::Group(g) => label_leaf(&mut g.children, address),
                    }
                }
            }
            label_leaf(&mut t.segments[0].children, address);
            t
        };
        let (before, after) = (build(1), build(3));
        let mut exp = expectation_at(
            &managed_field_expectations(&layout_with(&[], vec![channel("c1", 1)]), &key()),
            &line1("Mode"),
        )
        .unwrap()
        .clone();
        exp.rule = ExpectationRule::Restricted {
            allowed: vec![ConnectorScalarValue::String("Closed".to_string())],
        };
        let exps = vec![exp];

        assert!(check_expectations(&exps, &after).is_empty());
        let out = reconcile_reread(
            &layout_values_from_tree(&before),
            &layout_values_from_tree(&after),
            &[],
            &exps,
            &check_expectations(&exps, &after),
            &BTreeSet::new(),
        );
        let change = out.changes.iter().find(|c| c.path == line1("Mode")).unwrap();
        assert_eq!(change.group, ChangeGroup::ManagedCompatible);
    }
}
