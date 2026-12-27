//! Saved-facility compile (spec 022 S8): what a saved Automatic Block Signals
//! facility produces on its nodes, built only from its saved inputs. Boards'
//! drift and outside owners must not change it.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use bowties_core::facility_check::{
    compile_saved_facility, saved_block_signals_input, saved_panel_input, saved_signal_boards_from_layout, signal_board_pins_by_channel, CannotCheckReason, SavedFacilityCompile,
    saved_signals_from_layout, layout_signal_facts,
    SavedPanelEntry, SavedPanelLamp, SavedSignalWiring,
};
use bowties_core::layout::channels::{
    ChannelBinding, ChannelOwnership, ChannelRole, ChannelsDocument, InformationChannel,
};
use bowties_core::layout::facilities::{
    BlockSignalsRecord, FacilitiesDocument, Facility, LitWhen, NodeLogicPlacement, PanelEntry, PanelRecord,
    PlacedLogicGroup, SignalRecord, SignalResources,
};
use bowties_core::panel::compiler::{
    compile_panel, PanelBoardFacts, PanelCompileInput, PanelLampRequest, PanelRowAssignment,
};
use bowties_core::signaling::{derive_line_signals, LayoutSignalFacts, OutputFacility, SignalOutput, SignalOutputOwner};
use bowties_core::signaling::lamp_set::SignalLamp;
use bowties_core::layout::io::LayoutDirectoryReadData;
use bowties_core::layout::manifest::LayoutManifest;
use bowties_core::layout::state::LayoutState;
use bowties_core::layout::types::LayoutFile;
use bowties_core::node_key::NodeKey;
use bowties_core::node_tree::{ConfigNode, ConfigValue, NodeConfigTree};
use bowties_core::profile::{make_profile_key, StructureProfile};
use bowties_core::signaling::compiler::{
    compile_block_signals, logic_function_path, mast_processing_path,
    BlockOccupancyEvents, CompileInput, NodeConfigEdit, PlannedSignalResources, SignalWiring,
};
use bowties_core::signaling::facts::{effective_trees, signal_hardware_facts};
use bowties_core::signaling::slots::node_slot_facts;
use bowties_core::signaling::{
    BlockSignalsRequest, EntranceEnd, ExitEnd, FacilitySignalSettings, Movements, SavedSignalIdentity,
    SelectedBlock, TravelDirection,
};
use common::{bare_board_tree, block_channel, detector_tree, location, set_int, DETECTOR};

const PROFILE: &str = include_str!("../../app/src-tauri/profiles/RR-CirKits_Inc._Signal-LCC.profile.yaml");
const BOARD: &str = "050101010700";
const FACILITY: &str = "abs-1";

/// The bare board with the lamps as Bowties wrote them: mast 1 red #3 / green #1,
/// mast 2 red #4 / green #2.
fn board_tree() -> NodeConfigTree {
    let mut tree = bare_board_tree();
    set_mast_lamps(&mut tree, 1, 3, 1);
    set_mast_lamps(&mut tree, 2, 4, 2);
    tree
}

/// The lamp slots the recipe writes on `mast`, with red on `red` and green on `green`
/// (Stop: red; Approach: red, green; Clear: green).
fn set_mast_lamps(tree: &mut NodeConfigTree, mast: u32, red: i64, green: i64) {
    let slot = |rule: u32, slot: u32| format!("Rule to Aspect/Mast[{mast}]/Rule[{rule}]/Appearance[{slot}]/Lamp Selection");
    set_int(tree, &slot(1, 1), red);
    set_int(tree, &slot(2, 1), red);
    set_int(tree, &slot(2, 2), green);
    set_int(tree, &slot(3, 1), green);
}

fn occupied(n: u8) -> [u8; 8] {
    [5, 1, 1, 1, 1, 0, n, 1]
}

fn clear(n: u8) -> [u8; 8] {
    let mut e = occupied(n);
    e[7] = 2;
    e
}

fn signal_channel(id: &str) -> InformationChannel {
    InformationChannel {
        id: id.to_string(),
        name: id.to_string(),
        role: ChannelRole::SignalIndication,
        style: "two-driver-rg-signal".to_string(),
        ownership: ChannelOwnership::UserOwned,
        binding: ChannelBinding::SignalLccOutputs { node_key: BOARD.to_string() },
    }
}

fn block(id: &str, name: &str) -> SelectedBlock {
    SelectedBlock { block_id: id.to_string(), name: name.to_string(), joined_to_previous: false, turnouts: vec![] }
}

fn record() -> BlockSignalsRecord {
    BlockSignalsRecord {
        direction: TravelDirection::Westward,
        movements: Movements::OneDirection,
        entrance_end: EntranceEnd::NoPlant,
        exit_end: ExitEnd::NothingBeyond,
        blocks: vec![block("blk-1", "Main 1"), block("blk-2", "Main 2")],
        settings: FacilitySignalSettings::default(),
        signals: vec![
            SignalRecord {
                signal_id: "sig-a".into(),
                name: "Main 1 West".into(),
                run: bowties_core::signaling::SignalRun::WithList,
                protected_block: "blk-1".into(),
                channel_id: "ch-sig-a".into(),
                resources: SignalResources { node_key: BOARD.into(), mast: 1, track_circuits: vec![1] },
            },
            SignalRecord {
                signal_id: "sig-b".into(),
                name: "Main 2 West".into(),
                run: bowties_core::signaling::SignalRun::WithList,
                protected_block: "blk-2".into(),
                channel_id: "ch-sig-b".into(),
                resources: SignalResources { node_key: BOARD.into(), mast: 2, track_circuits: vec![] },
            },
        ],
    }
}

fn facility(record: BlockSignalsRecord) -> Facility {
    Facility {
        facility_id: FACILITY.into(),
        template_id: "automatic-block-signals".into(),
        name: "Main ABS".into(),
        slot_bindings: BTreeMap::from([(
            "signals".to_string(),
            vec!["ch-sig-a".to_string(), "ch-sig-b".to_string()],
        )]),
        block_signals: Some(record),
        panel: None,
    }
}

fn placement() -> Vec<NodeLogicPlacement> {
    vec![NodeLogicPlacement {
        node_key: BOARD.into(),
        groups: vec![
            PlacedLogicGroup { facility_id: FACILITY.into(), signal_id: "sig-a".into(), first: 1, length: 2 },
            PlacedLogicGroup { facility_id: FACILITY.into(), signal_id: "sig-b".into(), first: 3, length: 1 },
        ],
    }]
}

fn layout_with(channels: Vec<InformationChannel>, board: NodeConfigTree) -> LayoutState {
    let mut facilities = FacilitiesDocument::new(vec![facility(record())]);
    facilities.logic_placement = placement();
    layout_of(channels, board, facilities)
}

fn layout_of(channels: Vec<InformationChannel>, board: NodeConfigTree, facilities: FacilitiesDocument) -> LayoutState {
    let mut layout = LayoutState::from_loaded(
        PathBuf::from("facility-check-test"),
        LayoutDirectoryReadData {
            manifest: LayoutManifest {
                schema_version: 4,
                layout_id: "facility-check-test".to_string(),
                captured_at: "2026-12-20T00:00:00Z".to_string(),
                last_saved_at: "2026-12-20T00:00:00Z".to_string(),
                active_mode: "offline_file".to_string(),
                match_thresholds: Default::default(),
                connections: vec![],
            },
            node_snapshots: vec![],
            bowties: LayoutFile::default(),
            pending_changes: vec![],
            recovery_occurred: false,
            channels: ChannelsDocument::new(channels),
            facilities,
            load_warnings: vec![],
            panel_migration: None,
        },
        HashMap::new(),
        HashMap::new(),
    );
    layout.set_config_tree(NodeKey::parse(BOARD).unwrap(), board);
    layout.set_config_tree(NodeKey::parse(DETECTOR).unwrap(), detector_tree());
    layout
}

fn channels() -> Vec<InformationChannel> {
    vec![
        block_channel("blk-1", 1),
        block_channel("blk-2", 2),
        signal_channel("ch-sig-a"),
        signal_channel("ch-sig-b"),
    ]
}

fn saved_layout() -> LayoutState {
    layout_with(channels(), board_tree())
}

fn produced_edits(result: SavedFacilityCompile) -> Vec<NodeConfigEdit> {
    match result {
        SavedFacilityCompile::Produced { edits, .. } => edits,
        other => panic!("expected a produced compile, got {other:?}"),
    }
}

/// The proposal compiler over the equivalent input, with the board as the layout holds it.
fn proposal_compile(layout: &LayoutState) -> bowties_core::signaling::compiler::CompiledBlockSignals {
    let (line, wiring) = saved_block_signals_input(layout, FACILITY).expect("saved input maps");
    let saved_signals = vec![
        SavedSignalIdentity { signal_id: "sig-a".into(), protected_block: "blk-1".into(), run: Default::default(), signal_block: vec![], name: String::new() },
        SavedSignalIdentity { signal_id: "sig-b".into(), protected_block: "blk-2".into(), run: Default::default(), signal_block: vec![], name: String::new() },
    ];
    let trees = effective_trees(layout);
    let profile: StructureProfile = serde_yaml_ng::from_str(PROFILE).expect("profile parses");
    let profiles = HashMap::from([(make_profile_key("RR-CirKits, Inc.", "Signal-LCC"), Some(profile))]);
    let hardware = signal_hardware_facts(&trees, &profiles);
    compile_block_signals(&CompileInput {
        line,
        layout: LayoutSignalFacts { saved_signals, ..Default::default() },
        wiring: wiring
            .iter()
            .map(|w| SignalWiring {
                signal_id: w.signal_id.clone(),
                node_key: w.node_key.clone(),
                pins: w.pins.clone(),
            })
            .collect(),
        hardware,
        nodes: vec![node_slot_facts(BOARD, &trees[&NodeKey::parse(BOARD).unwrap()], &[])],
        occupancy: vec![
            BlockOccupancyEvents { block_id: "blk-1".into(), occupied: Some(occupied(1)), clear: Some(clear(1)) },
            BlockOccupancyEvents { block_id: "blk-2".into(), occupied: Some(occupied(2)), clear: Some(clear(2)) },
        ],
        saved_resources: record()
            .signals
            .iter()
            .map(|s| PlannedSignalResources { signal_id: s.signal_id.clone(), resources: s.resources.clone() })
            .collect(),
        logic_placement: placement(),
    })
}

#[test]
fn a_saved_two_signal_facility_produces_the_proposal_compiles_edits() {
    let layout = saved_layout();
    let proposal = proposal_compile(&layout);
    assert!(proposal.issues.is_empty(), "fixture compiles as a proposal: {:?}", proposal.issues);
    assert!(!proposal.edits.is_empty());

    let result = compile_saved_facility(&layout, FACILITY);

    match &result {
        SavedFacilityCompile::Produced { facility_id, name, node_read, .. } => {
            assert_eq!(facility_id, FACILITY);
            assert_eq!(name, "Main ABS");
            assert_eq!(node_read.len(), 8, "each mast's four lamp slots are read from the board");
            assert!(node_read.contains(&(BOARD.to_string(), "Rule to Aspect/Mast[2]/Rule[2]/Appearance[2]/Lamp Selection".to_string())));
        }
        other => panic!("expected a produced compile, got {other:?}"),
    }
    assert_eq!(produced_edits(result), proposal.edits);
}

#[test]
fn drift_on_the_facilitys_own_mast_leaves_the_produced_edits_unchanged() {
    let original = produced_edits(compile_saved_facility(&saved_layout(), FACILITY));
    let mut drifted = board_tree();
    set_int(&mut drifted, &mast_processing_path(1), 1);
    set_int(&mut drifted, "Rule to Aspect/Mast[1]/Rule[1]/Track Speed", 7);

    let after = produced_edits(compile_saved_facility(&layout_with(channels(), drifted), FACILITY));

    assert_eq!(after, original);
}

#[test]
fn an_outside_logic_slot_with_an_undefined_function_does_not_hide_the_edits() {
    let original = produced_edits(compile_saved_facility(&saved_layout(), FACILITY));
    let mut drifted = board_tree();
    set_int(&mut drifted, &logic_function_path(9), 99);
    let layout = layout_with(channels(), drifted);
    assert!(
        proposal_compile(&layout).edits.is_empty(),
        "the proposal compile gives up on this board, so the saved compile must not depend on it"
    );

    let after = produced_edits(compile_saved_facility(&layout, FACILITY));

    assert_eq!(after, original);
}

#[test]
fn a_signal_without_its_wiring_binding_cannot_be_checked() {
    let mut all = channels();
    all[3].binding = ChannelBinding::LampRow { node_key: BOARD.to_string(), row_ordinal: 4 };

    let result = compile_saved_facility(&layout_with(all, board_tree()), FACILITY);

    match result {
        SavedFacilityCompile::CannotCheck { facility_id, name, node_keys, reason, detail, .. } => {
            assert_eq!(facility_id, FACILITY);
            assert_eq!(name, "Main ABS");
            assert_eq!(node_keys, vec![BOARD.to_string()]);
            assert_eq!(reason, CannotCheckReason::SignalWiringMissing);
            assert!(detail.contains("Main 2 West"), "detail names the signal: {detail}");
        }
        other => panic!("expected CannotCheck, got {other:?}"),
    }
}

#[test]
fn a_signals_pins_are_read_from_the_board_not_the_binding() {
    // The binding still says red #3; the board's rules moved mast 1's red to #8.
    let mut board = board_tree();
    set_mast_lamps(&mut board, 1, 8, 1);

    let (_, wiring) = saved_block_signals_input(&layout_with(channels(), board), FACILITY).expect("saved input maps");

    let a = wiring.iter().find(|w| w.signal_id == "sig-a").expect("sig-a is wired");
    assert_eq!(a.pins, [(SignalLamp::Stop, 8), (SignalLamp::Clear, 1)].into());
}

#[test]
fn a_signal_channels_board_pins_follow_the_board_and_are_never_saved() {
    // The board's rules moved mast 1's red to #8; the binding stores no pins.
    let mut board = board_tree();
    set_mast_lamps(&mut board, 1, 8, 1);
    let layout = layout_with(channels(), board);

    let by_channel = signal_board_pins_by_channel(&layout);

    let a = by_channel.get("ch-sig-a").expect("a signal channel has pins");
    assert_eq!(
        a.iter().map(|p| (p.lamp, p.pin)).collect::<Vec<_>>(),
        [(SignalLamp::Stop, Some(8)), (SignalLamp::Clear, Some(1))]
    );
    let yaml = serde_yaml_ng::to_string(layout.effective_channels()).unwrap();
    assert!(!yaml.contains("boardPins") && !yaml.contains("redOutput") && !yaml.contains("red:") && !yaml.contains("pins:"), "{yaml}");
}

#[test]
fn the_layout_check_carries_each_signal_channels_board_pins() {
    let mut board = board_tree();
    set_mast_lamps(&mut board, 1, 8, 1);
    let layout = layout_with(channels(), board);

    let check = derive_layout_mismatches(&layout);

    let a = check.signal_board_pins.get("ch-sig-a").expect("a signal channel has pins in the check");
    assert_eq!(
        a.iter().map(|p| (p.lamp, p.pin)).collect::<Vec<_>>(),
        [(SignalLamp::Stop, Some(8)), (SignalLamp::Clear, Some(1))]
    );
    assert_eq!(check.signal_board_pins, signal_board_pins_by_channel(&layout));
}

#[test]
fn a_lamp_on_different_pins_or_no_pin_gives_no_pin_and_cannot_be_checked() {
    // Mast 1's red is on #8 in Stop but #3 in Approach; mast 2's green is unset everywhere.
    let mut board = board_tree();
    set_int(&mut board, "Rule to Aspect/Mast[1]/Rule[1]/Appearance[1]/Lamp Selection", 8);
    set_mast_lamps(&mut board, 2, 4, 0);
    let layout = layout_with(channels(), board);

    let (_, wiring) = saved_block_signals_input(&layout, FACILITY).expect("saved input maps");

    let pins = |id: &str| {
        let w = wiring.iter().find(|w| w.signal_id == id).expect("wired");
        (w.pins.get(&SignalLamp::Stop).copied(), w.pins.get(&SignalLamp::Clear).copied())
    };
    assert_eq!(pins("sig-a"), (None, Some(1)));
    assert_eq!(pins("sig-b"), (Some(4), None));
    match compile_saved_facility(&layout, FACILITY) {
        SavedFacilityCompile::CannotCheck { reason, detail, .. } => {
            assert_eq!(reason, CannotCheckReason::SignalLampMixed);
            assert!(detail.contains("Main 1 West"), "detail names the signal: {detail}");
        }
        other => panic!("expected CannotCheck, got {other:?}"),
    }
}

#[test]
fn a_lamp_set_to_different_pins_is_reported_as_mixed_not_as_missing_wiring() {
    // Mast 1's red is on #8 in Stop but #3 in Approach; every other lamp is settled.
    let mut board = board_tree();
    set_int(&mut board, "Rule to Aspect/Mast[1]/Rule[1]/Appearance[1]/Lamp Selection", 8);
    let layout = layout_with(channels(), board);

    match compile_saved_facility(&layout, FACILITY) {
        SavedFacilityCompile::CannotCheck { reason, detail, .. } => {
            assert_eq!(reason, CannotCheckReason::SignalLampMixed);
            assert!(detail.contains("Main 1 West"), "detail names the signal: {detail}");
        }
        other => panic!("expected CannotCheck, got {other:?}"),
    }
}

#[test]
fn a_mixed_lamp_names_its_signal_and_lamp_in_the_cannot_check() {
    let mut board = board_tree();
    set_int(&mut board, "Rule to Aspect/Mast[1]/Rule[1]/Appearance[1]/Lamp Selection", 8);
    let layout = layout_with(channels(), board);

    match compile_saved_facility(&layout, FACILITY) {
        SavedFacilityCompile::CannotCheck { detail, part, .. } => {
            // The lamp is data in `part`: what it is called depends on the signal type.
            assert_eq!(detail, "A lamp of Main 1 West is not on a single output pin of its board.");
            let part = part.expect("a mixed lamp names its part");
            assert_eq!(part.part_id, "sig-a");
            assert_eq!(part.lamp, SignalLamp::Stop);
        }
        other => panic!("expected CannotCheck, got {other:?}"),
    }
}

#[test]
fn the_saved_mapping_is_the_line_and_wiring_the_editor_builds() {
    let layout = saved_layout();
    let record = record();

    let (line, wiring) = saved_block_signals_input(&layout, FACILITY).expect("saved input maps");

    // previewRequestFromRecord (blockSignalsPreviewRequest.ts) and the wiring loop of
    // blockSignalsEditorOrchestrator.startEdit, restated.
    let expected_line = BlockSignalsRequest {
        facility_id: FACILITY.into(),
        facility_name: "Main ABS".into(),
        direction: record.direction.clone(),
        movements: record.movements.clone(),
        blocks: record.blocks.clone(),
        entrance_end: record.entrance_end.clone(),
        exit_end: record.exit_end.clone(),
        settings: record.settings.clone(),
        signal_overrides: vec![],
        signal_names: BTreeMap::from([
            ("sig-a".to_string(), "Main 1 West".to_string()),
            ("sig-b".to_string(), "Main 2 West".to_string()),
        ]),
        release: vec![],
        bindings: vec![],
    };
    assert_eq!(serde_json::to_value(&line).unwrap(), serde_json::to_value(&expected_line).unwrap());
    assert_eq!(
        wiring,
        vec![
            SavedSignalWiring { signal_id: "sig-a".into(), node_key: BOARD.into(), pins: [(SignalLamp::Stop, 3), (SignalLamp::Clear, 1)].into() },
            SavedSignalWiring { signal_id: "sig-b".into(), node_key: BOARD.into(), pins: [(SignalLamp::Stop, 4), (SignalLamp::Clear, 2)].into() },
        ]
    );
}

// ---- Panel facilities ----

const PANEL: &str = "pnl-1";

fn lamp_channel(id: &str, name: &str, row: u32) -> InformationChannel {
    InformationChannel {
        id: id.to_string(),
        name: name.to_string(),
        role: ChannelRole::LampIndicator,
        style: "single-led-direct-lamp".to_string(),
        ownership: ChannelOwnership::UserOwned,
        binding: ChannelBinding::LampRow { node_key: BOARD.to_string(), row_ordinal: row },
    }
}

fn panel_channels() -> Vec<InformationChannel> {
    vec![
        block_channel("blk-1", 1),
        block_channel("blk-2", 2),
        lamp_channel("ch-lamp-1", "Main 1 lamp", 5),
        lamp_channel("ch-lamp-2", "Main 2 lamp", 7),
    ]
}

fn panel_record() -> PanelRecord {
    PanelRecord {
        lit_when: LitWhen::Occupied,
        entries: vec![
            PanelEntry {
                entry_id: "e1".into(),
                block_id: "blk-1".into(),
                lamp_channel_id: Some("ch-lamp-1".into()),
                lit_when: None,
            },
            PanelEntry {
                entry_id: "e2".into(),
                block_id: "blk-2".into(),
                lamp_channel_id: Some("ch-lamp-2".into()),
                lit_when: Some(LitWhen::Clear),
            },
        ],
    }
}

fn panel_facility(record: PanelRecord) -> Facility {
    Facility {
        facility_id: PANEL.into(),
        template_id: "panel".into(),
        name: "Yard Panel".into(),
        slot_bindings: BTreeMap::from([(
            "lamps".to_string(),
            vec!["ch-lamp-1".to_string(), "ch-lamp-2".to_string()],
        )]),
        block_signals: None,
        panel: Some(record),
    }
}

/// The board as a panel leaves it: lamp rows 5 and 7 select pins 9 and 3.
fn panel_board() -> NodeConfigTree {
    let mut tree = bare_board_tree();
    set_int(&mut tree, "Direct Lamp Control/Lamp[5]/Lamp Selection", 9);
    set_int(&mut tree, "Direct Lamp Control/Lamp[7]/Lamp Selection", 3);
    tree
}

fn panel_layout_with(channels: Vec<InformationChannel>, record: PanelRecord, board: NodeConfigTree) -> LayoutState {
    let mut layout = layout_with(channels, board);
    *layout.facilities_mut() = FacilitiesDocument::new(vec![panel_facility(record)]);
    layout
}

/// The proposal compiler over the equivalent input: saved rows kept, the board free of owners.
fn free_outputs() -> Vec<SignalOutput> {
    (1..=16).map(|ordinal| SignalOutput { ordinal, label: format!("#{ordinal}"), owner: None, facility: None, contested_by: Vec::new(), pin_claimants: Vec::new() }).collect()
}

fn panel_proposal(pins: [u32; 2]) -> bowties_core::panel::compiler::PanelCompilation {
    panel_proposal_on(pins, free_outputs())
}

fn panel_proposal_on(pins: [u32; 2], outputs: Vec<SignalOutput>) -> bowties_core::panel::compiler::PanelCompilation {
    let lamp = |entry: &str, name: &str, pin: u32| PanelLampRequest {
        entry_id: entry.into(),
        node_key: BOARD.into(),
        output: pin,
        name: name.into(),
    };
    compile_panel(&PanelCompileInput {
        facility_id: PANEL.into(),
        record: panel_record(),
        lamps: vec![lamp("e1", "Main 1 lamp", pins[0]), lamp("e2", "Main 2 lamp", pins[1])],
        saved_rows: vec![
            PanelRowAssignment { entry_id: "e1".into(), node_key: BOARD.into(), row: 5 },
            PanelRowAssignment { entry_id: "e2".into(), node_key: BOARD.into(), row: 7 },
        ],
        occupancy: vec![
            BlockOccupancyEvents { block_id: "blk-1".into(), occupied: Some(occupied(1)), clear: Some(clear(1)) },
            BlockOccupancyEvents { block_id: "blk-2".into(), occupied: Some(occupied(2)), clear: Some(clear(2)) },
        ],
        boards: vec![PanelBoardFacts {
            node_key: BOARD.into(),
            outputs,
            direct_lamp_rows: (1..=16).collect(),
            claimed_rows: vec![],
        }],
    })
}

#[test]
fn a_saved_panel_produces_the_proposal_compiles_edits_and_reads_each_lamp_selection() {
    let layout = panel_layout_with(panel_channels(), panel_record(), panel_board());
    let proposal = panel_proposal([9, 3]);
    assert!(proposal.issues.is_empty(), "fixture compiles as a proposal: {:?}", proposal.issues);

    let result = compile_saved_facility(&layout, PANEL);

    match &result {
        SavedFacilityCompile::Produced { facility_id, name, node_read, .. } => {
            assert_eq!(facility_id, PANEL);
            assert_eq!(name, "Yard Panel");
            assert_eq!(
                node_read,
                &vec![
                    (BOARD.to_string(), "Direct Lamp Control/Lamp[5]/Lamp Selection".to_string()),
                    (BOARD.to_string(), "Direct Lamp Control/Lamp[7]/Lamp Selection".to_string()),
                ]
            );
        }
        other => panic!("expected a produced compile, got {other:?}"),
    }
    assert_eq!(produced_edits(result), proposal.edits);
}

#[test]
fn a_drifted_lamp_selection_still_produces_the_lamps_other_edits() {
    let mut drifted = panel_board();
    set_int(&mut drifted, "Direct Lamp Control/Lamp[5]/Lamp Selection", 11);
    let layout = panel_layout_with(panel_channels(), panel_record(), drifted);

    let result = compile_saved_facility(&layout, PANEL);

    match &result {
        SavedFacilityCompile::Produced { node_read, .. } => {
            assert!(node_read.contains(&(BOARD.to_string(), "Direct Lamp Control/Lamp[5]/Lamp Selection".to_string())));
        }
        other => panic!("expected a produced compile, got {other:?}"),
    }
    // Only the pin edit carries the new value; On, Off and Description are unchanged.
    assert_eq!(produced_edits(result), panel_proposal([11, 3]).edits);
}

#[test]
fn an_outside_row_or_a_repeated_pin_does_not_hide_the_panels_other_edits() {
    let original = produced_edits(compile_saved_facility(
        &panel_layout_with(panel_channels(), panel_record(), panel_board()),
        PANEL,
    ));
    let non_pin = |edits: &[NodeConfigEdit]| -> Vec<NodeConfigEdit> {
        edits.iter().filter(|e| !e.path.ends_with("/Lamp Selection")).cloned().collect()
    };

    // An outside Direct Lamp row (row 1) selects lamp 1's pin.
    let mut outside = panel_board();
    set_int(&mut outside, "Direct Lamp Control/Lamp[1]/Lamp Selection", 9);
    let mut outputs = free_outputs();
    outputs[8].owner = Some(SignalOutputOwner::DirectLamp(1));
    assert!(
        panel_proposal_on([9, 3], outputs).edits.is_empty(),
        "the proposal compile gives up when an outside row holds the pin"
    );
    let after = produced_edits(compile_saved_facility(&panel_layout_with(panel_channels(), panel_record(), outside), PANEL));
    assert_eq!(non_pin(&after), non_pin(&original));

    // Both lamps select the same pin.
    let mut repeated = panel_board();
    set_int(&mut repeated, "Direct Lamp Control/Lamp[7]/Lamp Selection", 9);
    assert!(panel_proposal([9, 9]).edits.is_empty(), "the proposal compile rejects a repeated pin");
    let after = produced_edits(compile_saved_facility(&panel_layout_with(panel_channels(), panel_record(), repeated), PANEL));
    assert_eq!(non_pin(&after), non_pin(&original));
}

fn cannot_check(result: SavedFacilityCompile) -> (Vec<String>, CannotCheckReason) {
    match result {
        SavedFacilityCompile::CannotCheck { node_keys, reason, .. } => (node_keys, reason),
        other => panic!("expected CannotCheck, got {other:?}"),
    }
}

fn check_panel(channels: Vec<InformationChannel>, record: PanelRecord) -> SavedFacilityCompile {
    compile_saved_facility(&panel_layout_with(channels, record, panel_board()), PANEL)
}

#[test]
fn a_lamp_channel_not_bound_to_a_lamp_row_cannot_be_checked() {
    let mut all = panel_channels();
    all[3].binding = ChannelBinding::SignalLccOutputs { node_key: BOARD.to_string() };

    let (node_keys, reason) = cannot_check(check_panel(all, panel_record()));

    assert_eq!(reason, CannotCheckReason::RecordInconsistent);
    assert_eq!(node_keys, vec![BOARD.to_string()], "the nodes of the lamps that are bound to rows");
}

#[test]
fn a_missing_lamp_channel_cannot_be_checked() {
    let mut all = panel_channels();
    all.remove(3);

    let (_, reason) = cannot_check(check_panel(all, panel_record()));

    assert_eq!(reason, CannotCheckReason::RecordInconsistent);
}

#[test]
fn a_missing_block_channel_cannot_be_checked() {
    let mut all = panel_channels();
    all.remove(1);

    let (node_keys, reason) = cannot_check(check_panel(all, panel_record()));

    assert_eq!(reason, CannotCheckReason::BlockChannelMissing);
    assert_eq!(node_keys, vec![BOARD.to_string()]);
}

#[test]
fn unread_occupancy_events_cannot_be_checked() {
    let mut all = panel_channels();
    all[1].binding = ChannelBinding::ConnectorInput {
        node_key: "050101010799".to_string(),
        connector: "detector".to_string(),
        input: 2,
    };

    let (_, reason) = cannot_check(check_panel(all, panel_record()));

    assert_eq!(reason, CannotCheckReason::OccupancyEventsMissing);
}

#[test]
fn an_entry_with_no_lamp_is_skipped_not_unchecked() {
    let mut record = panel_record();
    record.entries[1].lamp_channel_id = None;

    let edits = produced_edits(check_panel(panel_channels(), record));

    assert_eq!(edits.len(), 4, "only the first lamp's Lamp Selection, On, Off and Description");
    assert!(edits.iter().all(|e| e.path.starts_with("Direct Lamp Control/Lamp[5]/")));
}

#[test]
fn a_lamp_on_a_board_without_a_tree_keeps_its_other_edits_and_has_no_pin_edit() {
    let mut all = panel_channels();
    all[3].binding = ChannelBinding::LampRow { node_key: "050101010799".to_string(), row_ordinal: 7 };

    let result = check_panel(all, panel_record());

    let SavedFacilityCompile::Produced { edits, node_read, .. } = result else { panic!("expected Produced") };
    let on_missing: Vec<&str> =
        edits.iter().filter(|e| e.node_key == "050101010799").map(|e| e.path.as_str()).collect();
    assert_eq!(
        on_missing,
        vec!["Direct Lamp Control/Lamp[7]/Lamp On", "Direct Lamp Control/Lamp[7]/Lamp Off", "Direct Lamp Control/Lamp[7]/Lamp Description"]
    );
    assert!(node_read.contains(&("050101010799".to_string(), "Direct Lamp Control/Lamp[7]/Lamp Selection".to_string())));
}

#[test]
fn the_saved_panel_mapping_is_the_entries_the_panel_editor_builds() {
    let mut record = panel_record();
    record.entries.push(PanelEntry {
        entry_id: "e3".into(),
        block_id: "blk-gone".into(),
        lamp_channel_id: None,
        lit_when: None,
    });
    let layout = panel_layout_with(panel_channels(), record, panel_board());
    let pins = |node: &str, row: u32| (node == BOARD).then_some(row + 4);

    let entries = saved_panel_input(&layout, PANEL, pins).expect("saved panel input maps");

    // panelEditorOrchestrator.startEdit over effectiveLayoutStore.panelCardEntries, restated:
    // panel order, the block channel's name, the entry's own lit-when, and the lamp's board, row and pin.
    assert_eq!(
        entries,
        vec![
            SavedPanelEntry {
                entry_id: "e1".into(),
                block_id: "blk-1".into(),
                block_name: "Block 1".into(),
                lit_when: None,
                lamp_channel_id: Some("ch-lamp-1".into()),
                lamp: Some(SavedPanelLamp {
                    channel_id: "ch-lamp-1".into(),
                    name: "Main 1 lamp".into(),
                    node_key: BOARD.into(),
                    row: 5,
                    pin: Some(9),
                }),
            },
            SavedPanelEntry {
                entry_id: "e2".into(),
                block_id: "blk-2".into(),
                block_name: "Block 2".into(),
                lit_when: Some(LitWhen::Clear),
                lamp_channel_id: Some("ch-lamp-2".into()),
                lamp: Some(SavedPanelLamp {
                    channel_id: "ch-lamp-2".into(),
                    name: "Main 2 lamp".into(),
                    node_key: BOARD.into(),
                    row: 7,
                    pin: Some(11),
                }),
            },
            SavedPanelEntry {
                entry_id: "e3".into(),
                block_id: "blk-gone".into(),
                block_name: String::new(),
                lit_when: None,
                lamp_channel_id: None,
                lamp: None,
            },
        ]
    );
}

// ---- Facility expectations (spec 022 S8, B5a) ----

use bowties_core::managed_fields::{
    derive_layout_mismatches, ExpectationOwner, ExpectationRule, MismatchKind, Resolution,
};
use bowties_core::node_tree::ConnectorScalarValue;
use bowties_core::signaling::compiler::{EditValue, FieldRole, PanelLampField, SignalAspect};

#[test]
fn a_drifted_abs_mast_field_is_a_facility_mismatch_with_restore_and_change_setup_but_no_accept() {
    // The board holds zeros, so every field the facility writes has drifted.
    let layout = saved_layout();
    let edits = produced_edits(compile_saved_facility(&layout, FACILITY));
    let expected = edits
        .iter()
        .find(|e| e.path == mast_processing_path(1))
        .and_then(|e| match e.value {
            EditValue::Int { value } => Some(value),
            _ => None,
        })
        .expect("the facility writes mast 1's Mast Processing");
    assert_ne!(expected, 0, "the drift is real");

    let found = derive_layout_mismatches(&layout).mismatches;

    let mismatch = found
        .iter()
        .find(|m| m.expectation.path.ends_with("Mast Processing"))
        .expect("the drifted mast field is reported");
    assert_eq!(
        mismatch.expectation.owner,
        ExpectationOwner::Facility { facility_id: FACILITY.to_string(), name: "Main ABS".to_string() }
    );
    assert_eq!(mismatch.expectation.rule, ExpectationRule::Fixed(ConnectorScalarValue::Integer(expected)));
    assert_eq!(mismatch.expectation.restore_value, Some(ConnectorScalarValue::Integer(expected)));
    assert_eq!(mismatch.kind, MismatchKind::ValueBreaksRule { effective_value: "0".to_string() });
    // Restore, change the setup, or leave the warning (FR-019..FR-021); never accept (FR-022).
    assert_eq!(mismatch.resolutions, [Resolution::Restore, Resolution::ChangeSetup, Resolution::Leave].into());
}

#[test]
fn a_drifted_abs_mast_mismatch_names_the_signal_that_produced_it() {
    let layout = saved_layout();
    let tree = layout.effective_config_tree(&NodeKey::parse(BOARD).unwrap()).unwrap().into_owned();
    let found = derive_layout_mismatches(&layout).mismatches;
    let part_of = |mast: u32| {
        let at = location(&tree, &mast_processing_path(mast));
        found
            .iter()
            .find(|m| (m.expectation.space, m.expectation.offset) == at)
            .unwrap_or_else(|| panic!("mast {mast} drifted"))
            .expectation
            .part_id
            .clone()
    };
    assert_eq!(part_of(1), Some("sig-a".to_string()));
    assert_eq!(part_of(2), Some("sig-b".to_string()));
}

#[test]
fn a_drifted_unused_abs_lamp_slot_names_the_lamp_and_aspect_that_produced_it() {
    // Stop lights only red, so its second appearance slot is expected unused (0).
    let mut board = board_tree();
    set_int(&mut board, "Rule to Aspect/Mast[1]/Rule[1]/Appearance[2]/Lamp Selection", 6);
    let layout = layout_with(channels(), board.clone());

    let found = derive_layout_mismatches(&layout).mismatches;

    let at = location(&board, "Rule to Aspect/Mast[1]/Rule[1]/Appearance[2]/Lamp Selection");
    let slot = found
        .iter()
        .find(|m| (m.expectation.space, m.expectation.offset) == at)
        .expect("the unused slot drifted");
    assert_eq!(
        slot.expectation.role,
        Some(FieldRole::SignalLamp { lamp: SignalLamp::Unused, lamp_index: 2, aspect: SignalAspect::Stop })
    );
}

#[test]
fn a_lamp_moved_on_the_board_is_accepted_and_the_facility_keeps_the_boards_pin() {
    // Mast 1's red moved from #3 to #8 in every rule it appears in.
    let mut board = board_tree();
    set_mast_lamps(&mut board, 1, 8, 1);
    let layout = layout_with(channels(), board);

    let lamp_mismatches: Vec<_> = derive_layout_mismatches(&layout)
        .mismatches
        .into_iter()
        .filter(|m| matches!(m.expectation.role, Some(FieldRole::SignalLamp { lamp, .. }) if lamp != SignalLamp::Unused))
        .collect();
    assert!(lamp_mismatches.is_empty(), "a moved lamp is not a mismatch: {lamp_mismatches:?}");

    let edits = produced_edits(compile_saved_facility(&layout, FACILITY));
    let written = |path: &str| {
        edits.iter().find(|e| e.path == path).map(|e| e.value.clone()).unwrap_or_else(|| panic!("{path} is written"))
    };
    assert_eq!(written("Rule to Aspect/Mast[1]/Rule[1]/Appearance[1]/Lamp Selection"), EditValue::Int { value: 8 });
    assert_eq!(written("Rule to Aspect/Mast[1]/Rule[2]/Appearance[1]/Lamp Selection"), EditValue::Int { value: 8 });
    assert_eq!(written("Rule to Aspect/Mast[1]/Rule[3]/Appearance[1]/Lamp Selection"), EditValue::Int { value: 1 });
}

#[test]
fn a_drifted_panel_lamp_mismatch_names_the_entry_that_produced_it() {
    let mut tree = panel_board();
    set_event_read(&mut tree, "Direct Lamp Control/Lamp[5]/Lamp On", [9, 9, 9, 9, 9, 9, 9, 9]);
    let layout = panel_layout_with(panel_channels(), panel_record(), tree);

    let found = derive_layout_mismatches(&layout).mismatches;

    let lamp_on = found.iter().find(|m| m.expectation.path.ends_with("Lamp On")).expect("Lamp On drifted");
    assert_eq!(lamp_on.expectation.part_id, Some("e1".to_string()));
    assert_eq!(lamp_on.expectation.role, Some(FieldRole::PanelLamp { field: PanelLampField::OnEvent }));
}

// ---- Unchecked facilities and the summary (spec 022 S8, B5b) ----

#[test]
fn a_facility_that_cannot_be_checked_is_reported_unchecked_and_adds_no_mismatches() {
    // The signals' channels are not bound: the compile reports it.
    let layout = layout_with(vec![block_channel("blk-1", 1), block_channel("blk-2", 2)], board_tree());

    let check = derive_layout_mismatches(&layout);

    assert!(check.mismatches.is_empty());
    assert_eq!(check.unchecked.len(), 1);
    let unchecked = &check.unchecked[0];
    assert_eq!(unchecked.facility_id, FACILITY);
    assert_eq!(unchecked.name, "Main ABS");
    assert_eq!(unchecked.reason, CannotCheckReason::SignalWiringMissing);
    assert!(unchecked.node_keys.iter().any(|k| k == BOARD));
}

#[test]
fn the_managed_field_summary_lists_facility_owners_beside_channel_owners() {
    let layout = saved_layout();
    let board = NodeKey::parse(BOARD).unwrap();
    let edits = produced_edits(compile_saved_facility(&layout, FACILITY));

    let summary = bowties_core::managed_fields::managed_field_summary(&layout, &board);

    let group = summary
        .groups
        .iter()
        .find(|g| matches!(&g.owner, ExpectationOwner::Facility { facility_id, .. } if facility_id == FACILITY))
        .expect("the board's summary names the facility");
    assert_eq!(group.owner, ExpectationOwner::Facility { facility_id: FACILITY.into(), name: "Main ABS".into() });
    assert!(group.fields.iter().any(|f| f.label == "Mast Processing"), "{:?}", group.fields);
    assert!(group.fields.len() <= edits.len());
}

/// An event leaf holding `bytes` with the hex form a real read produces.
fn set_event_read(tree: &mut NodeConfigTree, path: &str, bytes: [u8; 8]) {
    let at = location(tree, path);
    fn walk(nodes: &mut [ConfigNode], at: (u8, u32), bytes: [u8; 8]) {
        for node in nodes {
            match node {
                ConfigNode::Leaf(l) if (l.space, l.address) == at => {
                    l.value = Some(ConfigValue::EventId { bytes, hex: lcc_rs::EventID::new(bytes).to_canonical() });
                }
                ConfigNode::Leaf(_) => {}
                ConfigNode::Group(g) => walk(&mut g.children, at, bytes),
            }
        }
    }
    for seg in &mut tree.segments {
        walk(&mut seg.children, at, bytes);
    }
}

#[test]
fn a_panels_lamp_selection_is_never_expected_but_its_other_lamp_fields_are() {
    // Lamp 5 reads back its saved Off event but a different On event.
    let board = |pin: i64| {
        let mut tree = panel_board();
        set_event_read(&mut tree, "Direct Lamp Control/Lamp[5]/Lamp On", [9, 9, 9, 9, 9, 9, 9, 9]);
        set_event_read(&mut tree, "Direct Lamp Control/Lamp[5]/Lamp Off", [5, 1, 1, 1, 1, 0, 1, 2]);
        set_int(&mut tree, "Direct Lamp Control/Lamp[5]/Lamp Selection", pin);
        tree
    };
    let mismatch_paths = |tree: NodeConfigTree| -> Vec<String> {
        let layout = panel_layout_with(panel_channels(), panel_record(), tree);
        derive_layout_mismatches(&layout).mismatches.into_iter().map(|m| m.expectation.path).collect()
    };

    let at_saved_pin = mismatch_paths(board(9));
    let after_pin_change = mismatch_paths(board(11));

    assert_eq!(at_saved_pin.len(), 1, "{at_saved_pin:?}");
    assert!(at_saved_pin[0].ends_with("Lamp On"), "{at_saved_pin:?}");
    assert_eq!(at_saved_pin, after_pin_change, "a changed pin is no mismatch and hides none");

    // The pin is read from the node, so it is not a managed field either.
    let layout = panel_layout_with(panel_channels(), panel_record(), board(11));
    let expectations = bowties_core::managed_fields::layout_expectations(&layout);
    let managed = expectations.for_node(&NodeKey::parse(BOARD).unwrap());
    assert!(managed.iter().any(|e| e.path.ends_with("Lamp On")));
    assert!(managed.iter().all(|e| !e.path.ends_with("Lamp Selection")), "no expectation on a read path");
}

#[test]
fn a_draft_carrying_the_facilitys_value_hides_its_mismatch() {
    let mut layout = saved_layout();
    let board = NodeKey::parse(BOARD).unwrap();
    let (space, address) = location(&layout.effective_config_tree(&board).unwrap(), &mast_processing_path(1));
    let expected = produced_edits(compile_saved_facility(&layout, FACILITY))
        .into_iter()
        .find_map(|e| match (e.path == mast_processing_path(1), e.value) {
            (true, EditValue::Int { value }) => Some(value),
            _ => None,
        })
        .unwrap();
    let drifted = |layout: &LayoutState| {
        derive_layout_mismatches(layout).mismatches.iter().any(|m| m.expectation.offset == address)
    };
    assert!(drifted(&layout));

    layout.sync_config_drafts(vec![bowties_core::signaling::slots::DraftEdit {
        node_key: BOARD.to_string(),
        space,
        address,
        value: ConfigValue::Int { value: expected },
    }]);

    assert!(!drifted(&layout));
}

// ---- Re-read classification (spec 022 S8, B5c) ----

use bowties_core::layout::layout_values::layout_values_from_tree;
use bowties_core::managed_fields::{check_expectations, layout_expectations};
use bowties_core::reread::{reconcile_reread, ChangeGroup, FieldChange};

/// Re-read `layout`'s board from `before` to `after`, judged by the layout-level expectation source.
fn reread_changes(layout: &LayoutState, before: &NodeConfigTree, after: &NodeConfigTree) -> Vec<FieldChange> {
    let board = NodeKey::parse(BOARD).unwrap();
    let expectations = layout_expectations(layout).for_node(&board).to_vec();
    let mismatches = check_expectations(&expectations, after);
    reconcile_reread(
        &layout_values_from_tree(before),
        &layout_values_from_tree(after),
        &[],
        &expectations,
        &mismatches,
        &Default::default(),
    )
    .changes
}

#[test]
fn a_facility_managed_field_changed_on_the_node_is_a_mismatch_or_compatible_never_unmanaged() {
    let layout = saved_layout();
    let expected = produced_edits(compile_saved_facility(&layout, FACILITY))
        .into_iter()
        .find_map(|e| match (e.path == mast_processing_path(1), e.value) {
            (true, EditValue::Int { value }) => Some(value),
            _ => None,
        })
        .unwrap();
    let before = board_tree();
    let owner = ExpectationOwner::Facility { facility_id: FACILITY.into(), name: "Main ABS".into() };
    let at = |value: i64| {
        let mut after = board_tree();
        set_int(&mut after, &mast_processing_path(1), value);
        let changes = reread_changes(&layout, &before, &after);
        changes.into_iter().find(|c| c.path.ends_with("Mast Processing")).expect("the field changed")
    };

    let broken = at(expected + 1);
    assert_eq!((broken.group, broken.owner.clone()), (ChangeGroup::Mismatch, Some(owner.clone())));
    let kept = at(expected);
    assert_eq!((kept.group, kept.owner), (ChangeGroup::ManagedCompatible, Some(owner)));
}

#[test]
fn a_drifted_panel_pin_is_an_unmanaged_change() {
    let layout = panel_layout_with(panel_channels(), panel_record(), panel_board());
    let before = panel_board();
    let mut after = panel_board();
    set_int(&mut after, "Direct Lamp Control/Lamp[5]/Lamp Selection", 11);

    let changes = reread_changes(&layout, &before, &after);

    let pin = changes.iter().find(|c| c.path.ends_with("Lamp Selection")).expect("the pin changed");
    assert_eq!((pin.group, pin.owner.clone()), (ChangeGroup::Unmanaged, None));
}

// ---- Pin-clash warning (spec 022 S8, B6) ----

use bowties_core::facility_check::{panel_pin_clashes, PinClash};
use bowties_core::signaling::PinClaimant;

fn mast_on_pin(tree: &mut NodeConfigTree, mast: u32, pin: i64) {
    set_int(tree, &format!("Rule to Aspect/Mast[{mast}]/Mast Processing"), 1);
    set_int(tree, &format!("Rule to Aspect/Mast[{mast}]/Rule[1]/Appearance[1]/Lamp Selection"), pin);
}

#[test]
fn a_panel_lamp_pin_that_a_mast_also_drives_is_a_clash_naming_the_mast() {
    let mut board = panel_board();
    mast_on_pin(&mut board, 1, 9);
    let layout = panel_layout_with(panel_channels(), panel_record(), board);

    let clashes = panel_pin_clashes(&layout);

    assert_eq!(
        clashes,
        vec![PinClash {
            facility_id: PANEL.into(),
            entry_id: "e1".into(),
            node_key: BOARD.into(),
            pin: 9,
            claimant: PinClaimant::Mast { mast: 1, facility: None, part_id: None, lamp: None },
        }]
    );
}

fn clash_owners(layout: &LayoutState) -> Vec<(String, String, PinClaimant)> {
    panel_pin_clashes(layout).into_iter().map(|c| (c.facility_id, c.entry_id, c.claimant)).collect()
}

#[test]
fn an_outside_direct_lamp_row_on_a_panel_lamps_pin_is_a_clash_naming_the_row() {
    let mut board = panel_board();
    set_int(&mut board, "Direct Lamp Control/Lamp[1]/Lamp Selection", 9);
    let layout = panel_layout_with(panel_channels(), panel_record(), board);

    assert_eq!(clash_owners(&layout), vec![(PANEL.into(), "e1".into(), PinClaimant::DirectLamp { row: 1, facility: None, part_id: None, description: None })]);
}

#[test]
fn two_entries_of_one_panel_on_one_pin_each_clash_with_the_other() {
    let mut board = panel_board();
    set_int(&mut board, "Direct Lamp Control/Lamp[7]/Lamp Selection", 9);
    let layout = panel_layout_with(panel_channels(), panel_record(), board);

    assert_eq!(
        clash_owners(&layout),
        vec![
            (PANEL.into(), "e1".into(), PinClaimant::DirectLamp { row: 7, facility: Some(OutputFacility { facility_id: PANEL.into(), name: "Yard Panel".into() }), part_id: Some("e2".into()), description: None }),
            (PANEL.into(), "e2".into(), PinClaimant::DirectLamp { row: 5, facility: Some(OutputFacility { facility_id: PANEL.into(), name: "Yard Panel".into() }), part_id: Some("e1".into()), description: None }),
        ]
    );
}

#[test]
fn another_panels_lamp_on_the_pin_is_a_clash_naming_that_facility() {
    let mut board = panel_board();
    set_int(&mut board, "Direct Lamp Control/Lamp[1]/Lamp Selection", 9);
    let mut channels = panel_channels();
    channels.push(lamp_channel("ch-lamp-3", "Other lamp", 1));
    let mut layout = panel_layout_with(channels, panel_record(), board);
    layout.facilities_mut().facilities.push(Facility {
        facility_id: "pnl-2".into(),
        template_id: "panel".into(),
        name: "Depot Panel".into(),
        slot_bindings: BTreeMap::from([("lamps".to_string(), vec!["ch-lamp-3".to_string()])]),
        block_signals: None,
        panel: Some(PanelRecord { lit_when: LitWhen::Occupied, entries: vec![] }),
    });

    assert_eq!(
        clash_owners(&layout),
        vec![(
            PANEL.into(),
            "e1".into(),
            PinClaimant::DirectLamp {
                row: 1,
                facility: Some(OutputFacility { facility_id: "pnl-2".into(), name: "Depot Panel".into() }),
                part_id: None,
                description: None,
            },
        )]
    );
}

#[test]
fn a_clash_made_only_by_a_draft_is_found_from_the_effective_tree() {
    let mut layout = panel_layout_with(panel_channels(), panel_record(), panel_board());
    let board = NodeKey::parse(BOARD).unwrap();
    assert!(panel_pin_clashes(&layout).is_empty());
    let (space, address) =
        location(&layout.effective_config_tree(&board).unwrap(), "Direct Lamp Control/Lamp[1]/Lamp Selection");

    layout.sync_config_drafts(vec![bowties_core::signaling::slots::DraftEdit {
        node_key: BOARD.to_string(),
        space,
        address,
        value: ConfigValue::Int { value: 9 },
    }]);

    assert_eq!(clash_owners(&layout), vec![(PANEL.into(), "e1".into(), PinClaimant::DirectLamp { row: 1, facility: None, part_id: None, description: None })]);
}

#[test]
fn a_lamp_with_no_pin_or_no_tree_has_no_clash() {
    let mut unset = panel_board();
    set_int(&mut unset, "Direct Lamp Control/Lamp[5]/Lamp Selection", 0);
    set_int(&mut unset, "Direct Lamp Control/Lamp[1]/Lamp Selection", 0);
    assert!(panel_pin_clashes(&panel_layout_with(panel_channels(), panel_record(), unset)).is_empty());

    let mut channels = panel_channels();
    channels[2].binding = ChannelBinding::LampRow { node_key: "050101010999".into(), row_ordinal: 5 };
    assert!(panel_pin_clashes(&panel_layout_with(channels, panel_record(), panel_board())).is_empty());
}

#[test]
fn a_clash_changes_neither_the_expectations_nor_the_unchecked_list_nor_the_compile() {
    let clean = panel_layout_with(panel_channels(), panel_record(), panel_board());
    let mut board = panel_board();
    set_int(&mut board, "Direct Lamp Control/Lamp[1]/Lamp Selection", 9);
    set_int(&mut board, "Direct Lamp Control/Lamp[7]/Lamp Selection", 9);
    mast_on_pin(&mut board, 1, 9);
    let clashing = panel_layout_with(panel_channels(), panel_record(), board);
    assert!(!panel_pin_clashes(&clashing).is_empty());

    let key = NodeKey::parse(BOARD).unwrap();
    let before = bowties_core::managed_fields::layout_expectations(&clean);
    let after = bowties_core::managed_fields::layout_expectations(&clashing);
    assert_eq!(after.for_node(&key), before.for_node(&key));
    assert_eq!(after.unchecked, before.unchecked);
    assert!(matches!(compile_saved_facility(&clashing, PANEL), SavedFacilityCompile::Produced { .. }));
}

#[test]
fn the_layout_check_carries_the_pin_clashes_with_the_mismatches_and_unchecked() {
    let mut board = panel_board();
    set_int(&mut board, "Direct Lamp Control/Lamp[1]/Lamp Selection", 9);
    let layout = panel_layout_with(panel_channels(), panel_record(), board);

    let check = derive_layout_mismatches(&layout);

    assert_eq!(check.pin_clashes, panel_pin_clashes(&layout));
    assert_eq!(check.pin_clashes.len(), 1);
}

#[test]
fn saved_lamps_are_named_by_aspect_and_carry_their_pins_by_lamp() {
    let layout = saved_layout();

    let (_, wiring) = saved_block_signals_input(&layout, FACILITY).expect("saved input maps");
    assert_eq!(
        serde_json::to_value(&wiring[0]).unwrap(),
        serde_json::json!({ "signalId": "sig-a", "nodeKey": BOARD, "pins": { "stop": 3, "clear": 1 } })
    );

    let edits = produced_edits(compile_saved_facility(&layout, FACILITY));
    let approach: Vec<_> = (1..=4)
        .map(|slot| {
            let path = format!("Rule to Aspect/Mast[1]/Rule[2]/Appearance[{slot}]/Lamp Selection");
            let edit = edits.iter().find(|e| e.path == path).expect("the slot is written");
            serde_json::to_value(edit.role).unwrap()["lamp"].clone()
        })
        .collect();
    assert_eq!(approach, ["stop", "clear", "unused", "unused"]);

    let boards = serde_json::to_value(saved_signal_boards_from_layout(&layout, FACILITY)).unwrap();
    let lamps: Vec<_> = boards[0]["lamps"].as_array().unwrap().iter().map(|l| l["lamp"].clone()).collect();
    assert_eq!(lamps, ["stop", "clear"]);
}

#[test]
fn a_signal_channels_board_pins_list_every_lamp_in_order_with_null_for_an_unsettled_one() {
    // Mast 1's Stop lamp is on #8 in Stop but #3 in Approach.
    let mut board = board_tree();
    set_int(&mut board, "Rule to Aspect/Mast[1]/Rule[1]/Appearance[1]/Lamp Selection", 8);
    let layout = layout_with(channels(), board);

    let check = derive_layout_mismatches(&layout);

    assert_eq!(
        serde_json::to_value(&check.signal_board_pins["ch-sig-a"]).unwrap(),
        serde_json::json!([{ "lamp": "stop", "pin": null }, { "lamp": "clear", "pin": 1 }])
    );
}

// ---- Spec 024 S2: the signal lamp reader follows the facility's type --------

mod lamp_sets_by_type {
    use super::*;
    use bowties_core::layout::types::LayoutEditDelta;
    use bowties_core::signaling::lamp_set::SignalType;
    use bowties_core::signaling::facts::overlay_releases;
    use bowties_core::signaling::slots::claimed_slots_from_facilities;
    use bowties_core::signaling::outputs::attribute_output_facilities;
    use bowties_core::signaling::ReleaseRequest;

    fn three_led_record() -> BlockSignalsRecord {
        let mut record = record();
        record.settings.signal_type = SignalType::SearchlightThreeLed;
        record
    }

    /// The lit slots of a three-LED mast: Stop, Approach, Clear each on slot 1 of its rule.
    fn set_three_lamps(tree: &mut NodeConfigTree, mast: u32, pins: [i64; 3]) {
        for (rule, pin) in (1..=3).zip(pins) {
            set_int(tree, &format!("Rule to Aspect/Mast[{mast}]/Rule[{rule}]/Appearance[1]/Lamp Selection"), pin);
        }
    }

    fn three_led_board() -> NodeConfigTree {
        let mut tree = bare_board_tree();
        set_three_lamps(&mut tree, 1, [3, 5, 1]);
        set_three_lamps(&mut tree, 2, [4, 6, 2]);
        tree
    }

    /// A layout whose saved facility is three-LED, with its Logic placement.
    fn three_led_layout(board: NodeConfigTree) -> LayoutState {
        let mut facilities = FacilitiesDocument::new(vec![facility(three_led_record())]);
        facilities.logic_placement = placement();
        layout_of(channels(), board, facilities)
    }

    /// Put `record` in the draft layer, as an edited facility.
    fn replace_record(layout: &mut LayoutState, record: BlockSignalsRecord) {
        layout
            .sync_drafts(&[
                LayoutEditDelta::DeleteFacility { facility_id: FACILITY.into() },
                LayoutEditDelta::AddFacility { facility: facility(record) },
            ])
            .expect("drafts apply");
    }

    fn lamps_of(layout: &LayoutState, channel: &str) -> Vec<(SignalLamp, Option<u32>)> {
        signal_board_pins_by_channel(layout)[channel].iter().map(|p| (p.lamp, p.pin)).collect()
    }

    #[test]
    fn a_saved_three_led_facility_reads_its_three_pins_from_its_board() {
        use SignalLamp::{Approach, Clear, Stop};
        let layout = three_led_layout(three_led_board());

        let (_, wiring) = saved_block_signals_input(&layout, FACILITY).expect("saved input maps");
        let a = wiring.iter().find(|w| w.signal_id == "sig-a").expect("sig-a is wired");
        assert_eq!(
            a.pins.iter().map(|(l, p)| (*l, *p)).collect::<Vec<_>>(),
            [(Stop, 3), (Approach, 5), (Clear, 1)]
        );
        assert_eq!(lamps_of(&layout, "ch-sig-a"), [(Stop, Some(3)), (Approach, Some(5)), (Clear, Some(1))]);
    }

    #[test]
    fn a_saved_three_led_facility_compiles_to_the_proposal_edits_and_reads_its_lit_slots() {
        let layout = three_led_layout(three_led_board());

        let result = compile_saved_facility(&layout, FACILITY);

        let SavedFacilityCompile::Produced { ref node_read, .. } = result else {
            panic!("expected a produced compile, got {result:?}")
        };
        let lit: Vec<_> = [1, 2]
            .into_iter()
            .flat_map(|mast| (1..=3).map(move |rule| {
                (BOARD.to_string(), format!("Rule to Aspect/Mast[{mast}]/Rule[{rule}]/Appearance[1]/Lamp Selection"))
            }))
            .collect();
        assert_eq!(node_read, &lit);
        let proposal = proposal_compile(&layout);
        assert!(proposal.issues.is_empty(), "{:?}", proposal.issues);
        assert_eq!(produced_edits(result), proposal.edits);
    }

    #[test]
    fn a_three_led_signal_with_no_approach_pin_cannot_be_checked_and_names_the_approach_lamp() {
        let mut board = three_led_board();
        set_three_lamps(&mut board, 1, [3, 0, 1]);

        match compile_saved_facility(&three_led_layout(board), FACILITY) {
            SavedFacilityCompile::CannotCheck { reason, detail, part, .. } => {
                assert_eq!(reason, CannotCheckReason::SignalWiringMissing);
                assert!(!detail.contains("yellow"), "the lamp is data, not a color in {detail}");
                assert_eq!(part.map(|p| p.lamp), Some(SignalLamp::Approach));
            }
            other => panic!("expected CannotCheck, got {other:?}"),
        }
    }

    #[test]
    fn the_draft_records_type_names_the_lamps_the_board_is_read_for() {
        // The board still holds two-LED values; the draft record says three LEDs.
        let mut layout = layout_with(channels(), board_tree());
        replace_record(&mut layout, three_led_record());
        assert_eq!(
            lamps_of(&layout, "ch-sig-a").iter().map(|(l, _)| *l).collect::<Vec<_>>(),
            [SignalLamp::Stop, SignalLamp::Approach, SignalLamp::Clear]
        );
        // And the other way: three-LED values on the board, a two-LED draft record.
        let mut layout = three_led_layout(three_led_board());
        replace_record(&mut layout, record());
        assert_eq!(
            lamps_of(&layout, "ch-sig-a").iter().map(|(l, _)| *l).collect::<Vec<_>>(),
            [SignalLamp::Stop, SignalLamp::Clear]
        );
    }

    #[test]
    fn a_claimant_names_a_lamp_by_the_owning_facilitys_type_and_an_outside_mast_has_no_lamp() {
        // Panel rows 5 and 7 sit on the three-LED signal's Approach pin and on outside mast 3's pin.
        let mut board = three_led_board();
        set_int(&mut board, "Direct Lamp Control/Lamp[5]/Lamp Selection", 5);
        set_int(&mut board, "Direct Lamp Control/Lamp[7]/Lamp Selection", 9);
        set_int(&mut board, &mast_processing_path(1), 1);
        mast_on_pin(&mut board, 3, 9);
        let mut facilities = FacilitiesDocument::new(vec![facility(three_led_record()), panel_facility(panel_record())]);
        facilities.logic_placement = placement();
        let mut all = channels();
        all.extend(panel_channels().into_iter().filter(|c| c.role == ChannelRole::LampIndicator));
        let layout = layout_of(all, board, facilities);

        let lamps: Vec<_> = panel_pin_clashes(&layout)
            .into_iter()
            .map(|c| match c.claimant {
                PinClaimant::Mast { mast, facility, lamp, .. } => (c.pin, mast, facility.is_some(), lamp),
                other => panic!("expected a mast claimant, got {other:?}"),
            })
            .collect();

        assert_eq!(lamps, [(5, 1, true, Some(SignalLamp::Approach)), (9, 3, false, None)]);

        // The pin map, before and after the outside mast is released.
        let approach_claimants = |release: &[ReleaseRequest]| {
            let claimed =
                claimed_slots_from_facilities(layout.effective_facilities(), layout.effective_channels(), None);
            let overlay = overlay_releases(effective_trees(&layout), release, &claimed);
            assert!(overlay.issues.is_empty(), "{:?}", overlay.issues);
            let profile: StructureProfile = serde_yaml_ng::from_str(PROFILE).expect("profile parses");
            let profiles = HashMap::from([(make_profile_key("RR-CirKits, Inc.", "Signal-LCC"), Some(profile))]);
            let mut hardware = signal_hardware_facts(&overlay.trees, &profiles);
            attribute_output_facilities(&mut hardware.hosts, &layout, |key| overlay.trees.get(key));
            let pins = &hardware.hosts[0].outputs;
            (pins[4].pin_claimants.last().cloned(), pins[8].pin_claimants.len())
        };
        let approach = PinClaimant::Mast {
            mast: 1,
            facility: Some(OutputFacility { facility_id: FACILITY.into(), name: "Main ABS".into() }),
            part_id: Some("sig-a".into()),
            lamp: Some(SignalLamp::Approach),
        };
        let outside = ReleaseRequest { node_key: BOARD.into(), owner: SignalOutputOwner::Mast(3) };
        assert_eq!(approach_claimants(&[]), (Some(approach.clone()), 2), "row 7 and mast 3 share pin 9");
        assert_eq!(approach_claimants(&[outside]), (Some(approach), 1));
    }
}

#[test]
fn a_saved_joined_signal_block_keeps_its_signal_when_its_entrance_is_removed() {
    let mut joined = record();
    joined.blocks[1].joined_to_previous = true;
    joined.signals.truncate(1);
    let layout = layout_of(channels(), board_tree(), FacilitiesDocument::new(vec![facility(joined)]));
    let request = BlockSignalsRequest {
        facility_id: FACILITY.into(),
        blocks: vec![block("blk-2", "Main 2")],
        ..Default::default()
    };
    let facts = LayoutSignalFacts {
        saved_signals: saved_signals_from_layout(&layout, FACILITY),
        ..Default::default()
    };
    assert_eq!(derive_line_signals(&request, &facts)[0].signal_id, "sig-a");
}

#[test]
fn the_layouts_signal_names_in_use_leave_out_the_facilitys_own() {
    let mut other = facility(record());
    other.facility_id = "abs-other".into();
    other.block_signals.as_mut().unwrap().signals[0].name = "Other saved".into();
    other.block_signals.as_mut().unwrap().signals[1].name = "Other saved too".into();
    for (i, signal) in other.block_signals.as_mut().unwrap().signals.iter_mut().enumerate() {
        signal.channel_id = format!("ch-other-{i}");
    }
    let mut all = channels();
    all.push(InformationChannel { id: "ch-loose".into(), name: "Renamed channel".into(), ..all[2].clone() });
    all.iter_mut().find(|c| c.id == "ch-sig-a").unwrap().name = "Own channel".into();
    let layout = layout_of(all, board_tree(), FacilitiesDocument::new(vec![facility(record()), other]));

    let facts = layout_signal_facts(&layout, FACILITY);
    let saved: Vec<_> = facts.saved_signals.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(saved, ["Main 1 West", "Main 2 West"]);
    let in_use = facts.signal_names_in_use;

    for name in ["Other saved", "Other saved too", "Renamed channel"] {
        assert!(in_use.contains(name), "{name}: {in_use:?}");
    }
    for name in ["Main 1 West", "Main 2 West", "Own channel"] {
        assert!(!in_use.contains(name), "{name}: {in_use:?}");
    }
}
