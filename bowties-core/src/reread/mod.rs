//! Re-read reconciliation (Spec 022): pure comparison of a node's saved
//! snapshot values against freshly read values, keyed by CDI named path.
//! Only layout values are compared (spec 023, S5/D3).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::layout::layout_values::LayoutValues;
use crate::layout::node_snapshot::SnapshotValueEntry;
use crate::layout::pending_changes::{
    DispositionStatus, PendingChange, PendingChangeDisposition, PendingChangeKind,
};
use crate::managed_fields::{Expectation, ExpectationOwner, Mismatch};
use crate::sync::classifier::{classify_sync_row, SyncClassification};
use crate::sync::field_meta::parse_offset;

/// How a changed field relates to the node's managed-field expectations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeGroup {
    Unmanaged,
    ManagedCompatible,
    Mismatch,
}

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
    pub group: ChangeGroup,
    /// The path is hidden by a hide constraint (only for unmanaged changes).
    pub hidden: bool,
    /// The expectation owner, for managed-compatible and mismatch changes.
    pub owner: Option<ExpectationOwner>,
}

/// Result of comparing a saved snapshot to a fresh read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RereadOutcome {
    pub values_read: usize,
    pub changes: Vec<FieldChange>,
    /// Waiting Config Pending Changes the fresh values settle or contradict.
    pub dispositions: Vec<PendingChangeDisposition>,
    pub has_layout_changes: bool,
}

/// Compare saved (`previous`) and fresh leaf values by CDI path only (not
/// address). Changes are ordered by path. Waiting Config `pending` rows are
/// matched to fresh leaves by space + offset and classified with
/// `classify_sync_row` (ADR-0015 captured layer; owner: this module). Each
/// change is grouped against `expectations` / `hidden_paths`. `mismatches` is
/// `check_expectations(expectations, fresh_tree)`: compliance has one input,
/// the fresh tree's values and map labels, judged by `managed_fields`.
pub fn reconcile_reread(
    previous: &LayoutValues,
    fresh: &LayoutValues,
    pending: &[PendingChange],
    expectations: &[Expectation],
    mismatches: &[Mismatch],
    hidden_paths: &BTreeSet<String>,
) -> RereadOutcome {
    let by_path = |entries: &[SnapshotValueEntry]| -> BTreeMap<String, SnapshotValueEntry> {
        entries.iter().map(|e| (e.path.join("/"), e.clone())).collect()
    };
    let prev = by_path(previous.entries());
    let new = by_path(fresh.entries());

    let change = |path: &str, space: Option<u8>, offset: Option<String>, old: Option<String>, new_value: Option<String>| {
        let (group, hidden, owner) = classify_change(path, new_value.as_deref(), expectations, mismatches, hidden_paths);
        FieldChange { path: path.to_string(), space, offset, old_value: old, new_value, group, hidden, owner }
    };
    let mut changes = Vec::new();
    for (path, old) in &prev {
        match new.get(path) {
            Some(n) if n.leaf.value == old.leaf.value => {}
            Some(n) => changes.push(change(
                path,
                n.leaf.space,
                n.leaf.offset.clone(),
                Some(old.leaf.value.clone()),
                Some(n.leaf.value.clone()),
            )),
            None => changes.push(change(
                path,
                old.leaf.space,
                old.leaf.offset.clone(),
                Some(old.leaf.value.clone()),
                None,
            )),
        }
    }
    for (path, n) in &new {
        if !prev.contains_key(path) {
            changes.push(change(path, n.leaf.space, n.leaf.offset.clone(), None, Some(n.leaf.value.clone())));
        }
    }
    changes.sort_by(|a, b| a.path.cmp(&b.path));

    let dispositions = classify_pending(&new, pending);

    RereadOutcome {
        values_read: new.len(),
        has_layout_changes: !changes.is_empty() || !dispositions.is_empty(),
        changes,
        dispositions,
    }
}

/// Group one change: a managed path is judged by its expectation (a missing
/// fresh value breaks it); any other path is unmanaged, hidden or not.
fn classify_change(
    path: &str,
    fresh_value: Option<&str>,
    expectations: &[Expectation],
    mismatches: &[Mismatch],
    hidden_paths: &BTreeSet<String>,
) -> (ChangeGroup, bool, Option<ExpectationOwner>) {
    match expectations.iter().find(|e| e.path == path) {
        Some(e) => {
            let ok = fresh_value.is_some() && !mismatches.iter().any(|m| m.expectation.path == path);
            let group = if ok { ChangeGroup::ManagedCompatible } else { ChangeGroup::Mismatch };
            (group, false, Some(e.owner.clone()))
        }
        None => (ChangeGroup::Unmanaged, hidden_paths.contains(path), None),
    }
}

/// Disposition for each waiting Config row whose leaf is in the fresh read.
/// Bus equal to baseline leaves the row Pending (no disposition); a row whose
/// leaf is absent is left for CDI-change handling.
fn classify_pending(
    fresh: &BTreeMap<String, SnapshotValueEntry>,
    pending: &[PendingChange],
) -> Vec<PendingChangeDisposition> {
    let mut out = Vec::new();
    for row in pending {
        if row.kind != PendingChangeKind::Config || !row.status.is_waiting() {
            continue;
        }
        let (Some(space), Some(address)) = (row.space, row.offset.as_deref().and_then(parse_offset)) else {
            continue;
        };
        let leaf = fresh.values().map(|e| &e.leaf).find(|l| {
            l.space == Some(space) && l.offset.as_deref().and_then(parse_offset) == Some(address)
        });
        let Some(leaf) = leaf else { continue };
        match classify_sync_row(&leaf.value, &row.baseline_value, &row.planned_value) {
            SyncClassification::AlreadyApplied => out.push(PendingChangeDisposition {
                change_id: row.change_id.clone(),
                status: DispositionStatus::AlreadyApplied,
                reason: None,
            }),
            SyncClassification::Clean => {}
            SyncClassification::Conflict => out.push(PendingChangeDisposition {
                change_id: row.change_id.clone(),
                status: DispositionStatus::Conflict,
                reason: Some(format!("changed on the node to {}", leaf.value)),
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managed_fields::{ExpectationRule, MismatchKind};
    use crate::layout::node_snapshot::{SnapshotLeafValue, SnapshotValueEntry};
    use crate::layout::pending_changes::{PendingChangeKind, PendingChangeStatus};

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

    fn values(entries: &[SnapshotValueEntry]) -> LayoutValues {
        LayoutValues::from_entries(entries.to_vec())
    }

    #[test]
    fn identical_values_yield_no_changes() {
        let prev = vec![entry("Seg/A", "1", 0), entry("Seg/B", "2", 4)];
        let fresh = vec![entry("Seg/B", "2", 4), entry("Seg/A", "1", 0)];
        let out = reconcile_reread(&values(&prev), &values(&fresh), &[], &[], &[], &BTreeSet::new());
        assert_eq!(out.values_read, 2);
        assert!(out.changes.is_empty());
        assert!(!out.has_layout_changes);
    }

    #[test]
    fn differing_value_is_one_change_with_old_and_new() {
        let prev = vec![entry("Seg/A", "1", 0), entry("Seg/B", "2", 4)];
        let fresh = vec![entry("Seg/A", "1", 0), entry("Seg/B", "9", 4)];
        let out = reconcile_reread(&values(&prev), &values(&fresh), &[], &[], &[], &BTreeSet::new());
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
                group: ChangeGroup::Unmanaged,
                hidden: false,
                owner: None,
            }]
        );
    }

    #[test]
    fn path_on_one_side_only_is_a_change_with_none_on_the_missing_side() {
        let prev = vec![entry("Seg/Gone", "5", 0)];
        let fresh = vec![entry("Seg/New", "6", 8)];
        let out = reconcile_reread(&values(&prev), &values(&fresh), &[], &[], &[], &BTreeSet::new());
        assert_eq!(out.values_read, 1);
        assert_eq!(out.changes.len(), 2);
        let gone = out.changes.iter().find(|c| c.path == "Seg/Gone").unwrap();
        assert_eq!((gone.old_value.as_deref(), gone.new_value.as_deref()), (Some("5"), None));
        let new = out.changes.iter().find(|c| c.path == "Seg/New").unwrap();
        assert_eq!((new.old_value.as_deref(), new.new_value.as_deref()), (None, Some("6")));
    }

    fn pending(id: &str, offset: u32, baseline: &str, planned: &str) -> PendingChange {
        PendingChange {
            change_id: id.to_string(),
            kind: PendingChangeKind::Config,
            node_key: Some("0201570002D9".to_string()),
            space: Some(253),
            offset: Some(format!("0x{:08X}", offset)),
            baseline_value: baseline.to_string(),
            planned_value: planned.to_string(),
            status: PendingChangeStatus::Pending,
            error: None,
            updated_at: "2026-12-16T00:00:00Z".to_string(),
            origin: None,
        }
    }

    #[test]
    fn waiting_changes_are_classified_against_fresh_values() {
        // (bus value, baseline, planned) -> expected disposition
        let cases: Vec<(&str, Option<(DispositionStatus, Option<&str>)>)> = vec![
            ("5", Some((DispositionStatus::AlreadyApplied, None))),
            ("1", None),
            ("9", Some((DispositionStatus::Conflict, Some("changed on the node to 9")))),
        ];
        for (bus, expected) in cases {
            let prev = vec![entry("Seg/A", "1", 16)];
            let fresh = vec![entry("Seg/A", bus, 16)];
            let rows = vec![pending("c1", 16, "1", "5")];
            let out = reconcile_reread(&values(&prev), &values(&fresh), &rows, &[], &[], &BTreeSet::new());
            let want: Vec<PendingChangeDisposition> = expected
                .into_iter()
                .map(|(status, reason)| PendingChangeDisposition {
                    change_id: "c1".to_string(),
                    status,
                    reason: reason.map(str::to_string),
                })
                .collect();
            assert_eq!(out.dispositions, want, "bus {bus}");
            assert_eq!(out.has_layout_changes, bus != "1" , "bus {bus}");
        }
    }

    #[test]
    fn unmatched_or_non_waiting_changes_get_no_disposition() {
        let prev = vec![entry("Seg/A", "1", 16)];
        let fresh = vec![entry("Seg/A", "1", 16)];
        let mut applied = pending("c2", 16, "1", "1");
        applied.status = PendingChangeStatus::Applied;
        let missing = pending("c3", 99, "1", "5");
        let mut other_kind = pending("c4", 16, "0", "1");
        other_kind.kind = PendingChangeKind::BowtieMetadata;
        let out = reconcile_reread(&values(&prev), &values(&fresh), &[applied, missing, other_kind], &[], &[], &BTreeSet::new());
        assert!(out.dispositions.is_empty());
        assert!(!out.has_layout_changes);
    }

    fn expectation(path: &str, rule: ExpectationRule) -> Expectation {
        Expectation {
            node_key: "0201570002D9".to_string(),
            path: path.to_string(),
            space: 253,
            offset: 0,
            rule,
            owner: ExpectationOwner::Channel {
                channel_id: "ch1".to_string(),
                name: "Signal".to_string(),
                style: "bod4".to_string(),
            },
            part_id: None,
            role: None,
            restore_value: None,
            explanations: Vec::new(),
        }
    }

    #[test]
    fn changes_are_grouped_by_expectation_and_hidden_paths() {
        use crate::node_tree::ConnectorScalarValue::Integer;
        let expectations = vec![
            expectation("Seg/Level", ExpectationRule::Restricted { allowed: vec![Integer(1), Integer(2)] }),
            expectation("Seg/Mode", ExpectationRule::Fixed(Integer(1))),
        ];
        let hidden = BTreeSet::from(["Seg/Hid".to_string()]);
        let mismatches = vec![Mismatch {
            expectation: expectations[1].clone(),
            kind: MismatchKind::ValueBreaksRule { effective_value: "3".to_string() },
            resolutions: BTreeSet::new(),
        }];
        let prev = vec![
            entry("Seg/Level", "1", 0),
            entry("Seg/Mode", "1", 4),
            entry("Seg/Hid", "0", 8),
            entry("Seg/Other", "0", 12),
        ];
        let fresh = vec![
            entry("Seg/Level", "2", 0),
            entry("Seg/Mode", "3", 4),
            entry("Seg/Hid", "5", 8),
            entry("Seg/Other", "6", 12),
        ];
        let out = reconcile_reread(&values(&prev), &values(&fresh), &[], &expectations, &mismatches, &hidden);
        let got: Vec<(&str, ChangeGroup, bool, bool)> = out
            .changes
            .iter()
            .map(|c| (c.path.as_str(), c.group, c.hidden, c.owner.is_some()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("Seg/Hid", ChangeGroup::Unmanaged, true, false),
                ("Seg/Level", ChangeGroup::ManagedCompatible, false, true),
                ("Seg/Mode", ChangeGroup::Mismatch, false, true),
                ("Seg/Other", ChangeGroup::Unmanaged, false, false),
            ]
        );
    }

    #[test]
    fn managed_field_missing_from_the_fresh_read_is_a_mismatch() {
        use crate::node_tree::ConnectorScalarValue::Integer;
        let expectations = vec![expectation("Seg/Mode", ExpectationRule::Fixed(Integer(1)))];
        let prev = vec![entry("Seg/Mode", "1", 0)];
        let out = reconcile_reread(&values(&prev), &values(&[]), &[], &expectations, &[], &BTreeSet::new());
        assert_eq!(out.changes.len(), 1);
        assert_eq!(out.changes[0].group, ChangeGroup::Mismatch);
        assert!(out.changes[0].owner.is_some());
    }
}
