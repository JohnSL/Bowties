//! Connector constraint-state evaluation: the one core definition of what a
//! slot selection means for a configuration leaf (hidden, disabled, allowed and
//! denied values).
//!
//! The frontend evaluator `app/src/lib/utils/connectorConstraints.ts` mirrors
//! this module; both run the shared fixtures under
//! `tests/fixtures/constraint_state/`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::node_tree::{
    ConnectorConstraint, ConnectorConstraintEffect, ConnectorProfile, ConnectorScalarValue,
    ConnectorSlot, EmptyConnectorConstraintEffect,
};

/// Effective constraint state for one leaf path under the current selections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectorConstraintState {
    pub slot_id: Option<String>,
    pub hidden: bool,
    pub disabled: bool,
    pub read_only: bool,
    pub allowed_values: Option<Vec<ConnectorScalarValue>>,
    pub denied_values: Vec<ConnectorScalarValue>,
    pub explanations: Vec<String>,
}

impl ConnectorConstraintState {
    fn initial() -> Self {
        Self {
            slot_id: None,
            hidden: false,
            disabled: false,
            read_only: false,
            allowed_values: None,
            denied_values: Vec::new(),
            explanations: Vec::new(),
        }
    }
}

/// Evaluate the constraint state for `path`. `selections` maps slot id to the
/// selected daughterboard id; a slot absent from the map has no usable
/// selection (none or unknown) and gets the slot's empty-slot behavior.
pub fn evaluate_connector_constraints_for_path(
    profile: &ConnectorProfile,
    selections: &BTreeMap<String, String>,
    path: &[String],
) -> ConnectorConstraintState {
    let Some((slot, affected_ordinal)) = find_slot_for_path(&profile.slots, path) else {
        return ConnectorConstraintState::initial();
    };

    let mut state = ConnectorConstraintState {
        slot_id: Some(slot.slot_id.clone()),
        ..ConnectorConstraintState::initial()
    };

    let Some(selected) = selections.get(&slot.slot_id) else {
        apply_empty_behavior(slot, &mut state);
        return finalize_state(state);
    };

    let rules = slot
        .supported_daughterboard_constraints
        .iter()
        .find(|candidate| &candidate.daughterboard_id == selected)
        .map(|candidate| candidate.validity_rules.as_slice())
        .unwrap_or(&[]);
    if rules.is_empty() {
        return state;
    }

    let normalized = strip_instance_steps(path);
    for rule in rules {
        if rule_matches_path(rule, &normalized, affected_ordinal, path) {
            apply_rule(rule, &mut state);
        }
    }
    finalize_state(state)
}

/// Whether a leaf value is compatible with `state`. The value is compatible
/// when none of its scalars (the value itself, plus its map label when it has
/// one) is denied and, when an allowed set is present and non-empty, at least
/// one scalar is in it. An empty allowed set counts as unrestricted.
pub fn is_value_compatible(
    state: &ConnectorConstraintState,
    value: &ConnectorScalarValue,
    map_label: Option<&str>,
) -> bool {
    let mut scalars = vec![value.clone()];
    if let Some(label) = map_label {
        scalars.push(ConnectorScalarValue::String(label.to_string()));
    }
    if scalars.iter().any(|s| state.denied_values.contains(s)) {
        return false;
    }
    match &state.allowed_values {
        Some(allowed) if !allowed.is_empty() => scalars.iter().any(|s| allowed.contains(s)),
        _ => true,
    }
}

fn find_slot_for_path<'a>(
    slots: &'a [ConnectorSlot],
    path: &[String],
) -> Option<(&'a ConnectorSlot, u32)> {
    for slot in slots {
        for (index, affected) in slot.resolved_affected_paths.iter().enumerate() {
            if is_path_prefix(affected, path) {
                return Some((slot, index as u32 + 1));
            }
        }
    }
    None
}

fn is_path_prefix(prefix: &[String], full: &[String]) -> bool {
    prefix.len() <= full.len() && prefix.iter().zip(full).all(|(a, b)| a == b)
}

fn strip_instance_steps(path: &[String]) -> Vec<String> {
    path.iter()
        .map(|step| {
            if step.starts_with("elem:") {
                step.split('#').next().unwrap_or(step).to_string()
            } else {
                step.clone()
            }
        })
        .collect()
}

fn rule_matches_path(
    rule: &ConnectorConstraint,
    normalized: &[String],
    affected_ordinal: u32,
    original: &[String],
) -> bool {
    if !rule.line_ordinals.is_empty() && !rule.line_ordinals.contains(&affected_ordinal) {
        return false;
    }
    if !is_path_prefix(&rule.resolved_path, normalized) {
        return false;
    }
    if !rule.replication_ordinals.is_empty() {
        if let Some(ordinal) = extract_replication_ordinal(&rule.resolved_path, original) {
            if !rule.replication_ordinals.contains(&ordinal) {
                return false;
            }
        }
    }
    true
}

/// The 1-based replication ordinal carried by the deepest original-path step
/// (within the rule path's length) whose base matches the rule path step.
/// `None` when no such step has a parsable `#N` suffix.
fn extract_replication_ordinal(resolved: &[String], original: &[String]) -> Option<u32> {
    for i in (0..resolved.len()).rev() {
        let Some(step) = original.get(i) else { continue };
        let Some((base, suffix)) = step.split_once('#') else { continue };
        if base == resolved[i] {
            return suffix.parse().ok();
        }
    }
    None
}

fn apply_rule(rule: &ConnectorConstraint, state: &mut ConnectorConstraintState) {
    match rule.effect {
        ConnectorConstraintEffect::Hide => state.hidden = true,
        ConnectorConstraintEffect::Disable => state.disabled = true,
        ConnectorConstraintEffect::ReadOnly => {
            state.disabled = true;
            state.read_only = true;
        }
        ConnectorConstraintEffect::AllowValues => {
            state.allowed_values =
                Some(intersect_allowed(state.allowed_values.take(), &rule.allowed_values));
        }
        ConnectorConstraintEffect::DenyValues => {
            for value in &rule.denied_values {
                if !state.denied_values.contains(value) {
                    state.denied_values.push(value.clone());
                }
            }
        }
        ConnectorConstraintEffect::Show => state.hidden = false,
    }
    if let Some(explanation) = &rule.explanation {
        if !explanation.is_empty() {
            state.explanations.push(explanation.clone());
        }
    }
}

fn apply_empty_behavior(slot: &ConnectorSlot, state: &mut ConnectorConstraintState) {
    let Some(behavior) = &slot.base_behavior_when_empty else { return };
    match behavior.effect {
        EmptyConnectorConstraintEffect::Hide => state.hidden = true,
        EmptyConnectorConstraintEffect::Disable => state.disabled = true,
        EmptyConnectorConstraintEffect::AllowValues => {
            state.allowed_values =
                Some(intersect_allowed(state.allowed_values.take(), &behavior.allowed_values));
        }
    }
    if !behavior.allowed_values.is_empty() {
        state.allowed_values =
            Some(intersect_allowed(state.allowed_values.take(), &behavior.allowed_values));
    }
}

fn intersect_allowed(
    current: Option<Vec<ConnectorScalarValue>>,
    next: &[ConnectorScalarValue],
) -> Vec<ConnectorScalarValue> {
    match current {
        None => next.to_vec(),
        Some(current) => current.into_iter().filter(|v| next.contains(v)).collect(),
    }
}

fn finalize_state(mut state: ConnectorConstraintState) -> ConnectorConstraintState {
    if state.denied_values.is_empty() {
        return state;
    }
    if let Some(allowed) = &mut state.allowed_values {
        if !allowed.is_empty() {
            allowed.retain(|v| !state.denied_values.contains(v));
        }
    }
    state
}
