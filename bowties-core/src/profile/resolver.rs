//! Profile path resolution
//!
//! Converts name-based profile group paths (e.g., `"Port I/O/Line/Event#1"`)
//! to index-based tree path prefixes (e.g., `["seg:1", "elem:2", "elem:5"]`)
//! that can be matched against [`crate::node_tree::GroupNode::path`].

use std::collections::HashMap;

use lcc_rs::cdi::{Cdi, DataElement};

use crate::profile::types::StructureProfile;

/// Maps a profile group-path string to a resolved index-based path prefix.
///
/// Key:   profile group path, e.g. `"Port I/O/Line/Event#1"`
/// Value: path prefix without instance suffixes, e.g. `["seg:1", "elem:0", "elem:3"]`
pub type ProfilePathMap = HashMap<String, Vec<String>>;

/// Resolve all paths declared in a profile against the parsed CDI.
///
/// Paths that do not resolve produce a `eprintln!` warning and are excluded
/// from the returned map (so callers can gracefully skip them).
pub fn resolve_profile_paths(profile: &StructureProfile, cdi: &Cdi) -> ProfilePathMap {
    let mut map = HashMap::new();

    for decl in &profile.event_roles {
        match resolve_one_path(&decl.group_path, cdi) {
            Ok(path) => {
                map.insert(decl.group_path.clone(), path);
            }
            Err(e) => eprintln!(
                "[profile] Could not resolve event role path '{}': {}",
                decl.group_path, e
            ),
        }
    }

    for rule in &profile.relevance_rules {
        match resolve_one_path(&rule.affected_target, cdi) {
            Ok(path) => {
                map.insert(rule.affected_target.clone(), path);
            }
            Err(e) => eprintln!(
                "[profile] Could not resolve relevance rule path '{}' (rule {}): {}",
                rule.affected_target, rule.id, e
            ),
        }
        // V2: each `condition.field` is a full CDI path (cross-segment allowed),
        // not a sibling name within the affected group. Resolve it the same way.
        for condition in &rule.all_of {
            if map.contains_key(&condition.field) {
                continue;
            }
            match resolve_one_path(&condition.field, cdi) {
                Ok(path) => {
                    map.insert(condition.field.clone(), path);
                }
                Err(e) => eprintln!(
                    "[profile] Could not resolve relevance condition field '{}' (rule {}): {}",
                    condition.field, rule.id, e
                ),
            }
        }
    }

    for declaration in &profile.field_presentation {
        resolve_into(&mut map, &declaration.field_path, cdi, || {
            "field-presentation path".to_string()
        });
    }

    // V2: walk every variant overlay so that composed-overlay paths can be
    // looked up by their declared string. Duplicates across modes / variants
    // / base resolve the same way; we skip ones already in the map.
    for mode in &profile.configuration_modes {
        for variant in &mode.variants {
            for decl in &variant.overlay.event_roles {
                resolve_into(&mut map, &decl.group_path, cdi, || {
                    format!(
                        "overlay event-role path (mode {}, variant {})",
                        mode.id, variant.id
                    )
                });
            }
            for rule in &variant.overlay.relevance_rules {
                resolve_into(&mut map, &rule.affected_target, cdi, || {
                    format!(
                        "overlay relevance-rule target (mode {}, variant {}, rule {})",
                        mode.id, variant.id, rule.id
                    )
                });
                for condition in &rule.all_of {
                    resolve_into(&mut map, &condition.field, cdi, || {
                        format!(
                            "overlay relevance-condition field (mode {}, variant {}, rule {})",
                            mode.id, variant.id, rule.id
                        )
                    });
                }
            }
            for constraint in &variant.overlay.structural_constraints {
                resolve_into(&mut map, &constraint.target_path, cdi, || {
                    format!(
                        "overlay structural-constraint target (mode {}, variant {})",
                        mode.id, variant.id
                    )
                });
            }
        }
    }

    map
}

/// Insert `path`'s resolution into `map` (skipping if already present);
/// log a context-tagged warning on failure.
fn resolve_into<F: FnOnce() -> String>(
    map: &mut ProfilePathMap,
    path: &str,
    cdi: &Cdi,
    context: F,
) {
    if map.contains_key(path) {
        return;
    }
    match resolve_one_path(path, cdi) {
        Ok(resolved) => {
            map.insert(path.to_string(), resolved);
        }
        Err(e) => eprintln!(
            "[profile] Could not resolve {} '{}': {}",
            context(),
            path,
            e
        ),
    }
}

pub fn resolve_named_path(profile_path: &str, cdi: &Cdi) -> Result<Vec<String>, String> {
    resolve_one_path(profile_path, cdi)
}

/// Parse a name-based profile path and walk the CDI by name+ordinal to produce
/// an index-based path prefix (without instance suffixes).
///
/// ## Path format
/// `"Segment Name/Group Name[/#N]/..."`
/// - `#N` suffix (1-based) selects among same-named sibling groups
/// - Groups with unique names require no suffix (implicit `#1`)
/// - The first component must match a segment name
///
/// ## Name matching
/// Segment and group names may themselves contain `/` (e.g. `"Port I/O"`).
/// The resolver uses a **greedy longest-match** strategy: it tries the longest
/// possible prefix first so that a slash-in-name like `"Port I/O"` is correctly
/// recognised before the shorter `"Port I"` split.
fn resolve_one_path(profile_path: &str, cdi: &Cdi) -> Result<Vec<String>, String> {
    if profile_path.is_empty() {
        return Err("path is empty".to_string());
    }

    // ── Step 1: find the segment using greedy longest-prefix match ──────────
    let (seg_idx, mut remaining) = find_segment_prefix(profile_path, cdi).ok_or_else(|| {
        format!(
            "no segment name matches the start of path '{}'",
            profile_path
        )
    })?;

    let mut path = vec![format!("seg:{}", seg_idx)];
    let mut elements: &[DataElement] = &cdi.segments[seg_idx].elements;

    // ── Step 2: match groups one at a time from the remaining path ──────────
    while !remaining.is_empty() {
        if let Some((path_step, group, next_remaining)) = find_group_prefix(remaining, elements) {
            path.push(path_step);
            elements = &group.elements;
            remaining = next_remaining;
            continue;
        }

        if let Some(path_step) = find_leaf_step(remaining, elements) {
            path.push(path_step);
            remaining = "";
            continue;
        }

        return Err(format!(
            "no group or leaf name matches the start of remaining path '{}'",
            remaining
        ));
    }

    Ok(path)
}

/// Find the segment whose name is the **longest** prefix of `path` that is
/// followed by either `/` or end-of-string.
///
/// Returns `(segment_index, remaining_path_after_separator)` on success.
fn find_segment_prefix<'a>(path: &'a str, cdi: &Cdi) -> Option<(usize, &'a str)> {
    // Collect all candidate split positions (right after each '/' and at end).
    let mut split_positions: Vec<usize> =
        path.match_indices('/').map(|(i, _)| i).collect();
    split_positions.push(path.len());

    // Try longest candidate name first.
    for pos in split_positions.into_iter().rev() {
        let candidate_name = &path[..pos];
        if let Some(seg_idx) = cdi
            .segments
            .iter()
            .position(|s| s.name.as_deref().unwrap_or("") == candidate_name)
        {
            let remaining = if pos == path.len() {
                ""
            } else {
                &path[pos + 1..]
            };
            return Some((seg_idx, remaining));
        }
    }
    None
}

/// Find the group element whose name (plus optional `#N` ordinal suffix) is
/// the **longest** prefix of `remaining` that is followed by `/` or end.
///
/// Returns `(path_step, &Group, remaining_path_after_separator)`.
fn find_group_prefix<'a, 'e>(
    remaining: &'a str,
    elements: &'e [DataElement],
) -> Option<(String, &'e lcc_rs::cdi::Group, &'a str)> {
    let mut split_positions: Vec<usize> =
        remaining.match_indices('/').map(|(i, _)| i).collect();
    split_positions.push(remaining.len());

    for pos in split_positions.into_iter().rev() {
        let candidate = &remaining[..pos];
        let next_remaining = if pos == remaining.len() {
            ""
        } else {
            &remaining[pos + 1..]
        };

        // ── Pass 1: exact name match (whole candidate is the group name) ────
        // This handles groups whose names contain '#', e.g. "Variable #1",
        // where the '#' is part of the actual name, not an ordinal suffix.
        for (i, elem) in elements.iter().enumerate() {
            if let DataElement::Group(g) = elem {
                if g.name.as_deref().unwrap_or("") == candidate {
                    return Some((format!("elem:{}", i), g, next_remaining));
                }
            }
        }

        // ── Pass 2: base-name + ordinal (e.g. "Event#2" → 2nd "Event" group) ─
        // Only reached when no group has the exact candidate as its name.
        let (base_name, ordinal) = parse_name_ordinal(candidate);
        // Skip if parse_name_ordinal returned the whole string unchanged
        // (no '#' suffix) — that was already tried as exact match above.
        if base_name == candidate {
            continue;
        }
        let matching_groups: Vec<(usize, &'e lcc_rs::cdi::Group)> = elements
            .iter()
            .enumerate()
            .filter_map(|(i, elem)| match elem {
                DataElement::Group(g) if g.name.as_deref().unwrap_or("") == base_name => Some((i, g)),
                _ => None,
            })
            .collect();

        if matching_groups.len() == 1 {
            let (index, group) = matching_groups[0];
            let replication = usize::try_from(group.replication).unwrap_or(0);
            if replication > 1 && ordinal <= replication {
                return Some((format!("elem:{}#{}", index, ordinal), group, next_remaining));
            }
        }

        if ordinal <= matching_groups.len() {
            let (index, group) = matching_groups[ordinal - 1];
            return Some((format!("elem:{}", index), group, next_remaining));
        }
    }
    None
}

fn find_leaf_step(remaining: &str, elements: &[DataElement]) -> Option<String> {
    for (i, elem) in elements.iter().enumerate() {
        if element_name(elem) == Some(remaining) {
            return Some(format!("elem:{}", i));
        }
    }

    let (base_name, ordinal) = parse_name_ordinal(remaining);
    if base_name == remaining {
        return None;
    }

    let matching_elements: Vec<usize> = elements
        .iter()
        .enumerate()
        .filter_map(|(i, elem)| (element_name(elem) == Some(base_name)).then_some(i))
        .collect();

    matching_elements.get(ordinal - 1).map(|index| format!("elem:{}", index))
}

fn element_name(element: &DataElement) -> Option<&str> {
    match element {
        DataElement::Group(group) => group.name.as_deref(),
        DataElement::Int(element) => element.name.as_deref(),
        DataElement::String(element) => element.name.as_deref(),
        DataElement::EventId(element) => element.name.as_deref(),
        DataElement::Float(element) => element.name.as_deref(),
        DataElement::Action(element) => element.name.as_deref(),
        DataElement::Blob(element) => element.name.as_deref(),
        DataElement::Unknown(element) => element.name.as_deref(),
    }
}

/// Parse a name component into `(base_name, ordinal)`.
///
/// - `"Event#2"` → `("Event", 2)`
/// - `"Event#1"` → `("Event", 1)`
/// - `"Event"`   → `("Event", 1)` (no suffix → first match)
fn parse_name_ordinal(s: &str) -> (&str, usize) {
    if let Some(hash_pos) = s.rfind('#') {
        let base = &s[..hash_pos];
        let suffix = &s[hash_pos + 1..];
        if !suffix.is_empty() && suffix.chars().all(|ch| ch.is_ascii_digit()) {
            let ord: usize = suffix.parse().unwrap_or(1);
            (base, ord.max(1))
        } else {
            (s, 1)
        }
    } else {
        (s, 1)
    }
}

/// Strip instance suffixes from an index-based path, returning the
/// template-level path with `seg:N` and `elem:K` components.
///
/// Converts `elem:N#M` → `elem:N` so instance paths can be compared
/// against resolved profile path prefixes.
pub fn strip_instance_steps(path: &[String]) -> Vec<String> {
    path.iter()
        .map(|s| {
            // "elem:2#3" → "elem:2"
            if let Some(hash_pos) = s.find('#') {
                if s.starts_with("elem:") {
                    return s[..hash_pos].to_string();
                }
            }
            s.clone()
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── helpers ───────────────────────────────────────────────────────────────

    /// Build a minimal CDI with the structure that matches Tower-LCC's
    /// Port I/O segment for basic resolver testing.
    fn make_test_cdi() -> Cdi {
        use lcc_rs::cdi::{EventIdElement, Group, IntElement, Segment};

        // Inner Event groups (two groups both named "Event")
        let event_group_1 = DataElement::Group(Group {
            name: Some("Event".to_string()),
            description: Some("Consumer event".to_string()),
            offset: 0,
            replication: 1,
            repname: vec![],
            elements: vec![DataElement::EventId(EventIdElement {
                name: Some("Event ID".to_string()),
                description: None,
                offset: 0,
            })],
            hints: None,
        });
        let event_group_2 = DataElement::Group(Group {
            name: Some("Event".to_string()),
            description: Some("Producer event".to_string()),
            offset: 0,
            replication: 1,
            repname: vec![],
            elements: vec![DataElement::EventId(EventIdElement {
                name: Some("Event ID".to_string()),
                description: None,
                offset: 0,
            })],
            hints: None,
        });

        // Line group (replicated, contains output fn + events)
        let output_fn = DataElement::Int(IntElement {
            name: Some("Output Function".to_string()),
            description: None,
            size: 1,
            offset: 0,
            min: None,
            max: None,
            default: None,
            map: None,
            hints: None,
        });
        let line_group = DataElement::Group(Group {
            name: Some("Line".to_string()),
            description: None,
            offset: 0,
            replication: 8,
            repname: vec!["Line".to_string()],
            elements: vec![output_fn, event_group_1, event_group_2],
            hints: None,
        });

        // Port I/O segment containing Line
        let segment = Segment {
            name: Some("Port I/O".to_string()),
            description: None,
            space: 253,
            origin: 0,
            elements: vec![line_group],
        };

        Cdi {
            identification: None,
            acdi: None,
            segments: vec![segment],
        }
    }

    #[test]
    fn resolve_profile_paths_basic() {
        let cdi = make_test_cdi();
        let profile = StructureProfile {
            schema_version: "1.0".to_string(),
            node_type: crate::profile::types::ProfileNodeType {
                manufacturer: "Test".to_string(),
                model: "Test".to_string(),
            },
            firmware_version_range: None,
            event_roles: vec![crate::profile::types::EventRoleDecl {
                group_path: "Port I/O/Line/Event".to_string(),
                role: crate::profile::types::ProfileEventRole::Consumer,
                label: None,
            }],
            relevance_rules: vec![],
            field_presentation: vec![],
            field_access: vec![],
            configuration_modes: vec![],
            styles: vec![],
        };

        let map = resolve_profile_paths(&profile, &cdi);
        // "Port I/O/Line/Event" (== "#1") → seg:0, elem:0 (Line), elem:1 (first Event)
        let resolved = map.get("Port I/O/Line/Event").expect("path should resolve");
        assert_eq!(resolved, &["seg:0", "elem:0", "elem:1"]);
    }

    #[test]
    fn resolve_profile_paths_ordinal_suffix() {
        let cdi = make_test_cdi();

        let resolved_1 =
            resolve_one_path("Port I/O/Line/Event#1", &cdi).expect("should resolve");
        let resolved_2 =
            resolve_one_path("Port I/O/Line/Event#2", &cdi).expect("should resolve");

        // Event#1 = first "Event" group = elem:1 (after the Int at elem:0)
        assert_eq!(resolved_1, vec!["seg:0", "elem:0", "elem:1"]);
        // Event#2 = second "Event" group = elem:2
        assert_eq!(resolved_2, vec!["seg:0", "elem:0", "elem:2"]);
        // They must differ
        assert_ne!(resolved_1, resolved_2);
    }

    #[test]
    fn resolve_profile_paths_includes_overlay_structural_constraint_targets() {
        let cdi = make_test_cdi();
        let profile = StructureProfile {
            schema_version: "2.0".to_string(),
            node_type: crate::profile::types::ProfileNodeType {
                manufacturer: "Test".to_string(),
                model: "Test".to_string(),
            },
            firmware_version_range: None,
            event_roles: vec![],
            relevance_rules: vec![],
            field_presentation: vec![],
            field_access: vec![],
            configuration_modes: vec![crate::profile::types::ConfigurationMode {
                id: "serial-a".to_string(),
                label: "Serial A".to_string(),
                selector: crate::profile::types::Selector::StructuralSlot {
                    slot_id: "serial-a".to_string(),
                    slot_label: Some("Serial A".to_string()),
                    slot_order: 0,
                    affected_paths: vec!["Port I/O/Line/Event#2".to_string()],
                    allow_none_installed: true,
                    base_behavior_when_empty: None,
                },
                variants: vec![crate::profile::types::Variant {
                    id: "db-8in".to_string(),
                    label: "8-In".to_string(),
                    overlay: crate::profile::types::Overlay {
                        event_roles: vec![],
                        relevance_rules: vec![],
                        structural_constraints: vec![crate::profile::types::ConnectorConstraintRule {
                            target_path: "Port I/O/Line/Event#1".to_string(),
                            constraint_type: crate::profile::types::ConnectorConstraintType::HideSection,
                            line_ordinals: vec![],
                            replication_ordinals: vec![],
                            allowed_values: vec![],
                            allowed_value_labels: vec![],
                            denied_values: vec![],
                            explanation: None,
                        }],
                    },
                }],
            }],
            styles: vec![],
        };

        let map = resolve_profile_paths(&profile, &cdi);

        assert_eq!(map.get("Port I/O/Line/Event#1"), Some(&vec!["seg:0".to_string(), "elem:0".to_string(), "elem:1".to_string()]));
    }

    #[test]
    fn resolve_named_path_preserves_replicated_instance_ordinals() {
        let cdi = make_test_cdi();

        let resolved = resolve_named_path("Port I/O/Line#7", &cdi).expect("replicated instance should resolve");

        assert_eq!(resolved, vec!["seg:0".to_string(), "elem:0#7".to_string()]);
    }

    #[test]
    fn resolve_named_path_preserves_first_replicated_instance_ordinal() {
        let cdi = make_test_cdi();

        let resolved = resolve_named_path("Port I/O/Line#1", &cdi)
            .expect("first replicated instance should resolve");

        assert_eq!(resolved, vec!["seg:0".to_string(), "elem:0#1".to_string()]);
    }

    #[test]
    fn resolve_named_path_supports_leaf_targets_with_replicated_instances() {
        let cdi = make_test_cdi();

        let resolved = resolve_named_path("Port I/O/Line#7/Output Function", &cdi)
            .expect("replicated leaf path should resolve");

        assert_eq!(
            resolved,
            vec![
                "seg:0".to_string(),
                "elem:0#7".to_string(),
                "elem:0".to_string(),
            ]
        );
    }

    #[test]
    fn resolve_named_path_resolves_leaf_names_containing_a_slash() {
        let cdi = lcc_rs::cdi::parser::parse_cdi(
            r#"<cdi><segment space="1"><name>Status</name>
                <string size="22"><name>S/N</name></string>
                <string size="64"><name>DCC B/W (10 sec)</name></string>
            </segment></cdi>"#,
        )
        .expect("test CDI must parse");

        assert_eq!(
            resolve_named_path("Status/S/N", &cdi),
            Ok(vec!["seg:0".to_string(), "elem:0".to_string()])
        );
        assert_eq!(
            resolve_named_path("Status/DCC B/W (10 sec)", &cdi),
            Ok(vec!["seg:0".to_string(), "elem:1".to_string()])
        );
        assert!(resolve_named_path("Status/S/X", &cdi).is_err());
    }

    // ── parse_name_ordinal ────────────────────────────────────────────────────

    #[test]
    fn parse_name_ordinal_no_suffix_gives_ordinal_one() {
        let (base, ord) = parse_name_ordinal("Event");
        assert_eq!(base, "Event");
        assert_eq!(ord, 1);
    }

    #[test]
    fn parse_name_ordinal_ignores_non_numeric_suffixes() {
        let (base, ord) = parse_name_ordinal("Line#7/Output Function");
        assert_eq!(base, "Line#7/Output Function");
        assert_eq!(ord, 1);
    }

    #[test]
    fn parse_name_ordinal_hash_two() {
        let (base, ord) = parse_name_ordinal("Event#2");
        assert_eq!(base, "Event");
        assert_eq!(ord, 2);
    }

    #[test]
    fn parse_name_ordinal_invalid_suffix_defaults_to_one() {
        // Non-numeric suffixes are treated as part of the name, not as ordinals.
        let (base, ord) = parse_name_ordinal("Event#x");
        assert_eq!(base, "Event#x");
        assert_eq!(ord, 1);
    }

    // ── strip_instance_steps ──────────────────────────────────────────────────

    #[test]
    fn strip_instance_steps_removes_inst_steps() {
        let path = vec![
            "seg:0".to_string(),
            "elem:0#3".to_string(),
        ];
        let stripped = strip_instance_steps(&path);
        assert_eq!(stripped, vec!["seg:0", "elem:0"]);
    }

    #[test]
    fn strip_instance_steps_preserves_seg_and_elem() {
        let path = vec![
            "seg:1".to_string(),
            "elem:2#1".to_string(),
            "elem:5".to_string(),
        ];
        let stripped = strip_instance_steps(&path);
        assert_eq!(stripped, vec!["seg:1", "elem:2", "elem:5"]);
    }

    // ── find_segment_prefix ────────────────────────────────────────────────────

    #[test]
    fn find_segment_prefix_simple_name_match() {
        let cdi = make_test_cdi();
        // "Port I/O" is the segment name; succeeds with greedy match
        let result = find_segment_prefix("Port I/O/Line/Event", &cdi);
        let (seg_idx, remaining) = result.expect("Should match 'Port I/O'");
        assert_eq!(seg_idx, 0);
        assert_eq!(remaining, "Line/Event");
    }

    #[test]
    fn find_segment_prefix_slash_in_name_greedy_match() {
        // The segment is named "Port I/O" which contains a slash.
        // A short-match strategy would incorrectly match "Port I" if there were such a segment;
        // the greedy strategy must prefer the longer name.
        let cdi = make_test_cdi();
        let result = find_segment_prefix("Port I/O", &cdi);
        let (seg_idx, remaining) = result.expect("Should match 'Port I/O'");
        assert_eq!(seg_idx, 0);
        assert_eq!(remaining, ""); // consumed the whole path
    }

    #[test]
    fn find_segment_prefix_no_match_returns_none() {
        let cdi = make_test_cdi();
        let result = find_segment_prefix("NonExistentSegment/Foo", &cdi);
        assert!(result.is_none());
    }

    // ── resolve_one_path ──────────────────────────────────────────────────────

    #[test]
    fn resolve_one_path_segment_not_found_returns_err() {
        let cdi = make_test_cdi();
        let result = resolve_one_path("NoSuchSegment/Line", &cdi);
        assert!(result.is_err(), "Unknown segment must return Err");
    }

    #[test]
    fn resolve_one_path_group_not_found_returns_err() {
        let cdi = make_test_cdi();
        let result = resolve_one_path("Port I/O/NoSuchGroup", &cdi);
        assert!(result.is_err(), "Unknown group must return Err");
    }

    #[test]
    fn resolve_one_path_empty_returns_err() {
        let cdi = make_test_cdi();
        let result = resolve_one_path("", &cdi);
        assert!(result.is_err(), "Empty path must return Err");
    }

    // ── S2-T2 — cross-segment + leaf-targeted resolution ──────────────────────

    /// Build a CDI with two segments so cross-segment relevance rules have
    /// somewhere to resolve to:
    ///   - "Layout" segment: a leaf `Side` (Int)
    ///   - "Hardware" segment: a leaf `Detector 3` (Int) — the target whose
    ///     relevance depends on `Side`.
    fn make_two_segment_cdi() -> Cdi {
        use lcc_rs::cdi::{IntElement, Segment};

        let side_leaf = DataElement::Int(IntElement {
            name: Some("Side".to_string()),
            description: None,
            size: 1,
            offset: 0,
            min: None,
            max: None,
            default: None,
            map: None,
            hints: None,
        });
        let detector_leaf = DataElement::Int(IntElement {
            name: Some("Detector 3".to_string()),
            description: None,
            size: 1,
            offset: 0,
            min: None,
            max: None,
            default: None,
            map: None,
            hints: None,
        });

        Cdi {
            identification: None,
            acdi: None,
            segments: vec![
                Segment {
                    name: Some("Layout".to_string()),
                    description: None,
                    space: 253,
                    origin: 0,
                    elements: vec![side_leaf],
                },
                Segment {
                    name: Some("Hardware".to_string()),
                    description: None,
                    space: 253,
                    origin: 16,
                    elements: vec![detector_leaf],
                },
            ],
        }
    }

    /// S2-T2: `resolve_profile_paths` must include each `RelevanceCondition.field`
    /// path in the returned map, *including* when the controlling field lives in
    /// a different segment than the affected target (cross-segment relevance).
    ///
    /// This is the relaxation that drops the V1 "sibling-only" assumption for
    /// controlling fields.
    #[test]
    fn resolve_profile_paths_includes_relevance_condition_field_cross_segment() {
        let cdi = make_two_segment_cdi();

        let profile = StructureProfile {
            schema_version: "2.0".to_string(),
            node_type: crate::profile::types::ProfileNodeType {
                manufacturer: "Test".to_string(),
                model: "Test".to_string(),
            },
            firmware_version_range: None,
            event_roles: vec![],
            relevance_rules: vec![crate::profile::types::RelevanceRule {
                id: "R001".to_string(),
                // Affected leaf in the Hardware segment.
                affected_target: "Hardware/Detector 3".to_string(),
                all_of: vec![crate::profile::types::RelevanceCondition {
                    // Controlling leaf in the Layout segment — full CDI path,
                    // *not* a sibling name.
                    field: "Layout/Side".to_string(),
                    irrelevant_when: vec![1],
                }],
                explanation: "Detector 3 is irrelevant when Side is Right".to_string(),
            }],
            field_presentation: vec![],
            field_access: vec![],
            configuration_modes: vec![],
            styles: vec![],
        };

        let map = resolve_profile_paths(&profile, &cdi);

        assert_eq!(
            map.get("Hardware/Detector 3"),
            Some(&vec!["seg:1".to_string(), "elem:0".to_string()]),
            "affected leaf in second segment must resolve"
        );
        assert_eq!(
            map.get("Layout/Side"),
            Some(&vec!["seg:0".to_string(), "elem:0".to_string()]),
            "controlling field path (cross-segment, leaf-level) must resolve too"
        );
    }

    /// S2-T2: `resolve_profile_paths` must also walk every variant overlay in
    /// `configuration_modes` and resolve the paths those overlays declare
    /// (`overlay.event_roles[].group_path`, `overlay.relevance_rules[]`
    /// targets + condition fields).  Without this, [`crate::profile::annotate_tree`]
    /// cannot look up the resolved path for a composed overlay declaration.
    #[test]
    fn resolve_profile_paths_includes_configuration_mode_overlay_paths() {
        let cdi = make_two_segment_cdi();

        let profile = StructureProfile {
            schema_version: "2.0".to_string(),
            node_type: crate::profile::types::ProfileNodeType {
                manufacturer: "Test".to_string(),
                model: "Test".to_string(),
            },
            firmware_version_range: None,
            event_roles: vec![],
            relevance_rules: vec![],
            field_presentation: vec![],
            field_access: vec![],
            configuration_modes: vec![crate::profile::types::ConfigurationMode {
                id: "side".to_string(),
                label: "Side".to_string(),
                selector: crate::profile::types::Selector::EnumField {
                    field_path: "Layout/Side".to_string(),
                },
                variants: vec![crate::profile::types::Variant {
                    id: "right".to_string(),
                    label: "Right".to_string(),
                    overlay: crate::profile::types::Overlay {
                        event_roles: vec![],
                        relevance_rules: vec![crate::profile::types::RelevanceRule {
                            id: "R001-right".to_string(),
                            affected_target: "Hardware/Detector 3".to_string(),
                            all_of: vec![crate::profile::types::RelevanceCondition {
                                field: "Layout/Side".to_string(),
                                irrelevant_when: vec![1],
                            }],
                            explanation: "irrelevant for Right".to_string(),
                        }],
                        structural_constraints: vec![],
                    },
                }],
            }],
            styles: vec![],
        };

        let map = resolve_profile_paths(&profile, &cdi);

        assert!(
            map.contains_key("Hardware/Detector 3"),
            "overlay relevance-rule target must be resolved"
        );
        assert!(
            map.contains_key("Layout/Side"),
            "overlay relevance-condition field must be resolved"
        );
    }
}
