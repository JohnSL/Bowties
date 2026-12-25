//! Configuration read workflow: outcome of a bus read and the first-read commit.
//!
//! Owner of the rule "only a COMPLETE read may change layout state". The read
//! stage (`commands::cdi`) fills a [`ReadBuffer`] and writes nothing; this
//! module classifies the result and, for a complete first read, installs the
//! annotated tree into the layout's captured layer.

use std::collections::BTreeMap;

use bowties_core::layout::layout_values::LiveValues;
use bowties_core::memory_image::MemoryImage;
use bowties_core::layout::state::LayoutState;
use bowties_core::node_key::NodeKey;
use lcc_rs::cdi::Cdi;

use crate::diagnostics::BatchReadStat;
use crate::profile::{SharedDaughterboardLibrary, StructureProfile};

/// Profile inputs for annotating a freshly read tree: the profile, the node's
/// Configuration Mode selections, and the shared daughterboard library.
pub type ProfileContext<'a> = (
    &'a StructureProfile,
    &'a BTreeMap<String, String>,
    Option<&'a SharedDaughterboardLibrary>,
);

/// Why a read failed, when the error text allows telling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFailureReason {
    Timeout,
    ReadError,
    Offline,
}

/// How a read ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadOutcome {
    Complete,
    Failed { reason: ReadFailureReason, message: String },
    Cancelled,
}

/// Everything a read produced. Holds no layout state: the caller decides
/// whether to commit it.
#[derive(Debug)]
pub struct ReadBuffer {
    /// Raw bytes read from the node, by `(space, absolute address)`.
    pub raw: MemoryImage,
    pub total_elements: usize,
    pub successful_elements: usize,
    pub failed_elements: usize,
    pub batch_stats: Vec<BatchReadStat>,
    pub outcome: ReadOutcome,
}

/// Classify a batch error message into a failure reason.
pub fn classify_read_error(message: &str) -> ReadFailureReason {
    let lower = message.to_ascii_lowercase();
    if lower.contains("timeout") {
        ReadFailureReason::Timeout
    } else if lower.contains("connection closed")
        || lower.contains("transport terminated")
        || lower.contains("transport unhealthy")
        || lower.contains("not connected")
    {
        ReadFailureReason::Offline
    } else {
        ReadFailureReason::ReadError
    }
}

/// Flags observed by the read stage, reduced to an outcome.
#[derive(Debug, Default)]
pub struct ReadFlags {
    pub cancelled: bool,
    /// Set when a batch failed outright; carries the underlying error text.
    pub batch_error: Option<String>,
    /// Planned elements whose bytes did not all arrive (short reply or a
    /// missing chunk of a multi-chunk element).
    pub incomplete_elements: usize,
}

/// Pure classification: cancel wins, then a failed batch, then incomplete
/// elements; otherwise the read is complete. Parse failures never matter.
pub fn classify_outcome(flags: &ReadFlags) -> ReadOutcome {
    if flags.cancelled {
        return ReadOutcome::Cancelled;
    }
    if let Some(error) = &flags.batch_error {
        return ReadOutcome::Failed {
            reason: classify_read_error(error),
            message: format!(
                "Configuration read failed: {error}. Check your connection and try again."
            ),
        };
    }
    if flags.incomplete_elements > 0 {
        return ReadOutcome::Failed {
            reason: ReadFailureReason::ReadError,
            message: format!(
                "Configuration read incomplete: {} element(s) did not return all of their data. Check your connection and try again.",
                flags.incomplete_elements
            ),
        };
    }
    ReadOutcome::Complete
}

/// Build a node tree from raw read values and apply the full profile metadata
/// (roles, connector profile, unknown variants) exactly as `get_node_tree`
/// does, so a tree installed from it is already `profile_applied`. Shared by
/// the first read and the re-read.
pub fn build_annotated_tree(
    node_id: &str,
    cdi: &Cdi,
    raw: &MemoryImage,
    profile_ctx: Option<ProfileContext<'_>>,
) -> bowties_core::node_tree::NodeConfigTree {
    let mut tree = bowties_core::node_tree::build_tree_from_values(node_id, cdi, raw);
    if let Some((profile, selections, shared_daughterboards)) = profile_ctx {
        crate::commands::cdi::apply_profile_metadata_to_tree(
            &mut tree, node_id, profile, shared_daughterboards, cdi, selections,
        );
    }
    tree
}

/// Commit a first read into the layout. Only a `Complete` buffer changes
/// anything. `Some` means a tree was installed, and holds the values it read
/// for fields excluded from the layout.
pub fn commit_first_read(
    ls: &mut LayoutState,
    key: &NodeKey,
    node_id: &str,
    cdi: &Cdi,
    buffer: &ReadBuffer,
    profile_ctx: Option<ProfileContext<'_>>,
    read_at: &str,
) -> Option<LiveValues> {
    if buffer.outcome != ReadOutcome::Complete {
        return None;
    }
    // Build values-only, then apply the full profile metadata (roles, connector
    // profile, unknown variants) exactly as `get_node_tree` does, so a tree
    // installed here is already `profile_applied` and needs no second pass.
    let tree = build_annotated_tree(node_id, cdi, &buffer.raw, profile_ctx);
    Some(ls.install_read_tree(key, tree, read_at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use bowties_core::layout::io::LayoutDirectoryReadData;
    use bowties_core::layout::manifest::LayoutManifest;
    use bowties_core::layout::node_snapshot::{
        CaptureStatus, CdiReference, NodeSnapshot, NodeSnapshotLifecycle, SnipSnapshot,
    };
    use bowties_core::node_tree::{build_node_config_tree, merge_config_values_by_space, ConfigNode};
    use lcc_rs::cdi::EventRole;

    const NODE: &str = "05.02.01.02.03.00";
    const CDI_XML: &str = r#"<cdi>
        <segment space="253" origin="0">
            <name>Config</name>
            <group>
                <name>Line</name>
                <eventid><name>Event</name></eventid>
            </group>
            <int size="1"><name>Mode</name></int>
        </segment>
    </cdi>"#;

    fn cdi() -> Cdi {
        lcc_rs::cdi::parser::parse_cdi(CDI_XML).unwrap()
    }

    fn key() -> NodeKey {
        NodeKey::parse(NODE).unwrap()
    }

    fn raw(mode: u8) -> MemoryImage {
        let mut image = MemoryImage::default();
        image.insert(253, 0, &[1, 2, 3, 4, 5, 6, 7, 8]);
        image.insert(253, 8, &[mode]);
        image
    }

    fn buffer(outcome: ReadOutcome, mode: u8) -> ReadBuffer {
        ReadBuffer {
            raw: raw(mode),
            total_elements: 2,
            successful_elements: 2,
            failed_elements: 0,
            batch_stats: Vec::new(),
            outcome,
        }
    }

    fn profile() -> StructureProfile {
        use crate::profile::types;
        StructureProfile {
            schema_version: "1.0".to_string(),
            node_type: types::ProfileNodeType { manufacturer: "Test".into(), model: "Node".into() },
            firmware_version_range: None,
            event_roles: vec![types::EventRoleDecl {
                group_path: "Config/Line".to_string(),
                role: types::ProfileEventRole::Producer,
                label: None,
            }],
            relevance_rules: vec![],
            field_presentation: vec![],
            field_access: vec![],
            configuration_modes: vec![],
            styles: vec![],
        }
    }

    fn layout(with_saved_mode: Option<u8>) -> LayoutState {
        let (snapshots, trees) = match with_saved_mode {
            Some(mode) => {
                let mut tree = build_node_config_tree(NODE, &cdi());
                merge_config_values_by_space(&mut tree, &raw(mode));
                (
                    vec![NodeSnapshot {
                        node_key: NODE.to_string(),
                        node_id: Some(lcc_rs::NodeID::from_hex_string(NODE).unwrap()),
                        profile_stem: None,
                        lifecycle: NodeSnapshotLifecycle::Persisted,
                        captured_at: "2026-06-28T00:00:00Z".to_string(),
                        capture_status: CaptureStatus::Complete,
                        missing: Vec::new(),
                        snip: SnipSnapshot {
                            user_name: String::new(),
                            user_description: String::new(),
                            manufacturer_name: "Acme".into(),
                            model_name: "Widget".into(),
                        },
                        cdi_ref: CdiReference {
                            cache_key: "Acme_Widget".into(),
                            version: "1.0".into(),
                            fingerprint: "abc".into(),
                        },
                        config: Default::default(),
                        producer_identified_events: Vec::new(),
                    }],
                    HashMap::from([(key(), tree)]),
                )
            }
            None => (Vec::new(), HashMap::new()),
        };
        LayoutState::from_loaded(
            std::path::PathBuf::from("/tmp/config-read-test"),
            LayoutDirectoryReadData {
                manifest: LayoutManifest::new("id".into(), "t".into(), "t".into()),
                node_snapshots: snapshots,
                bowties: Default::default(),
                pending_changes: vec![],
                recovery_occurred: false,
                channels: Default::default(),
                facilities: Default::default(),
                load_warnings: vec![],
                panel_migration: None,
            },
            HashMap::new(),
            trees,
        )
    }

    fn mode_of(tree: &bowties_core::node_tree::NodeConfigTree) -> Option<bowties_core::node_tree::ConfigValue> {
        match &tree.segments[0].children[1] {
            ConfigNode::Leaf(l) => l.value.clone(),
            _ => panic!("expected leaf"),
        }
    }

    fn event_role(tree: &bowties_core::node_tree::NodeConfigTree) -> Option<EventRole> {
        match &tree.segments[0].children[0] {
            ConfigNode::Group(g) => match &g.children[0] {
                ConfigNode::Leaf(l) => l.event_role,
                _ => panic!("expected leaf"),
            },
            _ => panic!("expected group"),
        }
    }

    // ---- outcome classification ----

    #[test]
    fn untroubled_read_is_complete() {
        assert_eq!(classify_outcome(&ReadFlags::default()), ReadOutcome::Complete);
    }

    #[test]
    fn cancel_wins_over_every_other_flag() {
        let flags = ReadFlags {
            cancelled: true,
            batch_error: Some("Timeout: x".into()),
            incomplete_elements: 3,
        };
        assert_eq!(classify_outcome(&flags), ReadOutcome::Cancelled);
    }

    #[test]
    fn failed_batch_is_a_failure_carrying_the_message_and_reason() {
        let flags = ReadFlags { batch_error: Some("Timeout: no reply".into()), ..Default::default() };
        match classify_outcome(&flags) {
            ReadOutcome::Failed { reason, message } => {
                assert_eq!(reason, ReadFailureReason::Timeout);
                assert!(message.contains("Timeout: no reply"), "{message}");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[test]
    fn short_reply_or_missing_chunk_alone_makes_the_read_failed() {
        let flags = ReadFlags { incomplete_elements: 1, ..Default::default() };
        assert!(matches!(
            classify_outcome(&flags),
            ReadOutcome::Failed { reason: ReadFailureReason::ReadError, .. }
        ));
    }

    #[test]
    fn read_errors_are_told_apart_by_their_text() {
        assert_eq!(classify_read_error("Timeout: no reply"), ReadFailureReason::Timeout);
        assert_eq!(classify_read_error("Connection closed"), ReadFailureReason::Offline);
        assert_eq!(classify_read_error("Transport terminated: gone"), ReadFailureReason::Offline);
        assert_eq!(classify_read_error("Protocol error: rejected"), ReadFailureReason::ReadError);
    }

    // ---- first-read commit ----

    #[test]
    fn complete_read_installs_an_annotated_tree_with_its_read_time() {
        let mut ls = layout(None);
        let profile = profile();
        let selections = BTreeMap::new();

        let committed = commit_first_read(
            &mut ls, &key(), NODE, &cdi(), &buffer(ReadOutcome::Complete, 7),
            Some((&profile, &selections, None)), "2026-12-13T10:00:00Z",
        );

        assert!(committed.is_some());
        let tree = ls.config_tree(&key()).expect("tree installed");
        assert_eq!(event_role(tree), Some(EventRole::Producer));
        assert!(matches!(mode_of(tree), Some(bowties_core::node_tree::ConfigValue::Int { value: 7 })));
        assert_eq!(
            ls.captured_node(&key()).unwrap().captured_at.as_deref(),
            Some("2026-12-13T10:00:00Z")
        );
        assert!(!ls.has_unsaved_capture(&key()));
    }

    #[test]
    fn failed_or_cancelled_read_leaves_a_saved_node_exactly_as_saved() {
        let outcomes = [
            ReadOutcome::Failed { reason: ReadFailureReason::Timeout, message: "x".into() },
            ReadOutcome::Cancelled,
        ];
        for outcome in outcomes {
            let mut ls = layout(Some(1));
            let committed = commit_first_read(
                &mut ls, &key(), NODE, &cdi(), &buffer(outcome, 9), None, "2026-12-13T10:00:00Z",
            );

            assert!(committed.is_none());
            assert!(!ls.has_unsaved_capture(&key()));
            assert!(ls.captured_node(&key()).map_or(true, |c| c.tree.is_none() && c.captured_at.is_none()));
            assert!(matches!(
                mode_of(ls.config_tree(&key()).unwrap()),
                Some(bowties_core::node_tree::ConfigValue::Int { value: 1 })
            ));
        }
    }

    #[test]
    fn failed_or_cancelled_read_gives_a_new_node_no_tree() {
        let outcomes = [
            ReadOutcome::Failed { reason: ReadFailureReason::ReadError, message: "x".into() },
            ReadOutcome::Cancelled,
        ];
        for outcome in outcomes {
            let mut ls = layout(None);
            let committed = commit_first_read(
                &mut ls, &key(), NODE, &cdi(), &buffer(outcome, 9), None, "2026-12-13T10:00:00Z",
            );

            assert!(committed.is_none());
            assert!(ls.config_tree(&key()).is_none());
            assert!(ls.captured_node(&key()).map_or(true, |c| c.captured_at.is_none()));
        }
    }
}
