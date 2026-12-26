//! The one place that decides whether a configuration field belongs to the
//! layout (spec 023, S5/D3).
//!
//! A profile may mark a field as excluded from the layout: its value is only
//! reported by the board, so it is shown live and never saved or compared.
//! Fields without the mark belong to the layout.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::layout::capture::{leaf_entry, walk_leaf_paths};
use crate::layout::node_snapshot::{
    capture_status_from_missing, NodeSnapshot, SnapshotValueEntry, SnapshotValueNode,
};
use crate::node_tree::{ConfigNode, ConfigValue, LeafNode, LeafType, NodeConfigTree};

fn belongs_to_layout(leaf: &LeafNode) -> bool {
    !leaf.excluded_from_layout
}

/// A board's configuration as the layout sees it. Only this module can build
/// one, so requiring it guarantees the excluded fields were left out.
#[derive(Debug, Clone, Default)]
pub struct LayoutValues {
    entries: Vec<SnapshotValueEntry>,
    missing: Vec<MissingLeaf>,
}

impl LayoutValues {
    /// Snapshot-form path/value entries of the fields that have a value.
    pub fn entries(&self) -> &[SnapshotValueEntry] {
        &self.entries
    }

    /// Fields that belong to the layout but have no value in the tree.
    /// Always empty for values taken from a saved snapshot.
    pub fn missing(&self) -> &[MissingLeaf] {
        &self.missing
    }

    #[cfg(test)]
    pub(crate) fn from_entries(entries: Vec<SnapshotValueEntry>) -> Self {
        LayoutValues { entries, missing: Vec::new() }
    }
}

/// A field of the layout that has no value.
#[derive(Debug, Clone)]
pub struct MissingLeaf {
    /// Snapshot named path, ending in the leaf name.
    pub named_path: Vec<String>,
    /// CDI index path.
    pub cdi_path: Vec<String>,
    pub space: u8,
    pub address: u32,
    pub element_type: LeafType,
}

pub fn layout_values_from_tree(tree: &NodeConfigTree) -> LayoutValues {
    let mut entries = Vec::new();
    let mut missing = Vec::new();
    for segment in &tree.segments {
        let mut hierarchy = vec![segment.name.clone()];
        walk_leaf_paths(&segment.children, &mut hierarchy, &mut |path, leaf| {
            if !belongs_to_layout(leaf) {
                return;
            }
            match leaf_entry(path, leaf) {
                Some(entry) => entries.push(entry),
                None => missing.push(MissingLeaf {
                    named_path: path.to_vec(),
                    cdi_path: leaf.path.clone(),
                    space: leaf.space,
                    address: leaf.address,
                    element_type: leaf.element_type,
                }),
            }
        });
    }
    LayoutValues { entries, missing }
}

/// A saved snapshot without the fields `tree` excludes from the layout: their
/// values, the branches that leaves empty, and their `missing` notes.
///
/// Values are matched by named path, because older layouts hold misaddressed
/// ones; a path shared with a field of the layout is kept. Entries unknown to
/// the tree are kept.
pub fn layout_snapshot(snapshot: &NodeSnapshot, tree: &NodeConfigTree) -> NodeSnapshot {
    let mut excluded_paths = HashSet::new();
    let mut layout_paths = HashSet::new();
    let mut excluded_cdi_paths = HashSet::new();
    for segment in &tree.segments {
        let mut hierarchy = vec![segment.name.clone()];
        walk_leaf_paths(&segment.children, &mut hierarchy, &mut |path, leaf| {
            if belongs_to_layout(leaf) {
                layout_paths.insert(path.to_vec());
            } else {
                excluded_paths.insert(path.to_vec());
                excluded_cdi_paths.insert(leaf.path.join("/"));
            }
        });
    }
    excluded_paths.retain(|path| !layout_paths.contains(path));

    let mut cleaned = snapshot.clone();
    remove_paths(&mut cleaned.config, &mut Vec::new(), &excluded_paths);
    // The note form is `missing_detail`: "space=.. offset=.. path=<CDI path>".
    cleaned.missing.retain(|note| {
        note.split_once(" path=")
            .is_none_or(|(_, cdi_path)| !excluded_cdi_paths.contains(cdi_path))
    });
    if cleaned.missing.len() != snapshot.missing.len() {
        cleaned.capture_status = capture_status_from_missing(&cleaned.missing);
    }
    cleaned
}

fn remove_paths(
    config: &mut BTreeMap<String, SnapshotValueNode>,
    path: &mut Vec<String>,
    removed: &HashSet<Vec<String>>,
) {
    config.retain(|key, node| {
        path.push(key.clone());
        let keep = match node {
            SnapshotValueNode::Leaf(_) => !removed.contains(path),
            SnapshotValueNode::Branch(children) => {
                let was_empty = children.is_empty();
                remove_paths(children, path, removed);
                was_empty || !children.is_empty()
            }
        };
        path.pop();
        keep
    });
}

/// The layout values held by a saved snapshot of the board `tree` describes.
pub fn layout_values_from_snapshot(
    snapshot: &NodeSnapshot,
    tree: &NodeConfigTree,
) -> LayoutValues {
    LayoutValues {
        entries: layout_snapshot(snapshot, tree).flattened_config_entries(),
        missing: Vec::new(),
    }
}

/// Values of fields excluded from the layout, as last read from a board.
#[must_use]
#[derive(Debug, Clone, Default)]
pub struct LiveValues {
    values: HashMap<(u8, u32), ConfigValue>,
}

impl LiveValues {
    /// Number of fields with a live value.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// Take the values of excluded fields out of `tree`.
pub fn split_live_values(tree: &mut NodeConfigTree) -> LiveValues {
    let mut live = LiveValues::default();
    for_each_leaf_mut(tree, &mut |leaf| {
        if !belongs_to_layout(leaf) {
            if let Some(value) = leaf.value.take() {
                live.values.insert((leaf.space, leaf.address), value);
            }
        }
    });
    live
}

/// Put `live` back onto the excluded fields of `tree`; other fields are never
/// touched.
pub fn overlay_live_values(tree: &mut NodeConfigTree, live: &LiveValues) {
    for_each_leaf_mut(tree, &mut |leaf| {
        if !belongs_to_layout(leaf) {
            if let Some(value) = live.values.get(&(leaf.space, leaf.address)) {
                leaf.value = Some(value.clone());
            }
        }
    });
}

/// Visit the fields of `tree` that belong to the layout, to change them.
pub(crate) fn for_each_layout_leaf_mut(
    tree: &mut NodeConfigTree,
    visit: &mut dyn FnMut(&mut LeafNode),
) {
    for_each_leaf_mut(tree, &mut |leaf| {
        if belongs_to_layout(leaf) {
            visit(leaf);
        }
    });
}

fn for_each_leaf_mut(tree: &mut NodeConfigTree, visit: &mut dyn FnMut(&mut LeafNode)) {
    fn walk(nodes: &mut [ConfigNode], visit: &mut dyn FnMut(&mut LeafNode)) {
        for node in nodes {
            match node {
                ConfigNode::Leaf(leaf) => visit(leaf),
                ConfigNode::Group(group) => walk(&mut group.children, visit),
            }
        }
    }
    for segment in &mut tree.segments {
        walk(&mut segment.children, visit);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::layout::node_snapshot::{missing_detail, CaptureStatus, SnapshotLeafValue};
    use crate::node_tree::build_node_config_tree;

    const CDI: &str = r#"<cdi>
        <segment space="253" origin="0"><name>Config</name>
            <int size="1"><name>Mode</name></int>
            <int size="1"><name>Version</name></int>
        </segment>
        <segment space="249" origin="0"><name>Status</name>
            <group><name>Power</name>
                <int size="1"><name>Volts</name></int>
                <int size="1"><name>Amps</name></int>
            </group>
        </segment>
    </cdi>"#;

    /// Config/Mode, Config/Version (ordinary, read-only) and the excluded
    /// Status/Power/Volts and Amps, none with a value.
    pub(crate) fn status_tree() -> NodeConfigTree {
        let cdi = lcc_rs::cdi::parser::parse_cdi(CDI).unwrap();
        let mut tree = build_node_config_tree("05.02.01.02.03.00", &cdi);
        leaf_mut(&mut tree, "Version").read_only = true;
        for name in ["Volts", "Amps"] {
            let leaf = leaf_mut(&mut tree, name);
            leaf.read_only = true;
            leaf.excluded_from_layout = true;
        }
        tree
    }

    pub(crate) fn leaf_mut<'a>(tree: &'a mut NodeConfigTree, name: &str) -> &'a mut LeafNode {
        fn find<'a>(nodes: &'a mut [ConfigNode], name: &str) -> Option<&'a mut LeafNode> {
            for node in nodes {
                match node {
                    ConfigNode::Leaf(leaf) if leaf.name == name => return Some(leaf),
                    ConfigNode::Leaf(_) => {}
                    ConfigNode::Group(group) => {
                        if let Some(found) = find(&mut group.children, name) {
                            return Some(found);
                        }
                    }
                }
            }
            None
        }
        tree.segments
            .iter_mut()
            .find_map(|segment| find(&mut segment.children, name))
            .expect("leaf")
    }

    pub(crate) fn set_int(tree: &mut NodeConfigTree, name: &str, value: i64) {
        leaf_mut(tree, name).value = Some(ConfigValue::Int { value });
    }

    #[test]
    fn layout_values_hold_only_layout_fields_and_which_of_those_have_no_value() {
        let mut tree = status_tree();
        set_int(&mut tree, "Version", 3);
        set_int(&mut tree, "Volts", 14);

        let values = layout_values_from_tree(&tree);

        let entries: Vec<_> = values
            .entries()
            .iter()
            .map(|e| (e.path.join("/"), e.leaf.value.as_str()))
            .collect();
        let missing: Vec<_> = values.missing().iter().map(|m| m.named_path.join("/")).collect();
        assert_eq!(entries, vec![("Config/Version".to_string(), "3")]);
        assert_eq!(missing, vec!["Config/Mode".to_string()]);
    }

    /// A snapshot as an older version saved it: every field, excluded or not.
    fn saved_snapshot(entries: &[&str], missing: Vec<String>) -> NodeSnapshot {
        let mut snapshot: NodeSnapshot = serde_json::from_value(serde_json::json!({
            "nodeId": "05.02.01.02.03.00",
            "capturedAt": "2026-06-01T00:00:00Z",
            "captureStatus": "partial",
            "snip": {
                "userName": "u", "userDescription": "d",
                "manufacturerName": "m", "modelName": "n"
            },
            "cdiRef": { "cacheKey": "k", "version": "1", "fingerprint": "len:1" },
            "producerIdentifiedEvents": ["0102030405060708"]
        }))
        .unwrap();
        for entry in entries {
            let path: Vec<String> = entry.split('/').map(str::to_string).collect();
            snapshot.add_config_leaf(
                &path,
                SnapshotLeafValue {
                    value: "1".into(),
                    // Deliberately not the tree's address.
                    space: Some(249),
                    offset: Some("0x00000099".into()),
                },
            );
        }
        snapshot.missing = missing;
        snapshot
    }

    fn json(snapshot: &NodeSnapshot) -> serde_json::Value {
        serde_json::to_value(snapshot).unwrap()
    }

    fn note(tree: &mut NodeConfigTree, name: &str) -> String {
        let leaf = leaf_mut(tree, name);
        missing_detail(leaf.space, "0x00000099", &leaf.path)
    }

    #[test]
    fn a_saved_snapshot_loses_its_excluded_fields_and_nothing_else() {
        let mut tree = status_tree();
        let notes = vec![note(&mut tree, "Mode"), note(&mut tree, "Amps")];
        let saved = saved_snapshot(
            &["Config/Version", "Status/Power/Volts", "Old/Unknown"],
            notes.clone(),
        );

        let cleaned = layout_snapshot(&saved, &tree);

        let mut expected = saved_snapshot(&["Config/Version", "Old/Unknown"], vec![notes[0].clone()]);
        expected.capture_status = CaptureStatus::Partial;
        assert_eq!(json(&cleaned), json(&expected));
        assert!(!cleaned.config.contains_key("Status"), "emptied branches go");
        let values = layout_values_from_snapshot(&saved, &tree);
        let paths: Vec<_> = values.entries().iter().map(|e| e.path.join("/")).collect();
        assert_eq!(paths, vec!["Config/Version", "Old/Unknown"]);

        // Dropping the last note completes the capture.
        let only_excluded = saved_snapshot(&[], vec![note(&mut tree, "Volts")]);
        assert_eq!(
            layout_snapshot(&only_excluded, &tree).capture_status,
            CaptureStatus::Complete
        );

        // Nothing excluded here: unchanged, a note-less Partial stays Partial.
        let untouched = saved_snapshot(&["Config/Version"], Vec::new());
        assert_eq!(json(&layout_snapshot(&untouched, &tree)), json(&untouched));

        // A path shared with a field of the layout is kept.
        leaf_mut(&mut tree, "Amps").name = "Volts".into();
        leaf_mut(&mut tree, "Volts").excluded_from_layout = false;
        let shared = saved_snapshot(&["Status/Power/Volts"], Vec::new());
        assert_eq!(json(&layout_snapshot(&shared, &tree)), json(&shared));
    }

    #[test]
    fn live_values_leave_a_tree_and_return_only_to_excluded_fields() {
        let mut tree = status_tree();
        set_int(&mut tree, "Mode", 1);
        set_int(&mut tree, "Volts", 14);

        let live = split_live_values(&mut tree);

        assert!(!live.is_empty());
        assert_eq!(leaf_mut(&mut tree, "Volts").value, None);
        assert_eq!(leaf_mut(&mut tree, "Mode").value, Some(ConfigValue::Int { value: 1 }));
        assert!(split_live_values(&mut tree).is_empty());

        set_int(&mut tree, "Mode", 2);
        // A field that is in the layout at a live value's address stays as it is.
        let mut unmarked = tree.clone();
        leaf_mut(&mut unmarked, "Volts").excluded_from_layout = false;
        overlay_live_values(&mut unmarked, &live);
        assert_eq!(leaf_mut(&mut unmarked, "Volts").value, None);

        overlay_live_values(&mut tree, &live);
        assert_eq!(leaf_mut(&mut tree, "Volts").value, Some(ConfigValue::Int { value: 14 }));
        assert_eq!(leaf_mut(&mut tree, "Amps").value, None);
        assert_eq!(leaf_mut(&mut tree, "Mode").value, Some(ConfigValue::Int { value: 2 }));
    }
}
