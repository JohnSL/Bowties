//! Re-read reconciliation (Spec 022): pure comparison of a node's saved
//! snapshot values against freshly read values, keyed by CDI named path.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::layout::node_snapshot::SnapshotValueEntry;

/// One field whose saved and freshly read values differ. A side is `None`
/// when the path exists only on the other side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldChange {
    pub path: String,
    pub space: Option<u8>,
    pub offset: Option<String>,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
}

/// Result of comparing a saved snapshot to a fresh read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RereadOutcome {
    pub values_read: usize,
    pub changes: Vec<FieldChange>,
    pub has_layout_changes: bool,
}

/// Compare saved (`previous`) and fresh leaf values by CDI path only (not
/// address). Changes are ordered by path.
pub fn reconcile_reread(
    previous: &[SnapshotValueEntry],
    fresh: &[SnapshotValueEntry],
) -> RereadOutcome {
    let by_path = |entries: &[SnapshotValueEntry]| -> BTreeMap<String, SnapshotValueEntry> {
        entries.iter().map(|e| (e.path.join("/"), e.clone())).collect()
    };
    let prev = by_path(previous);
    let new = by_path(fresh);

    let mut changes = Vec::new();
    for (path, old) in &prev {
        match new.get(path) {
            Some(n) if n.leaf.value == old.leaf.value => {}
            Some(n) => changes.push(FieldChange {
                path: path.clone(),
                space: n.leaf.space,
                offset: n.leaf.offset.clone(),
                old_value: Some(old.leaf.value.clone()),
                new_value: Some(n.leaf.value.clone()),
            }),
            None => changes.push(FieldChange {
                path: path.clone(),
                space: old.leaf.space,
                offset: old.leaf.offset.clone(),
                old_value: Some(old.leaf.value.clone()),
                new_value: None,
            }),
        }
    }
    for (path, n) in &new {
        if !prev.contains_key(path) {
            changes.push(FieldChange {
                path: path.clone(),
                space: n.leaf.space,
                offset: n.leaf.offset.clone(),
                old_value: None,
                new_value: Some(n.leaf.value.clone()),
            });
        }
    }
    changes.sort_by(|a, b| a.path.cmp(&b.path));

    RereadOutcome {
        values_read: new.len(),
        has_layout_changes: !changes.is_empty(),
        changes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::node_snapshot::{SnapshotLeafValue, SnapshotValueEntry};

    fn entry(path: &str, value: &str, offset: u32) -> SnapshotValueEntry {
        SnapshotValueEntry {
            path: path.split('/').map(str::to_string).collect(),
            leaf: SnapshotLeafValue {
                value: value.to_string(),
                space: Some(253),
                offset: Some(format!("0x{:08X}", offset)),
            },
        }
    }

    #[test]
    fn identical_values_yield_no_changes() {
        let prev = vec![entry("Seg/A", "1", 0), entry("Seg/B", "2", 4)];
        let fresh = vec![entry("Seg/B", "2", 4), entry("Seg/A", "1", 0)];
        let out = reconcile_reread(&prev, &fresh);
        assert_eq!(out.values_read, 2);
        assert!(out.changes.is_empty());
        assert!(!out.has_layout_changes);
    }

    #[test]
    fn differing_value_is_one_change_with_old_and_new() {
        let prev = vec![entry("Seg/A", "1", 0), entry("Seg/B", "2", 4)];
        let fresh = vec![entry("Seg/A", "1", 0), entry("Seg/B", "9", 4)];
        let out = reconcile_reread(&prev, &fresh);
        assert_eq!(out.values_read, 2);
        assert!(out.has_layout_changes);
        assert_eq!(
            out.changes,
            vec![FieldChange {
                path: "Seg/B".to_string(),
                space: Some(253),
                offset: Some("0x00000004".to_string()),
                old_value: Some("2".to_string()),
                new_value: Some("9".to_string()),
            }]
        );
    }

    #[test]
    fn path_on_one_side_only_is_a_change_with_none_on_the_missing_side() {
        let prev = vec![entry("Seg/Gone", "5", 0)];
        let fresh = vec![entry("Seg/New", "6", 8)];
        let out = reconcile_reread(&prev, &fresh);
        assert_eq!(out.values_read, 1);
        assert_eq!(out.changes.len(), 2);
        let gone = out.changes.iter().find(|c| c.path == "Seg/Gone").unwrap();
        assert_eq!((gone.old_value.as_deref(), gone.new_value.as_deref()), (Some("5"), None));
        let new = out.changes.iter().find(|c| c.path == "Seg/New").unwrap();
        assert_eq!((new.old_value.as_deref(), new.new_value.as_deref()), (None, Some("6")));
    }
}
