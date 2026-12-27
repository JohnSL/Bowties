//! Spec 020 / E1a: offline Save + reopen roundtrip for an Automatic Block
//! Signals facility, through the real layout-directory write and read paths.

mod common;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use bowties_core::layout::channels::{
    apply_channel_deltas, ChannelBinding, ChannelOwnership, ChannelRole, ChannelsDocument,
    InformationChannel,
};
use bowties_core::layout::facilities::{
    apply_facility_deltas, BlockSignalsRecord, FacilitiesDocument,
    Facility, NodeLogicPlacement, PlacedLogicGroup, SignalRecord, SignalResources,
};
use bowties_core::facility_check::{
    compile_saved_facility, saved_block_signals_input, SavedFacilityCompile,
};
use bowties_core::layout::io::{
    read_layout_capture, write_layout_capture, LayoutDirectoryReadData, LayoutDirectoryWriteData,
};
use bowties_core::layout::manifest::LayoutManifest;
use bowties_core::layout::pending_changes::{PendingChange, PendingChangeKind, PendingChangeStatus};
use bowties_core::layout::state::LayoutState;
use bowties_core::layout::types::{LayoutEditDelta, LayoutFile};
use bowties_core::node_key::NodeKey;
use bowties_core::node_tree::NodeConfigTree;
use bowties_core::signaling::compiler::NodeConfigEdit;
use bowties_core::signaling::lamp_set::{SignalLamp, SignalType, THREE_LAMP_STYLE};
use bowties_core::signaling::{
    EntranceEnd, ExitEnd, FacilitySignalSettings, Movements, SelectedBlock, TravelDirection,
};
use common::{bare_board_tree, block_channel, detector_tree, set_int, DETECTOR};

const NODE: &str = "050101010700";

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bowties_it_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn signal_channel() -> InformationChannel {
    InformationChannel {
        id: "ch-sig-1".into(),
        name: "Signal 1".into(),
        role: ChannelRole::SignalIndication,
        style: "signal-lcc-rg".into(),
        ownership: ChannelOwnership::UserOwned,
        binding: ChannelBinding::SignalLccOutputs {
            node_key: NODE.into(),
        },
    }
}

fn abs_facility() -> Facility {
    Facility {
        facility_id: "abs-1".into(),
        template_id: "automatic-block-signals".into(),
        name: "Main ABS".into(),
        slot_bindings: BTreeMap::from([("signals".to_string(), vec!["ch-sig-1".to_string()])]),
        block_signals: Some(BlockSignalsRecord {
            direction: TravelDirection::Westward,
            movements: Movements::OneDirection,
            entrance_end: EntranceEnd::NoPlant,
            exit_end: ExitEnd::NothingBeyond,
            blocks: vec![SelectedBlock {
                block_id: "blk-1".into(),
                name: "Main 1".into(),
                joined_to_previous: false,
                turnouts: vec![],
            }],
            settings: FacilitySignalSettings::default(),
            signals: vec![SignalRecord {
                signal_id: "sig-0".into(),
                name: "Signal 1".into(),
                run: bowties_core::signaling::SignalRun::WithList,
                protected_block: "blk-1".into(),
                channel_id: "ch-sig-1".into(),
                resources: SignalResources {
                    node_key: NODE.into(),
                    mast: 3,
                    track_circuits: vec![1, 2],
                },
            }],
        }),
        panel: None,
    }
}

fn config_change(id: &str, offset: &str, value: &str) -> PendingChange {
    PendingChange {
        change_id: id.into(),
        kind: PendingChangeKind::Config,
        node_key: Some(NODE.into()),
        space: Some(253),
        offset: Some(offset.into()),
        baseline_value: "0".into(),
        planned_value: value.into(),
        status: PendingChangeStatus::Pending,
        error: None,
        updated_at: "2026-11-22T00:00:00Z".into(),
        origin: None,
    }
}

#[test]
fn offline_save_and_reopen_preserves_block_signals_facility() {
    let deltas = vec![
        LayoutEditDelta::CreateChannel { channel: signal_channel() },
        LayoutEditDelta::AddFacility { facility: abs_facility() },
        LayoutEditDelta::AttachChannelToSlot {
            facility_id: "abs-1".into(),
            slot_label: "signals".into(),
            channel_id: "ch-sig-1".into(),
        },
        LayoutEditDelta::SetLogicPlacement {
            node_key: NODE.into(),
            groups: vec![PlacedLogicGroup {
                facility_id: "abs-1".into(),
                signal_id: "sig-0".into(),
                first: 4,
                length: 2,
            }],
        },
    ];
    let mut facilities = FacilitiesDocument::default();
    let mut channels = ChannelsDocument::default();
    apply_channel_deltas(&mut channels, &deltas).unwrap();
    apply_facility_deltas(&mut facilities, &deltas).unwrap();

    let data = LayoutDirectoryWriteData {
        manifest: LayoutManifest::new(
            "abs-it".into(),
            "2026-11-22T00:00:00Z".into(),
            "2026-11-22T00:00:00Z".into(),
        ),
        node_snapshots: Vec::new(),
        bowties: LayoutFile::default(),
        pending_changes: vec![
            config_change("chg-1", "0x00000010", "5"),
            config_change("chg-2", "0x00000020", "7"),
        ],
        cdi_files: Vec::new(),
        channels,
        facilities,
    };
    let dir = temp_dir("roundtrip").join("layout");
    write_layout_capture(&dir, &data).unwrap();

    let manifest_yaml = std::fs::read_to_string(dir.join("manifest.yaml")).unwrap();
    assert!(manifest_yaml.contains("schemaVersion: 7"), "{manifest_yaml}");
    let facilities_yaml = std::fs::read_to_string(dir.join("facilities.yaml")).unwrap();
    assert!(facilities_yaml.contains("blockSignals:"), "{facilities_yaml}");

    let read = read_layout_capture(&dir).unwrap();
    assert_eq!(read.manifest.schema_version, 7);
    assert_eq!(read.facilities.schema_version, "4.0");
    assert_eq!(read.facilities.facilities, vec![abs_facility()]);
    let record = read.facilities.facilities[0].block_signals.as_ref().unwrap();
    assert_eq!(record.signals[0].channel_id, "ch-sig-1");
    assert_eq!(record.signals[0].resources.mast, 3);
    assert_eq!(record.signals[0].resources.track_circuits, vec![1, 2]);
    assert_eq!(
        read.facilities.logic_placement,
        vec![NodeLogicPlacement {
            node_key: NODE.into(),
            groups: vec![PlacedLogicGroup {
                facility_id: "abs-1".into(),
                signal_id: "sig-0".into(),
                first: 4,
                length: 2,
            }],
        }]
    );
    assert_eq!(read.facilities.facilities[0].slot_bindings["signals"], vec!["ch-sig-1"]);
    assert_eq!(read.channels.channels, vec![signal_channel()]);
    assert!(read.load_warnings.is_empty(), "{:?}", read.load_warnings);
    assert_eq!(read.pending_changes.len(), 2);
    assert!(read.pending_changes.iter().all(|c| c.node_key.as_deref() == Some(NODE)));
    assert_eq!(read.pending_changes[1].offset.as_deref(), Some("0x00000020"));
    assert_eq!(read.pending_changes[1].planned_value, "7");
}

fn write_v4_layout(dir: &PathBuf) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("manifest.yaml"),
        "schemaVersion: 4\nlayoutId: old\ncapturedAt: t\nlastSavedAt: t\nactiveMode: offline\nmatchThresholds:\n  likelySame: 80\n  uncertainMin: 40\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("facilities.yaml"),
        "schemaVersion: \"1.0\"\nfacilities:\n  - facilityId: f1\n    templateId: panel\n    name: Old\n    slotBindings: {}\n",
    )
    .unwrap();
}

#[test]
fn v4_layout_opens_and_facilities_without_block_signals_load_unchanged() {
    let dir = temp_dir("v4").join("layout");
    write_v4_layout(&dir);
    let read = read_layout_capture(&dir).unwrap();
    assert_eq!(read.manifest.schema_version, 4);
    assert_eq!(read.facilities.facilities.len(), 1);
    assert_eq!(read.facilities.facilities[0].name, "Old");
    assert_eq!(read.facilities.facilities[0].block_signals, None);
}

#[test]
fn schema_version_8_is_refused_with_newer_bowties_message_on_open() {
    let dir = temp_dir("v8").join("layout");
    write_v4_layout(&dir);
    let m = std::fs::read_to_string(dir.join("manifest.yaml"))
        .unwrap()
        .replace("schemaVersion: 4", "schemaVersion: 8");
    std::fs::write(dir.join("manifest.yaml"), m).unwrap();
    let err = read_layout_capture(&dir).unwrap_err();
    assert!(err.contains("newer version of Bowties"), "{err}");
}

fn data_with_facilities(facilities: FacilitiesDocument) -> LayoutDirectoryWriteData {
    LayoutDirectoryWriteData {
        manifest: LayoutManifest::new(
            "abs-it".into(),
            "2026-11-22T00:00:00Z".into(),
            "2026-11-22T00:00:00Z".into(),
        ),
        node_snapshots: Vec::new(),
        bowties: LayoutFile::default(),
        pending_changes: Vec::new(),
        cdi_files: Vec::new(),
        channels: ChannelsDocument::default(),
        facilities,
    }
}

fn v1_facilities_document() -> FacilitiesDocument {
    serde_yaml_ng::from_str("schemaVersion: \"1.0\"
facilities: []
").unwrap()
}

#[test]
fn applying_a_facility_to_a_v1_document_saves_it_as_current_schema_version() {
    let mut facilities = v1_facilities_document();
    apply_facility_deltas(
        &mut facilities,
        &[LayoutEditDelta::AddFacility { facility: abs_facility() }],
    )
    .unwrap();
    let dir = temp_dir("v1_apply").join("layout");
    write_layout_capture(&dir, &data_with_facilities(facilities)).unwrap();
    let yaml = std::fs::read_to_string(dir.join("facilities.yaml")).unwrap();
    assert!(yaml.contains("schemaVersion: '4.0'") || yaml.contains("schemaVersion: \"4.0\""), "{yaml}");
    assert_eq!(read_layout_capture(&dir).unwrap().facilities.schema_version, "4.0");
}

#[test]
fn saving_an_untouched_v1_facilities_document_stamps_current_schema_version() {
    let dir = temp_dir("v1_untouched").join("layout");
    write_layout_capture(&dir, &data_with_facilities(v1_facilities_document())).unwrap();
    assert_eq!(read_layout_capture(&dir).unwrap().facilities.schema_version, "4.0");
}

#[test]
fn a_signal_channel_stores_only_its_node_and_old_files_still_load_and_save_with_the_new_name() {
    let saved = serde_yaml_ng::to_string(&ChannelsDocument::new(vec![signal_channel()])).unwrap();
    assert!(!saved.contains("greenOutput") && !saved.contains("redOutput"), "new saves omit the pins: {saved}");

    let old = format!(
        "schemaVersion: '2.0'\nchannels:\n- id: ch-sig-1\n  name: Signal 1\n  role: signal-indication\n  style: signal-lcc-rg\n  ownership: user-owned\n  binding:\n    kind: signalLccRgOutputs\n    nodeKey: '{NODE}'\n    greenOutput: 1\n    redOutput: 2\n"
    );
    let loaded: ChannelsDocument = serde_yaml_ng::from_str(&old).expect("an old channels file still loads");

    assert_eq!(loaded.channels[0].binding, ChannelBinding::SignalLccOutputs { node_key: NODE.into() });
    let resaved = serde_yaml_ng::to_string(&loaded).unwrap();
    assert!(resaved.contains("kind: signalLccOutputs") && !resaved.contains("signalLccRgOutputs"), "{resaved}");
}

/// [`bare_board_tree`] with the given pins in mast 1's `(rule, slot, pin)` lamp slots.
fn signal_board(lamp_slots: &[(u32, u32, i64)]) -> NodeConfigTree {
    let mut tree = bare_board_tree();
    for &(rule, slot, pin) in lamp_slots {
        set_int(&mut tree, &format!("Rule to Aspect/Mast[1]/Rule[{rule}]/Appearance[{slot}]/Lamp Selection"), pin);
    }
    tree
}

/// The layout as the app opens it: what was read, plus its boards' trees.
fn open_with_boards(read: LayoutDirectoryReadData, board: NodeConfigTree) -> LayoutState {
    let mut layout = LayoutState::from_loaded(
        PathBuf::from("roundtrip-test"),
        read,
        HashMap::new(),
        HashMap::new(),
    );
    layout.set_config_tree(NodeKey::parse(NODE).unwrap(), board);
    layout.set_config_tree(NodeKey::parse(DETECTOR).unwrap(), detector_tree());
    layout
}

/// [`abs_facility`] on mast 1, the mast [`signal_board`] sets up.
fn mast_1_facility() -> Facility {
    let mut facility = abs_facility();
    facility.block_signals.as_mut().unwrap().signals[0].resources =
        SignalResources { node_key: NODE.into(), mast: 1, track_circuits: vec![1] };
    facility
}

/// Red on #3 and green on #1, as a two-LED mast holds them.
fn two_led_board() -> NodeConfigTree {
    signal_board(&[(1, 1, 3), (2, 1, 3), (2, 2, 1), (3, 1, 1)])
}

/// Rewrite one file of a saved layout, requiring the text to be there.
fn rewrite(dir: &PathBuf, file: &str, from: &str, to: &str) {
    let text = std::fs::read_to_string(dir.join(file)).unwrap();
    assert!(text.contains(from), "{file} has no {from:?}: {text}");
    std::fs::write(dir.join(file), text.replace(from, to)).unwrap();
}

#[test]
fn a_version_6_two_led_layout_opens_as_searchlight_two_led_with_nothing_to_save() {
    let channels = vec![block_channel("blk-1", 1), signal_channel()];
    let mut data = data_with_facilities(FacilitiesDocument::new(vec![mast_1_facility()]));
    data.channels = ChannelsDocument::new(channels);
    let dir = temp_dir("v6_two_led").join("layout");
    write_layout_capture(&dir, &data).unwrap();
    // As the previous release wrote it: older versions and no signal type.
    rewrite(&dir, "manifest.yaml", "schemaVersion: 7", "schemaVersion: 6");
    rewrite(&dir, "channels.yaml", "kind: signalLccOutputs", "kind: signalLccRgOutputs");
    rewrite(&dir, "facilities.yaml", "schemaVersion: '4.0'", "schemaVersion: '3.0'");
    rewrite(&dir, "facilities.yaml", "      signalType: searchlightTwoLed\n", "");
    rewrite(&dir, "channels.yaml", "schemaVersion: '3.0'", "schemaVersion: '2.0'");

    let read = read_layout_capture(&dir).unwrap();

    assert_eq!(read.manifest.schema_version, 6);
    assert_eq!(read.facilities.schema_version, "3.0");
    assert_eq!(read.channels.schema_version, "2.0");
    assert!(read.panel_migration.is_none(), "{:?}", read.panel_migration);
    assert!(read.pending_changes.is_empty());
    assert!(read.load_warnings.is_empty(), "{:?}", read.load_warnings);
    let loaded = read.facilities.clone();
    let record = loaded.facilities[0].block_signals.clone().unwrap();
    assert_eq!(record.settings.signal_type, SignalType::SearchlightTwoLed);

    let layout = open_with_boards(read, two_led_board());
    let (line, wiring) = saved_block_signals_input(&layout, "abs-1").expect("edit seed");

    assert_eq!(
        wiring[0].pins.iter().map(|(lamp, pin)| (*lamp, *pin)).collect::<Vec<_>>(),
        [(SignalLamp::Stop, 3), (SignalLamp::Clear, 1)]
    );
    // The record the editor would stage from the seed is the saved one.
    let restaged = BlockSignalsRecord {
        direction: line.direction,
        movements: line.movements,
        entrance_end: line.entrance_end,
        exit_end: line.exit_end,
        blocks: line.blocks,
        settings: line.settings,
        signals: record
            .signals
            .iter()
            .map(|s| SignalRecord { name: line.signal_names[&s.signal_id].clone(), ..s.clone() })
            .collect(),
    };
    assert_eq!(restaged, record);
    let mut staged = loaded.clone();
    apply_facility_deltas(
        &mut staged,
        &[LayoutEditDelta::SetBlockSignalsRecord { facility_id: "abs-1".into(), record: restaged }],
    )
    .unwrap();
    assert_eq!(staged.facilities, loaded.facilities);
}

/// The one-signal facility with three LEDs on mast 1.
fn three_led_facility() -> Facility {
    let mut facility = mast_1_facility();
    facility.block_signals.as_mut().unwrap().settings.signal_type = SignalType::SearchlightThreeLed;
    facility
}

fn three_led_board() -> NodeConfigTree {
    signal_board(&[(1, 1, 3), (2, 1, 5), (3, 1, 1)])
}

fn produced_edits(layout: &LayoutState) -> Vec<NodeConfigEdit> {
    match compile_saved_facility(layout, "abs-1") {
        SavedFacilityCompile::Produced { edits, .. } => edits,
        other => panic!("expected a produced compile, got {other:?}"),
    }
}

#[test]
fn a_three_led_facility_saved_and_reopened_compiles_the_same_and_version_8_is_refused() {
    let signal = InformationChannel { style: THREE_LAMP_STYLE.into(), ..signal_channel() };
    let mut facilities = FacilitiesDocument::new(vec![three_led_facility()]);
    facilities.logic_placement = vec![NodeLogicPlacement {
        node_key: NODE.into(),
        groups: vec![PlacedLogicGroup { facility_id: "abs-1".into(), signal_id: "sig-0".into(), first: 1, length: 1 }],
    }];
    let mut data = data_with_facilities(facilities.clone());
    data.channels = ChannelsDocument::new(vec![block_channel("blk-1", 1), signal]);
    let before = open_with_boards(
        LayoutDirectoryReadData {
            manifest: data.manifest.clone(),
            node_snapshots: Vec::new(),
            bowties: LayoutFile::default(),
            pending_changes: Vec::new(),
            recovery_occurred: false,
            channels: data.channels.clone(),
            facilities,
            load_warnings: Vec::new(),
            panel_migration: None,
        },
        three_led_board(),
    );
    let edits_before = produced_edits(&before);
    assert!(!edits_before.is_empty());
    let dir = temp_dir("three_led").join("layout");
    write_layout_capture(&dir, &data).unwrap();
    let channels_yaml = std::fs::read_to_string(dir.join("channels.yaml")).unwrap();
    assert!(!channels_yaml.contains("greenOutput") && !channels_yaml.contains("redOutput") && !channels_yaml.contains("pins"), "{channels_yaml}");

    let read = read_layout_capture(&dir).unwrap();

    assert_eq!(
        read.facilities.facilities[0].block_signals.as_ref().unwrap().settings.signal_type,
        SignalType::SearchlightThreeLed
    );
    assert_eq!(read.channels.channels[1].style, THREE_LAMP_STYLE);
    assert_eq!(read.channels.channels[1].binding, ChannelBinding::SignalLccOutputs { node_key: NODE.into() });
    assert_eq!(produced_edits(&open_with_boards(read, three_led_board())), edits_before);

    rewrite(&dir, "manifest.yaml", "schemaVersion: 7", "schemaVersion: 8");
    let err = read_layout_capture(&dir).unwrap_err();
    assert!(err.contains("newer version of Bowties"), "{err}");
}

#[test]
fn a_signal_records_its_run_and_a_record_without_one_reads_as_with_list() {
    let old = "signalId: sig-0\nname: Signal 1\nprotectedBlock: blk-1\nchannelId: ch-sig-1\nresources:\n  nodeKey: n\n  mast: 1\n";
    let record: SignalRecord = serde_yaml_ng::from_str(old).unwrap();
    let written = serde_yaml_ng::to_string(&record).unwrap();
    assert!(written.contains("run: withList"), "{written}");

    let against: SignalRecord = serde_yaml_ng::from_str(&format!("{old}run: againstList\n")).unwrap();
    let written = serde_yaml_ng::to_string(&against).unwrap();
    assert!(written.contains("run: againstList"), "{written}");
}
