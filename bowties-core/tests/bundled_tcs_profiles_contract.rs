//! Contract tests for the bundled TCS profiles (LT-50, CS-105, B-106).
//!
//! The shipping profiles are the production input under test. They are
//! evaluated against test-owned CDI structure fixtures: every field in the
//! board's `Status` segment is updated by the board itself, so it must be
//! read-only and excluded from the layout, and every other field must stay
//! editable and part of the layout. A field added to `Status` by other
//! firmware must be covered without a profile change.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use bowties_core::node_tree::{build_node_config_tree, ConfigNode, LeafNode};
use bowties_core::profile::{annotate_tree, StructureProfile};
use lcc_rs::cdi::parser::parse_cdi;

fn leaves<'a>(children: &'a [ConfigNode], found: &mut Vec<&'a LeafNode>) {
    for child in children {
        match child {
            ConfigNode::Group(group) => leaves(&group.children, found),
            ConfigNode::Leaf(leaf) => found.push(leaf),
        }
    }
}

fn assert_exactly_the_status_fields_are_live(profile_stem: &str, cdi_xml: &str) {
    const STATUS_NAME: &str = "<name>Status</name>";
    assert!(cdi_xml.contains(STATUS_NAME), "TCS test CDI must have a Status segment");
    // Stands in for a field that only some other firmware reports.
    let cdi_xml = cdi_xml.replacen(
        STATUS_NAME,
        &format!(r#"{STATUS_NAME}<int size="1"><name>Added By Firmware</name></int>"#),
        1,
    );
    let cdi = parse_cdi(&cdi_xml).expect("TCS test CDI must parse");

    let profile_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../app/src-tauri/profiles")
        .join(format!("{profile_stem}.profile.yaml"));
    let profile_yaml = fs::read_to_string(&profile_path)
        .unwrap_or_else(|error| panic!("bundled {profile_stem} profile must be readable: {error}"));
    let profile: StructureProfile = serde_yaml_ng::from_str(&profile_yaml)
        .unwrap_or_else(|error| panic!("bundled {profile_stem} profile must parse: {error}"));

    let identification = cdi
        .identification
        .as_ref()
        .expect("TCS test CDI must carry an identification");
    assert_eq!(
        identification.manufacturer.as_deref(),
        Some(profile.node_type.manufacturer.as_str())
    );
    assert_eq!(
        identification.model.as_deref(),
        Some(profile.node_type.model.as_str())
    );

    let mut tree = build_node_config_tree("tcs:test", &cdi);
    let report = annotate_tree(&mut tree, &profile, &BTreeMap::new(), &cdi);
    assert!(
        report.warnings.is_empty(),
        "unexpected annotation warnings: {:#?}",
        report.warnings
    );

    let mut status_fields = Vec::new();
    let mut unmarked_status_fields = Vec::new();
    let mut marked_other_fields = Vec::new();
    for segment in &tree.segments {
        let mut segment_leaves = Vec::new();
        leaves(&segment.children, &mut segment_leaves);
        for leaf in segment_leaves {
            if segment.name == "Status" {
                status_fields.push(leaf.name.clone());
                if !(leaf.read_only && leaf.excluded_from_layout) {
                    unmarked_status_fields.push(leaf.name.clone());
                }
            } else if leaf.read_only || leaf.excluded_from_layout {
                marked_other_fields.push(format!("{}/{}", segment.name, leaf.name));
            }
        }
    }

    assert!(
        status_fields.iter().any(|name| name == "Added By Firmware") && status_fields.len() > 1,
        "the Status segment must hold its own fields and the added one"
    );
    assert!(
        unmarked_status_fields.is_empty(),
        "Status fields that are not read-only and excluded from the layout: {unmarked_status_fields:?}"
    );
    assert!(
        marked_other_fields.is_empty(),
        "fields outside Status that are read-only or excluded: {marked_other_fields:?}"
    );
}

#[test]
fn shipping_tcs_lt_50_profile_marks_exactly_the_status_fields_as_live() {
    assert_exactly_the_status_fields_are_live(
        "Train-Control-Systems-(TCS)_LT-50",
        include_str!("fixtures/cdi/tcs-lt-50-2.4-structure.xml"),
    );
}

#[test]
fn shipping_tcs_cs_105_profile_marks_exactly_the_status_fields_as_live() {
    assert_exactly_the_status_fields_are_live(
        "Train-Control-Systems-(TCS)_CS-105",
        include_str!("fixtures/cdi/tcs-cs-105-2.2.1-structure.xml"),
    );
}

#[test]
fn shipping_tcs_b_106_profile_marks_exactly_the_status_fields_as_live() {
    assert_exactly_the_status_fields_are_live(
        "Train-Control-Systems-(TCS)_B-106",
        include_str!("fixtures/cdi/tcs-b-106-1.0-structure.xml"),
    );
}
