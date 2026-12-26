//! Compares a board's freshly read configuration with the open layout.
//!
//! The layout is authoritative and is only read.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::field_codec::{compare_stored, StoredMatch};
use crate::layout::capture::walk_leaf_paths;
use crate::layout::layout_values::{layout_values_from_snapshot, layout_values_from_tree};
use crate::layout::node_snapshot::{NodeSnapshot, SnapshotValueEntry};
use crate::layout::pending_changes::{PendingChange, PendingChangeKind};
use crate::node_key::NodeKey;
use crate::node_tree::{ConfigNode, LeafNode, LeafType, NodeConfigTree};
use crate::sync::field_meta::{parse_offset, string_to_config_value};

/// A field whose board value a write of the layout value would change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDifference {
    /// Snapshot named path, ending in the leaf name.
    pub path: Vec<String>,
    pub space: u8,
    pub address: u32,
    pub element_type: LeafType,
    /// The field's size in bytes.
    pub size: u32,
    pub board_value: String,
    /// The value as the layout states it.
    pub layout_value: String,
}

/// The outcome of comparing one board.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardFields {
    /// Ordered by space, then address.
    pub differences: Vec<FieldDifference>,
    /// Fields that could not be compared.
    pub not_comparable: usize,
}

/// Compare one board. `board` is the annotated tree built from bytes just read
/// from it, `snapshot` the saved node and `known` the layout's in-memory tree.
pub fn compare_board(
    board: &NodeConfigTree,
    snapshot: &NodeSnapshot,
    pending: &[PendingChange],
    known: Option<&NodeConfigTree>,
) -> BoardFields {
    let in_layout = layout_fields(board);
    // A saved value counts only under its own path and address: older layouts
    // hold misaddressed ones.
    let saved: HashMap<FieldKey, String> = layout_values_from_snapshot(snapshot, board)
        .entries()
        .iter()
        .filter_map(|entry| Some((entry_key(entry)?, entry.leaf.value.clone())))
        .collect();
    let planned = waiting_values(snapshot, pending);
    let read_only = read_only_fields(board, known);

    // Keyed by space and address: entries there are one field.
    let mut fields: BTreeMap<(u8, u32), Outcome> = BTreeMap::new();
    for segment in &board.segments {
        let mut hierarchy = vec![segment.name.clone()];
        walk_leaf_paths(&segment.children, &mut hierarchy, &mut |path, leaf| {
            let key = (path.to_vec(), leaf.space, leaf.address);
            let at = (leaf.space, leaf.address);
            if !in_layout.contains(&key)
                || !matches!(
                    leaf.element_type,
                    LeafType::Int | LeafType::String | LeafType::EventId | LeafType::Float
                )
                || read_only.contains(&at)
            {
                return;
            }
            let layout_value = planned.get(&at).copied();
            let layout_value = layout_value.or_else(|| saved.get(&key).map(String::as_str));
            let outcome = compare_field(leaf, path, layout_value);
            let field = fields.entry(at).or_insert(Outcome::NotComparable);
            // A difference outranks a match, which outranks not comparable.
            match (&field, &outcome) {
                (Outcome::NotComparable, _) | (Outcome::Same, Outcome::Different(_)) => {
                    *field = outcome
                }
                _ => {}
            }
        });
    }

    let mut result = BoardFields::default();
    for outcome in fields.into_values() {
        match outcome {
            Outcome::Different(difference) => result.differences.push(difference),
            Outcome::NotComparable => result.not_comparable += 1,
            Outcome::Same => {}
        }
    }
    result
}

/// Named path, space and address.
type FieldKey = (Vec<String>, u8, u32);

fn entry_key(entry: &SnapshotValueEntry) -> Option<FieldKey> {
    let address = parse_offset(entry.leaf.offset.as_deref()?)?;
    Some((entry.path.clone(), entry.leaf.space?, address))
}

/// The fields of `board` that belong to the layout, with or without a value.
fn layout_fields(board: &NodeConfigTree) -> HashSet<FieldKey> {
    let values = layout_values_from_tree(board);
    let with_value = values.entries().iter().filter_map(entry_key);
    let without_value = values
        .missing()
        .iter()
        .map(|m| (m.named_path.clone(), m.space, m.address));
    with_value.chain(without_value).collect()
}

/// Planned values of this board's waiting Config Pending Changes.
fn waiting_values<'a>(
    snapshot: &NodeSnapshot,
    pending: &'a [PendingChange],
) -> HashMap<(u8, u32), &'a str> {
    let node = NodeKey::parse(&snapshot.node_key).ok();
    pending
        .iter()
        .filter(|change| {
            change.kind == PendingChangeKind::Config
                && change.status.is_waiting()
                && node.is_some()
                && change.node_key.as_deref().and_then(|k| NodeKey::parse(k).ok()) == node
        })
        .filter_map(|change| {
            let address = parse_offset(change.offset.as_deref()?)?;
            Some(((change.space?, address), change.planned_value.as_str()))
        })
        .collect()
}

/// Addresses that cannot be written: a field or an enclosing group of `board`
/// is read-only, or `known` remembers that the board refused a write.
fn read_only_fields(board: &NodeConfigTree, known: Option<&NodeConfigTree>) -> HashSet<(u8, u32)> {
    fn walk(nodes: &[ConfigNode], inherited: bool, found: &mut HashSet<(u8, u32)>) {
        for node in nodes {
            match node {
                ConfigNode::Leaf(leaf) if inherited || leaf.read_only => {
                    found.insert((leaf.space, leaf.address));
                }
                ConfigNode::Leaf(_) => {}
                ConfigNode::Group(group) => {
                    walk(&group.children, inherited || group.read_only, found)
                }
            }
        }
    }
    let mut found = HashSet::new();
    for segment in &board.segments {
        walk(&segment.children, false, &mut found);
    }
    for segment in known.iter().flat_map(|tree| &tree.segments) {
        let mut hierarchy = Vec::new();
        walk_leaf_paths(&segment.children, &mut hierarchy, &mut |_, leaf| {
            if leaf.read_only {
                found.insert((leaf.space, leaf.address));
            }
        });
    }
    found
}

enum Outcome {
    Same,
    Different(FieldDifference),
    NotComparable,
}

fn compare_field(leaf: &LeafNode, path: &[String], layout_value: Option<&str>) -> Outcome {
    let (Some(board), Some(layout_value)) = (&leaf.value, layout_value) else {
        return Outcome::NotComparable;
    };
    let Some(layout) = string_to_config_value(layout_value, leaf) else {
        return Outcome::NotComparable;
    };
    match compare_stored(leaf.element_type, leaf.size, board, &layout) {
        StoredMatch::Same => Outcome::Same,
        StoredMatch::CannotHold => Outcome::NotComparable,
        StoredMatch::Different => Outcome::Different(FieldDifference {
            path: path.to_vec(),
            space: leaf.space,
            address: leaf.address,
            element_type: leaf.element_type,
            size: leaf.size,
            board_value: board.to_snapshot_string(),
            layout_value: layout_value.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::pending_changes::PendingChangeStatus;
    use crate::layout::node_snapshot::{
        CaptureStatus, CdiReference, NodeSnapshotLifecycle, SnapshotLeafValue, SnipSnapshot,
    };
    use crate::node_tree::{build_node_config_tree, ConfigValue};

    const CDI: &str = r#"<cdi>
        <segment space="253" origin="0"><name>Config</name>
            <int size="1"><name>Mode</name></int>
            <int size="2"><name>Delay</name></int>
            <string size="8"><name>Label</name></string>
            <eventid><name>Event</name></eventid>
            <float size="4"><name>Gain</name></float>
        </segment>
        <segment space="251" origin="0"><name>User</name>
            <int size="1"><name>Level</name></int>
        </segment>
    </cdi>"#;

    fn tree(cdi: &str) -> NodeConfigTree {
        let cdi = lcc_rs::cdi::parser::parse_cdi(cdi).unwrap();
        build_node_config_tree("05.02.01.02.03.00", &cdi)
    }

    fn leaf<'a>(tree: &'a mut NodeConfigTree, name: &str) -> &'a mut LeafNode {
        fn find<'a>(nodes: &'a mut [ConfigNode], name: &str) -> Option<&'a mut LeafNode> {
            nodes.iter_mut().find_map(|node| match node {
                ConfigNode::Leaf(leaf) => (leaf.name == name).then_some(leaf),
                ConfigNode::Group(group) => find(&mut group.children, name),
            })
        }
        tree.segments
            .iter_mut()
            .find_map(|s| find(&mut s.children, name))
            .unwrap()
    }

    fn snapshot() -> NodeSnapshot {
        NodeSnapshot {
            node_key: "050201020300".to_string(),
            node_id: None,
            profile_stem: None,
            lifecycle: NodeSnapshotLifecycle::Persisted,
            captured_at: String::new(),
            capture_status: CaptureStatus::Complete,
            missing: Vec::new(),
            snip: SnipSnapshot::default(),
            cdi_ref: CdiReference {
                cache_key: String::new(),
                version: String::new(),
                fingerprint: String::new(),
            },
            config: Default::default(),
            producer_identified_events: Vec::new(),
        }
    }

    fn save(snapshot: &mut NodeSnapshot, path: &str, space: u8, address: u32, value: &str) {
        let path: Vec<String> = path.split('/').map(String::from).collect();
        snapshot.add_config_leaf(
            &path,
            SnapshotLeafValue {
                value: value.to_string(),
                space: Some(space),
                offset: Some(format!("0x{address:08X}")),
            },
        );
    }

    fn difference(
        path: &str,
        space: u8,
        address: u32,
        element_type: LeafType,
        size: u32,
        board_value: &str,
        layout_value: &str,
    ) -> FieldDifference {
        FieldDifference {
            path: path.split('/').map(String::from).collect(),
            space,
            address,
            element_type,
            size,
            board_value: board_value.to_string(),
            layout_value: layout_value.to_string(),
        }
    }

    #[test]
    fn lists_differences_in_address_order_and_counts_fields_it_cannot_compare() {
        let mut board = tree(CDI);
        let bytes = [5, 2, 1, 2, 3, 0, 0, 1];
        let hex = lcc_rs::EventID::new(bytes).to_canonical();
        for (name, value) in [
            ("Mode", ConfigValue::Int { value: 1 }),
            ("Delay", ConfigValue::Int { value: -25536 }),
            ("Label", ConfigValue::String { value: "Yard".to_string() }),
            ("Event", ConfigValue::EventId { bytes, hex }),
            ("Level", ConfigValue::Int { value: 9 }),
        ] {
            leaf(&mut board, name).value = Some(value);
        }
        // Gain did not decode.

        let mut saved = snapshot();
        save(&mut saved, "Config/Mode", 253, 0, "2");
        save(&mut saved, "Config/Delay", 253, 1, "40000");
        save(&mut saved, "Config/Label", 253, 3, "Mill");
        save(&mut saved, "Config/Event", 253, 11, "05.02.01.02.03.00.00.01");
        save(&mut saved, "Config/Gain", 253, 19, "1.5");
        save(&mut saved, "User/Level", 251, 0, "8");

        let result = compare_board(&board, &saved, &[], None);

        assert_eq!(
            result,
            BoardFields {
                differences: vec![
                    difference("User/Level", 251, 0, LeafType::Int, 1, "9", "8"),
                    difference("Config/Mode", 253, 0, LeafType::Int, 1, "1", "2"),
                    difference("Config/Label", 253, 3, LeafType::String, 8, "Yard", "Mill"),
                ],
                not_comparable: 1,
            }
        );

        // No saved value, text that is no number, and a number too big.
        let mut saved = snapshot();
        save(&mut saved, "Config/Mode", 253, 0, "300");
        save(&mut saved, "Config/Delay", 253, 1, "soon");
        save(&mut saved, "Config/Label", 253, 3, "Yard");
        let result = compare_board(&board, &saved, &[], None);
        assert_eq!(result, BoardFields { differences: vec![], not_comparable: 5 });
    }

    #[test]
    fn two_entries_at_one_address_are_one_field() {
        let mut board = tree(
            r#"<cdi><segment space="253" origin="0"><name>Config</name>
                <int size="1"><name>Mode</name></int>
                <int size="1" offset="-1"><name>Alias</name></int>
            </segment></cdi>"#,
        );
        for name in ["Mode", "Alias"] {
            leaf(&mut board, name).value = Some(ConfigValue::Int { value: 1 });
        }
        let mode = difference("Config/Mode", 253, 0, LeafType::Int, 1, "1", "2");

        // One entry comparable.
        let mut saved = snapshot();
        save(&mut saved, "Config/Mode", 253, 0, "2");
        let result = compare_board(&board, &saved, &[], None);
        assert_eq!(result, BoardFields { differences: vec![mode.clone()], not_comparable: 0 });

        // Both differ: one difference.
        save(&mut saved, "Config/Alias", 253, 0, "2");
        let result = compare_board(&board, &saved, &[], None);
        assert_eq!(result, BoardFields { differences: vec![mode], not_comparable: 0 });

        // Neither comparable: counted once.
        let result = compare_board(&board, &snapshot(), &[], None);
        assert_eq!(result, BoardFields { differences: vec![], not_comparable: 1 });
    }

    #[test]
    fn read_only_excluded_and_action_fields_are_left_out() {
        let mut board = tree(
            r#"<cdi><segment space="253" origin="0"><name>Config</name>
                <int size="1"><name>Fixed</name></int>
                <group><name>Info</name>
                    <group><name>Build</name><int size="1"><name>Version</name></int></group>
                </group>
                <int size="1"><name>Refused</name></int>
                <int size="1"><name>Live</name></int>
                <action size="1"><name>Reset</name></action>
                <int size="1"><name>Lost</name></int>
                <int size="1"><name>Mode</name></int>
            </segment></cdi>"#,
        );
        leaf(&mut board, "Fixed").read_only = true;
        match &mut board.segments[0].children[1] {
            ConfigNode::Group(group) => group.read_only = true,
            ConfigNode::Leaf(_) => panic!("Info is a group"),
        }
        leaf(&mut board, "Live").excluded_from_layout = true;
        let mut known = board.clone();
        for name in ["Refused", "Lost"] {
            leaf(&mut known, name).read_only = true;
        }
        for name in ["Fixed", "Version", "Refused", "Live", "Mode"] {
            leaf(&mut board, name).value = Some(ConfigValue::Int { value: 1 });
        }
        let mut saved = snapshot();
        for (path, address) in [
            ("Config/Fixed", 0),
            ("Config/Info/Build/Version", 1),
            ("Config/Refused", 2),
            ("Config/Live", 3),
            ("Config/Reset", 4),
            ("Config/Mode", 6),
        ] {
            save(&mut saved, path, 253, address, "2");
        }

        let result = compare_board(&board, &saved, &[], Some(&known));

        assert_eq!(
            result,
            BoardFields {
                differences: vec![difference("Config/Mode", 253, 6, LeafType::Int, 1, "1", "2")],
                not_comparable: 0,
            }
        );
    }

    #[test]
    fn a_saved_value_counts_only_at_the_address_it_was_saved_for() {
        let mut board = tree(
            r#"<cdi><segment space="253" origin="0"><name>Config</name>
                <int size="1"><name>Pin</name></int>
                <int size="1"><name>Pin</name></int>
                <int size="1"><name>Mode</name></int>
            </segment></cdi>"#,
        );
        for segment in &mut board.segments {
            for node in &mut segment.children {
                if let ConfigNode::Leaf(leaf) = node {
                    leaf.value = Some(ConfigValue::Int { value: 1 });
                }
            }
        }
        let mut saved = snapshot();
        // The second Pin's value replaced the first's; Mode is misaddressed.
        save(&mut saved, "Config/Pin", 253, 1, "2");
        save(&mut saved, "Config/Mode", 253, 9, "2");

        let result = compare_board(&board, &saved, &[], None);

        assert_eq!(
            result,
            BoardFields {
                differences: vec![difference("Config/Pin", 253, 1, LeafType::Int, 1, "1", "2")],
                not_comparable: 2,
            }
        );
    }

    #[test]
    fn a_waiting_change_of_this_board_wins_over_the_saved_value() {
        let mut board = tree(CDI);
        leaf(&mut board, "Mode").value = Some(ConfigValue::Int { value: 1 });
        let mut saved = snapshot();
        save(&mut saved, "Config/Mode", 253, 0, "1");

        let change = PendingChange {
            change_id: "c".to_string(),
            kind: PendingChangeKind::Config,
            node_key: Some("05.02.01.02.03.00".to_string()),
            space: Some(253),
            offset: Some("0x0".to_string()),
            baseline_value: "1".to_string(),
            planned_value: "7".to_string(),
            status: PendingChangeStatus::Conflict,
            error: None,
            updated_at: String::new(),
            origin: None,
        };
        let layout_value = |changes: &[PendingChange]| {
            compare_board(&board, &saved, changes, None)
                .differences
                .into_iter()
                .find(|d| d.space == 253 && d.address == 0)
                .map(|d| d.layout_value)
        };
        assert_eq!(layout_value(std::slice::from_ref(&change)), Some("7".to_string()));

        let ignored = [
            PendingChange { status: PendingChangeStatus::Applied, ..change.clone() },
            PendingChange { node_key: Some("050201020399".to_string()), ..change.clone() },
            PendingChange { kind: PendingChangeKind::BowtieEvent, ..change.clone() },
            PendingChange { space: Some(251), ..change.clone() },
        ];
        assert_eq!(layout_value(&ignored), None);
    }
}
