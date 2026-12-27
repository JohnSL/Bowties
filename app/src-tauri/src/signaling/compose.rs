//! `compose_block_signals` and facility-removal composition: IPC boundary: gathers compiler facts from the
//! effective layout (ADR-0015), compiles, and resolves the generated edits to
//! memory locations. Read-only: no drafts, claims, configuration writes or bus
//! activity. Pure fact extraction and path resolution live in
//! `bowties_core::signaling::slots`; the compile policy in `compiler`.

use std::collections::HashMap;

use bowties_core::{
    layout::{facilities::{ClaimedSlotKind, NodeLogicPlacement}, state::LayoutState},
    node_tree::ConfigValue,
    profile::StructureProfile,
    signaling::{
        compiler::{
            compile_block_signals, merge_release_edits, release_slots, BlockOccupancyEvents, CompileInput,
            CompileIssue, PlannedSignalResources, ReleaseTarget, SignalWiring,
        },
        slots::{
            claimed_slots_from_facilities, facility_claimed_slots, node_slot_facts, resolve_edits, LeafPathIndex,
            ResolvedEdit,
        },
        BlockSignalsRequest, ReleaseRequest,
    },
};
use serde::{Deserialize, Serialize};

use super::{index_effective_trees, occupancy_events, proposal_facts_from_layout};
use crate::state::AppState;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeBlockSignalsRequest {
    /// The facility being composed; its own claimed slots do not count as in use.
    #[serde(default)]
    pub facility_id: Option<String>,
    #[serde(default)]
    pub line: BlockSignalsRequest,
    #[serde(default)]
    pub wiring: Vec<SignalWiring>,
    /// Untracked owners (a mast or Direct Lamp row no facility claims) the
    /// modeler released. Their reset edits are merged with the recipe's and
    /// their pins and slots count as free for the recipe.
    #[serde(default)]
    pub release: Vec<ReleaseRequest>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeBlockSignalsResponse {
    /// The channel style Done saves for every signal, from the signal type.
    pub style: String,
    pub edits: Vec<ResolvedEdit>,
    /// Each signal's mast and Track Circuits (empty on removal and on issues).
    pub signal_resources: Vec<PlannedSignalResources>,
    /// The whole new Logic placement of each affected board (empty on issues).
    pub logic_placement: Vec<NodeLogicPlacement>,
    pub issues: Vec<CompileIssue>,
}

pub async fn compose(
    state: &AppState,
    request: ComposeBlockSignalsRequest,
) -> Result<ComposeBlockSignalsResponse, String> {
    let layout = state.layout_state.read().await;
    let Some(layout) = layout.as_ref() else {
        return Err("No layout is open.".to_string());
    };
    let profiles = state.profiles.read().await;
    compose_from_layout(layout, &profiles, request)
}

fn compose_from_layout(
    layout: &LayoutState,
    profiles: &HashMap<String, Option<StructureProfile>>,
    request: ComposeBlockSignalsRequest,
) -> Result<ComposeBlockSignalsResponse, String> {
    // Named releases are applied inside the facts, so the pin owners, slot
    // facts and free-slot pick below all see the released configuration.
    let facts = proposal_facts_from_layout(layout, profiles, Some(&request.line.facility_id), &request.release);
    let claimed = claimed_slots_from_facilities(
        layout.effective_facilities(),
        layout.effective_channels(),
        request.facility_id.as_deref(),
    );
    // Recompiling a saved facility: each signal keeps its mast, and the board's
    // planner keeps the facility's Logic groups where they are.
    let saved_resources: Vec<PlannedSignalResources> = request
        .facility_id
        .as_deref()
        .and_then(|id| layout.effective_facilities().facilities.iter().find(|f| f.facility_id == id))
        .and_then(|f| f.block_signals.as_ref())
        .map(|record| {
            record
                .signals
                .iter()
                .map(|s| PlannedSignalResources { signal_id: s.signal_id.clone(), resources: s.resources.clone() })
                .collect()
        })
        .unwrap_or_default();

    let occupancy: Vec<BlockOccupancyEvents> =
        request.line.blocks.iter().map(|block| occupancy_events(&facts, &block.block_id)).collect();

    // A release's edits and a dropped signal's resets must resolve too, so
    // their nodes' trees are indexed even when no signal is wired there.
    let trees = index_effective_trees(
        &facts,
        request
            .wiring
            .iter()
            .map(|w| &w.node_key)
            .chain(request.release.iter().map(|r| &r.node_key))
            .chain(saved_resources.iter().map(|r| &r.resources.node_key)),
    )?;
    let indexes: HashMap<String, LeafPathIndex<'_>> =
        trees.iter().map(|(k, t)| (k.clone(), LeafPathIndex::new(t))).collect();

    // The trees are the effective configuration (with any named release
    // applied), so slot facts already see unsaved drafts and pending offline
    // changes.
    let nodes = trees
        .iter()
        .map(|(node_key, tree)| node_slot_facts(node_key, tree, &claimed))
        .collect();

    let style = request.line.settings.signal_type.lamp_set().style_id().to_string();
    let compiled = compile_block_signals(&CompileInput {
        line: request.line,
        layout: facts.signals.clone(),
        wiring: request.wiring,
        hardware: facts.hardware.clone(),
        nodes,
        occupancy,
        saved_resources,
        logic_placement: layout.effective_facilities().logic_placement.clone(),
    });
    let mut issues = facts.release_issues.clone();
    issues.extend(compiled.issues);
    let (merged, signal_resources, logic_placement) = if issues.is_empty() {
        (
            merge_release_edits(facts.release_edits.clone(), compiled.edits),
            compiled.resources,
            compiled.placement,
        )
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };
    let edits = resolve_edits(&indexes, &merged).map_err(|e| e.to_string())?;
    Ok(ComposeBlockSignalsResponse { style, edits, signal_resources, logic_placement, issues })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FacilityRemovalClaim {
    pub node_key: String,
    pub kind: &'static str,
    pub index: u32,
    pub lamp_selection: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposeFacilityRemovalResponse {
    pub edits: Vec<ResolvedEdit>,
    pub logic_placement: Vec<NodeLogicPlacement>,
    pub issues: Vec<CompileIssue>,
    pub claims: Vec<FacilityRemovalClaim>,
}

pub async fn compose_removal(state: &AppState, facility_id: &str) -> Result<ComposeFacilityRemovalResponse, String> {
    let layout = state.layout_state.read().await;
    let Some(layout) = layout.as_ref() else {
        return Err("No layout is open.".to_string());
    };
    let profiles = state.profiles.read().await;
    compose_removal_from_layout(layout, &profiles, facility_id)
}

fn claim_kind_name(kind: ClaimedSlotKind) -> &'static str {
    match kind {
        ClaimedSlotKind::Mast => "mast",
        ClaimedSlotKind::Logic => "logic",
        ClaimedSlotKind::TrackCircuit => "trackCircuit",
        ClaimedSlotKind::DirectLamp => "directLamp",
    }
}

/// Facility removal, whatever its kind: the edits that return every slot the
/// facility claims (masts, placed Logic, Track Circuits, panel Direct Lamp rows)
/// to its unused state, built from the effective trees of the nodes that hold
/// them, each affected board's placement without the facility's groups, and the
/// claim list the edits were derived from (a Direct Lamp row carries its
/// effective Lamp Selection).
pub fn compose_removal_from_layout(
    layout: &LayoutState,
    profiles: &HashMap<String, Option<StructureProfile>>,
    facility_id: &str,
) -> Result<ComposeFacilityRemovalResponse, String> {
    let doc = layout.effective_facilities();
    if !doc.facilities.iter().any(|f| f.facility_id == facility_id) {
        return Err(format!("No facility '{facility_id}' is saved."));
    }
    let claimed = facility_claimed_slots(doc, layout.effective_channels(), facility_id);
    let facts = proposal_facts_from_layout(layout, profiles, Some(facility_id), &[]);

    let trees = index_effective_trees(&facts, claimed.iter().map(|c| &c.node_key))?;
    let indexes: HashMap<String, LeafPathIndex<'_>> =
        trees.iter().map(|(k, t)| (k.clone(), LeafPathIndex::new(t))).collect();
    let nodes: Vec<_> = trees.iter().map(|(node_key, tree)| node_slot_facts(node_key, tree, &[])).collect();

    let targets: Vec<_> = claimed.iter().map(ReleaseTarget::from).collect();
    let released = release_slots(&targets, &nodes);
    let edits = resolve_edits(&indexes, &released.edits).map_err(|e| e.to_string())?;
    let logic_placement = if released.issues.is_empty() {
        doc.logic_placement
            .iter()
            .filter(|board| board.groups.iter().any(|g| g.facility_id == facility_id))
            .map(|board| NodeLogicPlacement {
                node_key: board.node_key.clone(),
                groups: board.groups.iter().filter(|g| g.facility_id != facility_id).cloned().collect(),
            })
            .collect()
    } else {
        Vec::new()
    };
    let claims = claimed
        .iter()
        .map(|claim| {
            let lamp_selection = (claim.kind == ClaimedSlotKind::DirectLamp)
                .then(|| indexes.get(&claim.node_key))
                .flatten()
                .and_then(|index| index.leaf(&format!("Direct Lamp Control/Lamp[{}]/Lamp Selection", claim.index)))
                .and_then(|leaf| match &leaf.value {
                    Some(ConfigValue::Int { value }) if *value != 0 => Some(*value),
                    _ => None,
                });
            FacilityRemovalClaim {
                node_key: claim.node_key.clone(),
                kind: claim_kind_name(claim.kind),
                index: claim.index,
                lamp_selection,
            }
        })
        .collect();
    Ok(ComposeFacilityRemovalResponse { edits, logic_placement, issues: released.issues, claims })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panel::fixtures::*;
    use crate::signaling::propose;
    use crate::signaling::tests::{detected_block, detected_block_tree};
    use bowties_core::layout::channels::{ChannelBinding, ChannelRole};
    use bowties_core::layout::state::CapturedNode;
    use bowties_core::node_key::NodeKey;
    use bowties_core::node_tree::NodeConfigTree;
    use bowties_core::signaling::slots::ResolvedValue;
    use bowties_core::signaling::lamp_set::{LampPins, SignalLamp, SignalType};
    use bowties_core::signaling::{preview_block_signals, SelectedBlock, SignalOutputOwner};
    use crate::panel::ComposePanelRequest;
    use bowties_core::panel::compiler::PanelLampRequest;
    use crate::signaling::tests::layout_with_facilities;
    use bowties_core::layout::channels::{ChannelsDocument, InformationChannel};
    use bowties_core::layout::facilities::{
        BlockSignalsRecord, FacilitiesDocument, Facility, LitWhen, PanelEntry, PanelRecord, SignalRecord,
    };
    use bowties_core::signaling::slots::facility_claimed_slots;
    use bowties_core::signaling::{Movements, TravelDirection};

    fn lamp_path(row: u32) -> String {
        format!("Direct Lamp Control/Lamp[{row}]/")
    }

    #[test]
    fn removing_a_panel_resets_exactly_its_claimed_lamp_rows_and_lists_them() {
        let mut tree = signal_lcc_tree();
        set_int(&mut tree, "Direct Lamp Control/Lamp[2]/Lamp Selection", 3);
        set_int(&mut tree, "Direct Lamp Control/Lamp[3]/Lamp Selection", 0);
        set_int(&mut tree, "Direct Lamp Control/Lamp[4]/Lamp Selection", 5);
        set_int(&mut tree, &mast_processing(1), 1);
        let layout = layout(
            tree,
            vec![lamp_channel("l2", 2), lamp_channel("l3", 3), lamp_channel("l4", 4)],
            vec![
                panel_facility("pnl-1", "Yard", &["l2", "l3"]),
                panel_facility("pnl-2", "Depot", &["l4"]),
                abs_facility("abs-1", "Main", 1),
            ],
        );

        let out = compose_removal_from_layout(&layout, &profiles(), "pnl-1").unwrap();
        assert!(out.issues.is_empty(), "{:?}", out.issues);
        assert!(out.logic_placement.is_empty());
        assert!(out.edits.iter().any(|e| e.path.starts_with(&lamp_path(2))), "{:?}", out.edits);
        assert!(
            out.edits.iter().all(|e| e.path.starts_with(&lamp_path(2)) || e.path.starts_with(&lamp_path(3))),
            "{:?}",
            out.edits
        );
        let claims: Vec<_> = out.claims.iter().map(|c| (c.kind, c.index, c.lamp_selection)).collect();
        assert_eq!(claims, vec![("directLamp", 2, Some(3)), ("directLamp", 3, None)]);
    }

    #[test]
    fn removing_an_abs_facility_resets_its_mast_like_the_old_remove_mode() {
        let mut tree = signal_lcc_tree();
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_lamp(1), 4);
        let layout = layout(tree, vec![], vec![abs_facility("abs-1", "Main", 1)]);

        let out = compose_removal_from_layout(&layout, &profiles(), "abs-1").unwrap();
        assert!(out.issues.is_empty(), "{:?}", out.issues);
        assert!(out.edits.iter().any(|e| e.path == mast_processing(1)), "{:?}", out.edits);
        assert!(out.edits.iter().any(|e| e.path == mast_lamp(1)), "{:?}", out.edits);
        let claims: Vec<_> = out.claims.iter().map(|c| (c.kind, c.index, c.lamp_selection)).collect();
        assert_eq!(claims, vec![("mast", 1, None)]);
    }

    #[test]
    fn removing_a_three_led_facility_frees_all_three_pins() {
        let mut tree = signal_lcc_tree();
        set_int(&mut tree, &mast_processing(1), 1);
        for (rule, pin) in [(1, 3), (2, 5), (3, 1)] {
            set_int(&mut tree, &format!("Rule to Aspect/Mast[1]/Rule[{rule}]/Appearance[1]/Lamp Selection"), pin);
        }
        let mut facility = abs_facility("abs-1", "Main", 1);
        facility.block_signals.as_mut().unwrap().settings.signal_type = SignalType::SearchlightThreeLed;
        let owners = |tree: &NodeConfigTree| {
            let facts = proposal_facts_from_layout(&layout(tree.clone(), vec![], vec![]), &profiles(), Some("abs-1"), &[]);
            [3usize, 5, 1].map(|pin| facts.hardware.hosts[0].outputs[pin - 1].owner)
        };
        assert_eq!(owners(&tree), [Some(SignalOutputOwner::Mast(1)); 3]);

        let out = compose_removal_from_layout(&layout(tree.clone(), vec![], vec![facility]), &profiles(), "abs-1")
            .unwrap();
        assert!(out.issues.is_empty(), "{:?}", out.issues);
        for edit in &out.edits {
            let ResolvedValue::Config(value) = &edit.value else { panic!("a mast release has no fresh event IDs") };
            set_value(&mut tree, &edit.path, value.clone());
        }

        assert_eq!(owners(&tree), [None; 3]);
    }

    #[test]
    fn removing_an_unknown_facility_is_an_error() {
        let layout = layout(signal_lcc_tree(), vec![], vec![]);
        let err = compose_removal_from_layout(&layout, &profiles(), "nope").unwrap_err();
        assert!(err.contains("nope"), "{err}");
    }

    /// A layout with one detected block and a free Signal LCC, and a line over that block.
    fn detected_line(signal_type: SignalType) -> (LayoutState, BlockSignalsRequest, String) {
        detected_line_beside(signal_type, vec![], vec![])
    }

    /// [`detected_line`] in a layout that already holds other channels and facilities.
    fn detected_line_beside(
        signal_type: SignalType,
        other_channels: Vec<InformationChannel>,
        others: Vec<Facility>,
    ) -> (LayoutState, BlockSignalsRequest, String) {
        // The recipe reads the mast's set-aspect events, so Mast 1 needs them.
        let mut tree = signal_lcc_tree();
        for rule in 1..=3u8 {
            let value = ConfigValue::EventId { bytes: [2, 0, 0, 0, 0, 0, 1, rule], hex: String::new() };
            set_value(&mut tree, &format!("Rule to Aspect/Mast[1]/Rule[{rule}]/set aspect"), value);
        }
        let mut channels = vec![detected_block()];
        channels.extend(other_channels);
        let mut layout = layout(tree, channels, others);
        layout.record_captured(
            NodeKey::parse("05010101FF01").unwrap(),
            CapturedNode { tree: Some(detected_block_tree()), ..Default::default() },
        );
        let mut line = BlockSignalsRequest {
            facility_id: "abs:new".into(),
            facility_name: "Main".into(),
            blocks: vec![SelectedBlock {
                block_id: "block-west-yard".into(),
                name: "West Yard".into(),
                joined_to_previous: false,
                turnouts: vec![],
            }],
            ..Default::default()
        };
        line.settings.signal_type = signal_type;
        let signal_id = preview_block_signals(line.clone()).signals[0].signal_id.clone();
        (layout, line, signal_id)
    }

    fn three_pins() -> LampPins {
        [(SignalLamp::Stop, 1), (SignalLamp::Approach, 2), (SignalLamp::Clear, 3)].into()
    }

    #[test]
    fn compose_returns_the_channel_style_of_the_signal_type_with_and_without_issues() {
        for (signal_type, style) in [
            (SignalType::SearchlightTwoLed, "two-driver-rg-signal"),
            (SignalType::SearchlightThreeLed, "three-lamp-signal"),
        ] {
            for wired in [true, false] {
                let (layout, line, signal_id) = detected_line(signal_type);
                let wiring = wired
                    .then(|| SignalWiring { signal_id, node_key: BOARD.into(), pins: three_pins() })
                    .into_iter()
                    .collect();
                let request = ComposeBlockSignalsRequest {
                    facility_id: None,
                    line,
                    wiring,
                    release: vec![],
                };
                let out = compose_from_layout(&layout, &profiles(), request).unwrap();
                assert_eq!(out.issues.is_empty(), wired, "{signal_type:?}: {:?}", out.issues);
                assert_eq!(serde_json::to_value(&out).unwrap()["style"], style, "{signal_type:?} wired: {wired}");
            }
        }
    }

    #[test]
    fn preview_and_compose_name_signals_from_the_blocks_current_name() {
        let (layout, mut line, signal_id) = detected_line(SignalType::SearchlightThreeLed);
        // The list still holds the block's name from before the layout renamed it "West Yard".
        line.blocks[0].name = "Old Yard".into();
        let facts = proposal_facts_from_layout(&layout, &profiles(), Some(&line.facility_id), &[]);
        let previewed = propose(&facts, line.clone()).unwrap().signals[0].name.clone();
        assert_eq!(previewed, "West Yard East");

        let request = ComposeBlockSignalsRequest {
            facility_id: None,
            line,
            wiring: vec![SignalWiring { signal_id, node_key: BOARD.into(), pins: three_pins() }],
            release: vec![],
        };
        let out = compose_from_layout(&layout, &profiles(), request).unwrap();

        assert!(out.issues.is_empty(), "{:?}", out.issues);
        let texts = written_texts(&out.edits);
        assert!(texts.iter().any(|t| t.contains(&previewed)), "{texts:?}");
        assert!(!texts.iter().any(|t| t.contains("Old Yard")), "{texts:?}");
    }

    #[test]
    fn a_default_name_used_elsewhere_in_the_layout_is_numbered_in_preview_and_on_the_board() {
        // Another facility saved "West Yard East", and a signal channel was renamed "West Yard East 2".
        let mut other = abs_facility("abs-1", "Main", 4);
        other.block_signals.as_mut().unwrap().signals[0].name = "West Yard East".into();
        let renamed = InformationChannel {
            id: "ch-renamed".into(),
            name: "West Yard East 2".into(),
            role: ChannelRole::SignalIndication,
            binding: ChannelBinding::SignalLccOutputs { node_key: BOARD_B.into() },
            ..detected_block()
        };
        let (layout, line, signal_id) =
            detected_line_beside(SignalType::SearchlightThreeLed, vec![renamed], vec![other]);

        let facts = proposal_facts_from_layout(&layout, &profiles(), Some(&line.facility_id), &[]);
        assert_eq!(propose(&facts, line.clone()).unwrap().signals[0].name, "West Yard East 3");

        let request = ComposeBlockSignalsRequest {
            facility_id: None,
            line,
            wiring: vec![SignalWiring { signal_id, node_key: BOARD.into(), pins: three_pins() }],
            release: vec![],
        };
        let out = compose_from_layout(&layout, &profiles(), request).unwrap();

        assert!(out.issues.is_empty(), "{:?}", out.issues);
        let texts = written_texts(&out.edits);
        assert!(texts.iter().any(|t| t == "West Yard East 3"), "{texts:?}");
    }

    /// Every text value the edits write to the boards.
    fn written_texts(edits: &[ResolvedEdit]) -> Vec<String> {
        edits
            .iter()
            .filter_map(|e| match &e.value {
                ResolvedValue::Config(ConfigValue::String { value }) => Some(value.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_style_sent_in_a_preview_binding_is_ignored() {
        let (layout, line, signal_id) = detected_line(SignalType::SearchlightThreeLed);
        let mut json = serde_json::to_value(&line).unwrap();
        json["bindings"] = serde_json::json!([{
            "signalId": signal_id,
            "role": ChannelRole::SignalIndication,
            "style": "two-driver-rg-signal",
            "binding": ChannelBinding::SignalLccOutputs { node_key: BOARD.into() },
            "pins": three_pins(),
        }]);
        let line: BlockSignalsRequest = serde_json::from_value(json).expect("an old caller still parses");

        let facts = proposal_facts_from_layout(&layout, &profiles(), Some(&line.facility_id), &[]);
        let preview = propose(&facts, line).unwrap();

        assert!(preview.issues.is_empty(), "{:?}", preview.issues);
        assert_eq!(preview.signals[0].display.as_ref().unwrap().style, "three-lamp-signal");
    }

    #[test]
    fn a_direct_lamp_row_held_by_a_panel_is_facility_owned_and_cannot_be_released_by_abs() {
        let mut tree = signal_lcc_tree();
        set_int(&mut tree, "Direct Lamp Control/Lamp[2]/Lamp Selection", 3);
        let layout = layout(tree, vec![lamp_channel("lamp-2", 2)], vec![panel_facility("pnl-1", "Yard Panel", &["lamp-2"])]);
        let release = vec![ReleaseRequest { node_key: BOARD.into(), owner: SignalOutputOwner::DirectLamp(2) }];

        let facts = proposal_facts_from_layout(&layout, &profiles(), Some("abs-new"), &release);
        let host = &facts.hardware.hosts[0];
        assert_eq!(host.outputs[2].facility.as_ref().map(|f| f.facility_id.as_str()), Some("pnl-1"));

        let out = compose_from_layout(
            &layout,
            &profiles(),
            ComposeBlockSignalsRequest {
                facility_id: Some("abs-new".into()),
                line: Default::default(),
                wiring: vec![],
                release,
            },
        )
        .unwrap();
        assert_eq!(out.issues.len(), 1, "{:?}", out.issues);
        assert!(out.issues[0].detail.contains("owned by a facility and cannot be released here"));
        assert!(out.edits.is_empty());
    }

    // Two Automatic Block Signals facilities over shared blocks, plus a Panel,
    // on two Signal LCCs. Every facility is composed against the layout the
    // earlier ones saved, and its edits are applied to the boards.

    const BOARD_B: &str = "05010101FF03";
    const BOARDS: [&str; 2] = [BOARD, BOARD_B];
    const EAST: &str = "abs:east";
    const WEST: &str = "abs:west";
    const PANEL: &str = "panel:yard";

    struct Saved {
        trees: [NodeConfigTree; 2],
        channels: Vec<InformationChannel>,
        facilities: FacilitiesDocument,
        /// Every edit each facility's compose wrote, by facility id.
        written: HashMap<&'static str, Vec<ResolvedEdit>>,
    }

    fn board_at(node_key: &str) -> usize {
        let key = NodeKey::parse(node_key).unwrap();
        BOARDS.iter().position(|b| NodeKey::parse(b).unwrap() == key).expect("a signal board")
    }

    fn event_value(bytes: [u8; 8]) -> ConfigValue {
        ConfigValue::EventId { bytes, hex: String::new() }
    }

    fn set_aspect_event(board: usize, mast: u32, rule: u8) -> [u8; 8] {
        [2, board as u8 + 1, mast as u8, rule, 0, 0, 0, 1]
    }

    fn link_address(board: usize, mast: u32) -> [u8; 8] {
        [3, board as u8 + 1, mast as u8, 0, 0, 0, 0, 1]
    }

    /// Block `b{n}`'s occupied and clear events, from detector input `n`.
    fn block_events(block: &str) -> ([u8; 8], [u8; 8]) {
        let n: u8 = block[1..].parse().unwrap();
        ([5, 1, 1, 1, 1, 0, 0, 2 * n - 1], [5, 1, 1, 1, 1, 0, 0, 2 * n])
    }

    impl Saved {
        /// Two boards with free outputs and four detected blocks; no facility yet.
        fn blank() -> Self {
            let trees = [0, 1].map(|board| {
                let mut tree = signal_lcc_tree();
                tree.node_id = ["05.01.01.01.FF.02", "05.01.01.01.FF.03"][board].into();
                let mut values = Vec::new();
                for mast in 1..=4 {
                    values.push((format!("Rule to Aspect/Mast[{mast}]/Link Address"), event_value(link_address(board, mast))));
                    for rule in 1..=3 {
                        let path = format!("Rule to Aspect/Mast[{mast}]/Rule[{rule}]/set aspect");
                        values.push((path, event_value(set_aspect_event(board, mast, rule))));
                    }
                }
                set_values(&mut tree, &values);
                tree
            });
            Saved {
                trees,
                channels: (1..=4).map(|n| block_channel_on(&format!("b{n}"), n)).collect(),
                facilities: FacilitiesDocument::new(vec![]),
                written: HashMap::new(),
            }
        }

        fn layout(&self) -> LayoutState {
            let mut layout = layout_with_facilities(
                self.channels.clone(),
                self.facilities.clone(),
                Some(four_input_detector_tree()),
            );
            for (board, tree) in BOARDS.iter().zip(&self.trees) {
                layout.record_captured(
                    NodeKey::parse(board).unwrap(),
                    CapturedNode { tree: Some(tree.clone()), ..Default::default() },
                );
            }
            layout
        }

        fn apply(&mut self, facility: &'static str, edits: Vec<ResolvedEdit>) {
            for (board, tree) in BOARDS.iter().zip(&mut self.trees) {
                let values: Vec<_> = edits
                    .iter()
                    .filter(|e| board_at(&e.node_key) == board_at(board))
                    .map(|e| (e.path.clone(), e.value.config().expect("a compose has no fresh event IDs").clone()))
                    .collect();
                set_values(tree, &values);
            }
            self.written.insert(facility, edits);
        }

        /// Composes and saves a signal facility; `heads` gives each block's
        /// signal its board and header, in travel order.
        fn save_signals(&mut self, id: &'static str, direction: TravelDirection, heads: &[(&str, usize, u32)]) {
            let (line, wiring) = line_and_wiring(id, direction, heads);
            self.save_line(id, line, wiring);
        }

        /// Composes and saves a signal facility, replacing any saved one.
        fn save_line(&mut self, id: &'static str, line: BlockSignalsRequest, wiring: Vec<SignalWiring>) {
            let signal_count = wiring.len();
            let request = ComposeBlockSignalsRequest {
                facility_id: Some(id.into()),
                line: line.clone(),
                wiring,
                release: vec![],
            };
            let out = compose_from_layout(&self.layout(), &profiles(), request).unwrap();
            assert!(out.issues.is_empty(), "{id}: {:?}", out.issues);
            assert_eq!(out.signal_resources.len(), signal_count, "{id}");
            let facts = proposal_facts_from_layout(&self.layout(), &profiles(), Some(id), &[]);
            let signals = propose(&facts, line.clone())
                .unwrap()
                .signals
                .iter()
                .map(|signal| SignalRecord {
                    signal_id: signal.signal_id.clone(),
                    name: signal.name.clone(),
                    run: signal.run.clone(),
                    protected_block: signal.entrance_block_id.clone(),
                    channel_id: format!("{id}:{}", signal.signal_id),
                    resources: out
                        .signal_resources
                        .iter()
                        .find(|r| r.signal_id == signal.signal_id)
                        .expect("every signal has resources")
                        .resources
                        .clone(),
                })
                .collect();
            self.facilities.facilities.retain(|f| f.facility_id != id);
            self.facilities.facilities.push(Facility {
                facility_id: id.into(),
                template_id: "automatic-block-signals".into(),
                name: id.into(),
                slot_bindings: Default::default(),
                block_signals: Some(BlockSignalsRecord {
                    direction: line.direction,
                    movements: line.movements,
                    entrance_end: Default::default(),
                    exit_end: Default::default(),
                    blocks: line.blocks,
                    settings: line.settings,
                    signals,
                }),
                panel: None,
            });
            for placed in out.logic_placement {
                match self.facilities.logic_placement.iter_mut().find(|b| board_at(&b.node_key) == board_at(&placed.node_key)) {
                    Some(board) => *board = placed,
                    None => self.facilities.logic_placement.push(placed),
                }
            }
            self.apply(id, out.edits);
        }

        /// Composes and saves the Panel: one LED per block on board A's lunar pins.
        async fn save_panel(&mut self) {
            let entry = |n: u32, lamp_channel_id: Option<String>| PanelEntry {
                entry_id: format!("e{n}"),
                block_id: format!("b{n}"),
                lamp_channel_id,
                lit_when: None,
            };
            let request = ComposePanelRequest {
                facility_id: PANEL.into(),
                record: PanelRecord { lit_when: LitWhen::Occupied, entries: (1..=4).map(|n| entry(n, None)).collect() },
                lamps: (1..=4)
                    .map(|n| PanelLampRequest {
                        entry_id: format!("e{n}"),
                        node_key: BOARD.into(),
                        output: n * 4,
                        name: format!("B{n} LED"),
                    })
                    .collect(),
                release: vec![],
            };
            let state = AppState::new();
            *state.layout_write().await = Some(self.layout());
            *state.profiles.write().await = profiles();
            let out = crate::panel::compose(&state, request).await.unwrap();
            assert!(out.issues.is_empty(), "{:?}", out.issues);
            assert_eq!(out.assignments.len(), 4);
            let ids: Vec<String> = (1..=4).map(|n| format!("led-{n}")).collect();
            self.channels.extend(ids.iter().zip(&out.assignments).map(|(id, a)| lamp_channel(id, a.row)));
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            let mut facility = panel_facility(PANEL, "Yard", &ids);
            facility.panel = Some(PanelRecord {
                lit_when: LitWhen::Occupied,
                entries: (1..=4).map(|n| entry(n, Some(format!("led-{n}")))).collect(),
            });
            self.facilities.facilities.push(facility);
            self.apply(PANEL, out.edits);
        }

        fn signals(&self, id: &str) -> &[SignalRecord] {
            let facility = self.facilities.facilities.iter().find(|f| f.facility_id == id).unwrap();
            &facility.block_signals.as_ref().unwrap().signals
        }

        fn group(&self, signal_id: &str) -> (usize, u32, u32) {
            self.facilities
                .logic_placement
                .iter()
                .flat_map(|b| b.groups.iter().map(|g| (board_at(&b.node_key), g)))
                .find(|(_, g)| g.signal_id == signal_id)
                .map(|(board, g)| (board, g.first, g.length))
                .expect("a placed Logic group")
        }

        /// The `(board, slot group)` prefixes a facility owns, e.g. `Conditionals/Logic[2]`.
        fn owned_slots(&self, id: &str) -> Vec<(usize, String)> {
            let claimed = facility_claimed_slots(&self.facilities, &ChannelsDocument::new(self.channels.clone()), id);
            claimed
                .iter()
                .map(|c| {
                    let slot = match c.kind {
                        ClaimedSlotKind::Mast => format!("Rule to Aspect/Mast[{}]/", c.index),
                        ClaimedSlotKind::Logic => format!("Conditionals/Logic[{}]/", c.index),
                        ClaimedSlotKind::TrackCircuit => format!("Track Circuits/Circuit[{}]/", c.index),
                        ClaimedSlotKind::DirectLamp => format!("Direct Lamp Control/Lamp[{}]/", c.index),
                    };
                    (board_at(&c.node_key), slot)
                })
                .collect()
        }

        /// The pins each facility's configuration drives, by board and pin.
        fn pin_owners(&self) -> Vec<(usize, u32, String)> {
            let facts = proposal_facts_from_layout(&self.layout(), &profiles(), None, &[]);
            assert_eq!(facts.hardware.hosts.len(), 2);
            let mut owners = Vec::new();
            for host in &facts.hardware.hosts {
                assert_eq!(host.outputs.len(), 16);
                for output in &host.outputs {
                    assert!(output.pin_claimants.len() <= 1, "pin clash: {:?}", output.pin_claimants);
                    if output.owner.is_some() {
                        let facility = output.facility.as_ref().expect("every driven pin belongs to a facility");
                        owners.push((board_at(&host.node_key), output.ordinal, facility.facility_id.clone()));
                    }
                }
            }
            owners.sort();
            owners
        }
    }

    /// The line over `heads`' blocks and each signal's header pick: header `h`
    /// has green, yellow, red and lunar on pins `4h-3` to `4h`.
    fn line_and_wiring(
        id: &str,
        direction: TravelDirection,
        heads: &[(&str, usize, u32)],
    ) -> (BlockSignalsRequest, Vec<SignalWiring>) {
        let mut line = BlockSignalsRequest {
            facility_id: id.into(),
            facility_name: id.into(),
            direction,
            blocks: heads
                .iter()
                .map(|(block, ..)| SelectedBlock {
                    block_id: (*block).into(),
                    name: block.to_uppercase(),
                    joined_to_previous: false,
                    turnouts: vec![],
                })
                .collect(),
            ..Default::default()
        };
        line.settings.signal_type = SignalType::SearchlightThreeLed;
        let wiring = preview_block_signals(line.clone())
            .signals
            .iter()
            .zip(heads)
            .map(|(signal, (_, board, header))| {
                let base = (header - 1) * 4;
                SignalWiring {
                    signal_id: signal.signal_id.clone(),
                    node_key: BOARDS[*board].into(),
                    pins: [(SignalLamp::Clear, base + 1), (SignalLamp::Approach, base + 2), (SignalLamp::Stop, base + 3)]
                        .into(),
                }
            })
            .collect();
        (line, wiring)
    }

    /// Signals 10, 20, 30, 40 and 51, 41, 31, 21 by block, board and header.
    const EAST_HEADS: [(&str, usize, u32); 4] = [("b1", 0, 1), ("b2", 0, 2), ("b3", 1, 1), ("b4", 1, 2)];
    const WEST_HEADS: [(&str, usize, u32); 4] = [("b4", 0, 3), ("b3", 0, 4), ("b2", 1, 3), ("b1", 1, 4)];

    async fn complete_layout(east: &[(&str, usize, u32)], west: &[(&str, usize, u32)]) -> Saved {
        let mut saved = Saved::blank();
        saved.save_signals(EAST, TravelDirection::Eastward, east);
        saved.save_signals(WEST, TravelDirection::Westward, west);
        saved.save_panel().await;
        saved
    }

    #[tokio::test]
    async fn two_facilities_and_a_panel_share_four_blocks_on_28_pins_each_following_its_own_direction() {
        let saved = complete_layout(&EAST_HEADS, &WEST_HEADS).await;

        let mut expected: Vec<(usize, u32, String)> = Vec::new();
        for board in [0, 1] {
            expected.extend([1, 2, 3, 5, 6, 7].map(|pin| (board, pin, EAST.to_string())));
            expected.extend([9, 10, 11, 13, 14, 15].map(|pin| (board, pin, WEST.to_string())));
        }
        expected.extend([4, 8, 12, 16].map(|pin| (0, pin, PANEL.to_string())));
        expected.sort();
        assert_eq!(expected.len(), 28);
        assert_eq!(saved.pin_owners(), expected);

        let indexes = [LeafPathIndex::new(&saved.trees[0]), LeafPathIndex::new(&saved.trees[1])];
        let value = |board: usize, path: String| indexes[board].leaf(&path).and_then(|l| l.value.clone()).expect(&path);
        let event = |board: usize, path: String| match value(board, path.clone()) {
            ConfigValue::EventId { bytes, .. } => bytes,
            other => panic!("{path}: {other:?}"),
        };
        let mut checked = 0;
        for (facility, blocks) in [(EAST, ["b1", "b2", "b3", "b4"]), (WEST, ["b4", "b3", "b2", "b1"])] {
            let signals = saved.signals(facility);
            assert_eq!(signals.iter().map(|s| s.protected_block.as_str()).collect::<Vec<_>>(), blocks);
            for (i, signal) in signals.iter().enumerate() {
                let next = signals.get(i + 1);
                let (board, first, length) = saved.group(&signal.signal_id);
                assert_eq!(board, board_at(&signal.resources.node_key));
                assert_eq!(length, if next.is_some() { 2 } else { 1 }, "{facility} {}", signal.protected_block);
                let logic = |rung: u32, leaf: &str| format!("Conditionals/Logic[{}]/{leaf}", first + rung);
                let own = |rule: u8| set_aspect_event(board, signal.resources.mast, rule);

                let (occupied, clear) = block_events(&signal.protected_block);
                assert_eq!(value(board, logic(0, "Variable #1/Source")), ConfigValue::Int { value: 0 });
                assert_eq!(event(board, logic(0, "Variable #1/set true")), occupied);
                assert_eq!(event(board, logic(0, "Variable #1/set false")), clear);
                assert_eq!(event(board, logic(0, "Action#2[1]/Action Event")), own(1));
                let Some(next) = next else {
                    assert_eq!(event(board, logic(0, "Action#2[2]/Action Event")), own(3));
                    checked += 1;
                    continue;
                };
                let [circuit] = signal.resources.track_circuits[..] else { panic!("one Track Circuit") };
                assert_eq!(
                    value(board, logic(1, "Variable #1/Source")),
                    ConfigValue::Int { value: circuit.into() }
                );
                assert_eq!(
                    event(board, format!("Track Circuits/Circuit[{circuit}]/Link Address")),
                    link_address(board_at(&next.resources.node_key), next.resources.mast)
                );
                assert_eq!(event(board, logic(1, "Action#2[1]/Action Event")), own(2));
                assert_eq!(event(board, logic(1, "Action#2[2]/Action Event")), own(3));
                checked += 1;
            }
        }
        assert_eq!(checked, 8);
    }

    /// Fails if `edits` write any leaf under `slots`, or light a pin in `pins`.
    fn assert_leaves_alone(edits: &[ResolvedEdit], slots: &[(usize, String)], pins: &[(usize, u32)], what: &str) {
        for edit in edits {
            let board = board_at(&edit.node_key);
            assert!(
                !slots.iter().any(|(b, slot)| *b == board && edit.path.starts_with(slot.as_str())),
                "{what} writes {} on board {board}",
                edit.path
            );
            if edit.path.ends_with("/Lamp Selection") {
                if let ResolvedValue::Config(ConfigValue::Int { value }) = &edit.value {
                    assert!(!pins.contains(&(board, *value as u32)), "{what} lights pin {value}: {}", edit.path);
                }
            }
        }
    }

    #[tokio::test]
    async fn editing_or_removing_one_facility_leaves_the_other_and_the_panel_untouched() {
        let overlaps: [(&str, &[(&str, usize, u32)], &[(&str, usize, u32)]); 2] = [
            ("full overlap", &EAST_HEADS, &WEST_HEADS),
            ("partial overlap", &EAST_HEADS[..3], &WEST_HEADS[..3]),
        ];
        for (overlap, east, west) in overlaps {
            let saved = complete_layout(east, west).await;
            let pin_owners = saved.pin_owners();
            for (victim, other, direction, heads) in [
                (EAST, WEST, TravelDirection::Eastward, east),
                (WEST, EAST, TravelDirection::Westward, west),
            ] {
                // Everything the other facility and the Panel own or wrote.
                let mut slots = saved.owned_slots(other);
                slots.extend(saved.owned_slots(PANEL));
                for id in [other, PANEL] {
                    let written = &saved.written[id];
                    assert!(!written.is_empty());
                    assert!(
                        written.iter().all(|e| slots
                            .iter()
                            .any(|(b, s)| *b == board_at(&e.node_key) && e.path.starts_with(s.as_str()))),
                        "{id}'s own writes all fall in the slots it owns"
                    );
                }
                let pins: Vec<(usize, u32)> =
                    pin_owners.iter().filter(|(.., f)| f != victim).map(|(b, p, _)| (*b, *p)).collect();
                assert_eq!(pins.len(), heads.len() * 3 + 4);
                let other_groups = |placement: &[NodeLogicPlacement]| {
                    let mut groups: Vec<_> = placement
                        .iter()
                        .flat_map(|b| {
                            b.groups.iter().filter(|g| g.facility_id == other).map(|g| {
                                (board_at(&b.node_key), g.first, g.length, g.signal_id.clone())
                            })
                        })
                        .collect();
                    groups.sort();
                    groups
                };
                let before = other_groups(&saved.facilities.logic_placement);
                assert_eq!(before.len(), heads.len());
                let dropped = saved.signals(victim).last().unwrap().resources.clone();
                let resets_mast = |edits: &[ResolvedEdit], node_key: &str, mast: u32| {
                    edits.iter().any(|e| {
                        board_at(&e.node_key) == board_at(node_key)
                            && e.path == mast_processing(mast)
                            && e.value == ResolvedValue::Config(ConfigValue::Int { value: 0 })
                    })
                };

                // Edit: drop the victim's last block.
                let what = format!("{overlap}: editing {victim}");
                let (line, wiring) = line_and_wiring(victim, direction, &heads[..heads.len() - 1]);
                let request = ComposeBlockSignalsRequest {
                    facility_id: Some(victim.into()),
                    line,
                    wiring,
                    release: vec![],
                };
                let out = compose_from_layout(&saved.layout(), &profiles(), request).unwrap();
                assert!(out.issues.is_empty(), "{what}: {:?}", out.issues);
                assert!(resets_mast(&out.edits, &dropped.node_key, dropped.mast), "{what}");
                assert_leaves_alone(&out.edits, &slots, &pins, &what);
                assert_eq!(other_groups(&out.logic_placement), before, "{what}");

                // Removal.
                let what = format!("{overlap}: removing {victim}");
                let out = compose_removal_from_layout(&saved.layout(), &profiles(), victim).unwrap();
                assert!(out.issues.is_empty(), "{what}: {:?}", out.issues);
                for signal in saved.signals(victim) {
                    assert!(resets_mast(&out.edits, &signal.resources.node_key, signal.resources.mast), "{what}");
                }
                assert_leaves_alone(&out.edits, &slots, &pins, &what);
                assert_eq!(other_groups(&out.logic_placement), before, "{what}");
            }
        }
    }

    /// B1 to B4 signaled both ways: the with-list signals on the eastward
    /// headers and the against-list signals on the westward ones.
    fn both_ways(direction: TravelDirection) -> (BlockSignalsRequest, Vec<SignalWiring>) {
        let (mut line, mut wiring) = line_and_wiring(EAST, direction.clone(), &EAST_HEADS);
        line.movements = Movements::BothDirections;
        let (_, against) = line_and_wiring(EAST, direction, &WEST_HEADS);
        let signals = preview_block_signals(line.clone()).signals;
        wiring.extend(signals[4..].iter().zip(against).map(|(signal, wired)| SignalWiring {
            signal_id: signal.signal_id.clone(),
            ..wired
        }));
        (line, wiring)
    }

    fn compose_saved(saved: &Saved, line: BlockSignalsRequest, wiring: Vec<SignalWiring>) -> ComposeBlockSignalsResponse {
        let request = ComposeBlockSignalsRequest { facility_id: Some(EAST.into()), line, wiring, release: vec![] };
        let out = compose_from_layout(&saved.layout(), &profiles(), request).unwrap();
        assert!(out.issues.is_empty(), "{:?}", out.issues);
        out
    }

    /// Fails if `edits` would change a value under `slots`; some must be rewritten.
    fn assert_keeps_values(saved: &Saved, edits: &[ResolvedEdit], slots: &[(usize, String)]) {
        let indexes = [LeafPathIndex::new(&saved.trees[0]), LeafPathIndex::new(&saved.trees[1])];
        let mut rewritten = 0;
        for edit in edits {
            let board = board_at(&edit.node_key);
            if !slots.iter().any(|(b, slot)| *b == board && edit.path.starts_with(slot.as_str())) {
                continue;
            }
            let current = indexes[board].leaf(&edit.path).and_then(|l| l.value.clone());
            assert_eq!(edit.value.config(), current.as_ref(), "board {board}: {}", edit.path);
            rewritten += 1;
        }
        assert!(rewritten > 0);
    }

    fn groups_of(placement: &[NodeLogicPlacement], ids: &[&str]) -> Vec<(usize, u32, u32, String)> {
        let mut groups: Vec<_> = placement
            .iter()
            .flat_map(|b| b.groups.iter().map(|g| (board_at(&b.node_key), g.first, g.length, g.signal_id.clone())))
            .filter(|g| ids.contains(&g.3.as_str()))
            .collect();
        groups.sort();
        groups
    }

    #[test]
    fn adding_and_removing_the_second_direction_leaves_the_with_list_signals_alone() {
        let mut saved = Saved::blank();
        saved.save_signals(EAST, TravelDirection::Eastward, &EAST_HEADS);
        let original = saved.signals(EAST).to_vec();
        let ids: Vec<&str> = original.iter().map(|s| s.signal_id.as_str()).collect();
        let slots = saved.owned_slots(EAST);
        let groups = groups_of(&saved.facilities.logic_placement, &ids);
        let pins = saved.pin_owners();

        // Add the second direction.
        let (line, wiring) = both_ways(TravelDirection::Eastward);
        let out = compose_saved(&saved, line.clone(), wiring.clone());
        assert_keeps_values(&saved, &out.edits, &slots);
        assert_eq!(groups_of(&out.logic_placement, &ids), groups);
        saved.save_line(EAST, line, wiring);
        assert_eq!(saved.signals(EAST).len(), 8);
        assert_eq!(&saved.signals(EAST)[..4], &original[..]);

        // Return to one direction.
        let added = saved.signals(EAST)[4..].to_vec();
        let added_ids: Vec<&str> = added.iter().map(|s| s.signal_id.as_str()).collect();
        let added_groups = groups_of(&saved.facilities.logic_placement, &added_ids);
        assert_eq!(added_groups.len(), 4);
        let (line, wiring) = line_and_wiring(EAST, TravelDirection::Eastward, &EAST_HEADS);
        let out = compose_saved(&saved, line, wiring);
        assert_keeps_values(&saved, &out.edits, &slots);
        assert_eq!(groups_of(&out.logic_placement, &ids), groups);
        assert!(groups_of(&out.logic_placement, &added_ids).is_empty());
        assert_eq!(
            out.signal_resources.iter().map(|r| r.signal_id.as_str()).collect::<Vec<_>>(),
            ids
        );
        let writes_zero = |board: usize, path: String| {
            out.edits.iter().any(|e| {
                board_at(&e.node_key) == board
                    && e.path == path
                    && e.value == ResolvedValue::Config(ConfigValue::Int { value: 0 })
            })
        };
        for signal in &added {
            let board = board_at(&signal.resources.node_key);
            assert!(writes_zero(board, mast_processing(signal.resources.mast)), "{}", signal.name);
            for circuit in &signal.resources.track_circuits {
                let path = format!("Track Circuits/Circuit[{circuit}]/");
                assert!(out.edits.iter().any(|e| board_at(&e.node_key) == board && e.path.starts_with(&path)), "{path}");
            }
        }
        for (board, first, length, _) in &added_groups {
            for logic in *first..first + length {
                assert!(writes_zero(*board, format!("Conditionals/Logic[{logic}]/Function")), "Logic {logic}");
            }
        }
        // Once written, only the with-list signals' pins are still driven.
        for (board, tree) in saved.trees.iter_mut().enumerate() {
            let values: Vec<_> = out
                .edits
                .iter()
                .filter(|e| board_at(&e.node_key) == board)
                .filter_map(|e| Some((e.path.clone(), e.value.config()?.clone())))
                .collect();
            set_values(tree, &values);
        }
        let record = saved.facilities.facilities[0].block_signals.as_mut().unwrap();
        record.signals.truncate(4);
        record.movements = Movements::OneDirection;
        assert_eq!(saved.pin_owners(), pins);
    }

    #[test]
    fn changing_the_drawn_direction_of_a_both_ways_facility_changes_nothing_on_the_boards() {
        let mut saved = Saved::blank();
        let (line, wiring) = both_ways(TravelDirection::Eastward);
        saved.save_line(EAST, line, wiring);

        let composed = |direction: TravelDirection| {
            // The signals are wired by their saved IDs, whichever way they are drawn.
            let (mut line, wiring) = both_ways(TravelDirection::Eastward);
            line.direction = direction;
            let facts = proposal_facts_from_layout(&saved.layout(), &profiles(), Some(EAST), &[]);
            let signals: Vec<_> = propose(&facts, line.clone())
                .unwrap()
                .signals
                .into_iter()
                .map(|s| (s.signal_id, s.name))
                .collect();
            (signals, serde_json::to_value(compose_saved(&saved, line, wiring)).unwrap())
        };
        let east = composed(TravelDirection::Eastward);
        let west = composed(TravelDirection::Westward);

        let kept: Vec<_> = saved.signals(EAST).iter().map(|s| (s.signal_id.clone(), s.name.clone())).collect();
        assert_eq!(west.0, kept);
        assert_eq!(east.0, kept);
        assert_eq!(west.1, east.1);
    }
}
