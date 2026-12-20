//! Shared constraint-state fixtures (spec 022 S6 / D1-C).
//!
//! Each JSON file under `tests/fixtures/constraint_state/` holds a connector
//! profile projection, the slot selections, a leaf path and the expected
//! constraint state. The frontend mirror
//! (`app/src/lib/utils/connectorConstraints.test.ts`) runs the same files, so
//! both evaluators are pinned to one definition.

use std::collections::BTreeMap;
use std::path::PathBuf;

use bowties_core::node_tree::{ConnectorProfile, ConnectorScalarValue};
use bowties_core::profile::constraint_state::{
    evaluate_connector_constraints_for_path, is_value_compatible, ConnectorConstraintState,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct CompatCase {
    value: ConnectorScalarValue,
    #[serde(default)]
    label: Option<String>,
    expected: bool,
}

#[derive(Deserialize)]
struct Fixture {
    profile: ConnectorProfile,
    selections: BTreeMap<String, String>,
    path: Vec<String>,
    #[serde(default)]
    compat: Vec<CompatCase>,
    expected: ConnectorConstraintState,
}

#[test]
fn every_fixture_matches_the_core_evaluator() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/constraint_state");
    let mut count = 0;
    for entry in std::fs::read_dir(&dir).expect("fixture dir") {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let fixture: Fixture = serde_json::from_str(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let state = evaluate_connector_constraints_for_path(
            &fixture.profile,
            &fixture.selections,
            &fixture.path,
        );
        assert_eq!(state, fixture.expected, "{name}: state");
        for case in &fixture.compat {
            assert_eq!(
                is_value_compatible(&state, &case.value, case.label.as_deref()),
                case.expected,
                "{name}: compat {:?} {:?}",
                case.value,
                case.label
            );
        }
        count += 1;
    }
    assert!(count >= 15, "expected the fixture set, found {count}");
}
