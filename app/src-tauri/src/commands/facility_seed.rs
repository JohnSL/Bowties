//! IPC boundary for seeding the facility editors from a saved facility
//! (spec 022 S8). Validation and error translation only; the mapping from the
//! saved record to editor input is `bowties_core::facility_check`.

use bowties_core::facility_check::{lamp_selection, saved_block_signals_input, saved_panel_input};
use bowties_core::layout::facilities::LitWhen;
use bowties_core::layout::state::LayoutState;
use bowties_core::node_key::NodeKey;
use bowties_core::facility_check::SavedSignalWiring;
use bowties_core::signaling::BlockSignalsRequest;
use serde::Serialize;

use crate::state::AppState;

/// A panel lamp as the Panel editor holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedLamp {
    pub node_key: String,
    pub output: u32,
}

/// One panel entry as the Panel editor holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedPanelEntry {
    pub entry_id: String,
    pub block_id: String,
    pub block_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lit_when: Option<LitWhen>,
    /// Omitted when the row has no readable pin, as the editor does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lamp: Option<SeedLamp>,
}

/// What an editor opens on for an existing facility (contract `FacilityEditSeed`).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FacilityEditSeed {
    BlockSignals { line: BlockSignalsRequest, wiring: Vec<SavedSignalWiring> },
    Panel { entries: Vec<SeedPanelEntry> },
}

/// The editor seed for a saved facility, over the effective view.
pub fn facility_edit_seed(layout: Option<&LayoutState>, facility_id: &str) -> Result<FacilityEditSeed, String> {
    let layout = layout.ok_or_else(|| "No layout is open.".to_string())?;
    let facility = layout
        .effective_facilities()
        .facilities
        .iter()
        .find(|f| f.facility_id == facility_id)
        .ok_or_else(|| format!("No facility '{facility_id}' is saved."))?;
    if facility.template_id == "panel" {
        let pin_of = |node_key: &str, row: u32| {
            let tree = layout.effective_config_tree(&NodeKey::parse(node_key).ok()?)?;
            lamp_selection(&tree, row)
        };
        let entries = saved_panel_input(layout, facility_id, pin_of).map_err(|u| u.detail)?;
        return Ok(FacilityEditSeed::Panel {
            entries: entries
                .into_iter()
                .map(|e| SeedPanelEntry {
                    entry_id: e.entry_id,
                    block_id: e.block_id,
                    block_name: e.block_name,
                    lit_when: e.lit_when,
                    lamp: e.lamp.and_then(|l| Some(SeedLamp { node_key: l.node_key, output: l.pin? })),
                })
                .collect(),
        });
    }
    let (line, wiring) = saved_block_signals_input(layout, facility_id).map_err(|u| u.detail)?;
    Ok(FacilityEditSeed::BlockSignals { line, wiring })
}

/// Read-only: what the facility editor opens on for a saved facility.
#[tauri::command]
pub async fn get_facility_edit_seed(
    state: tauri::State<'_, AppState>,
    facility_id: String,
) -> Result<FacilityEditSeed, String> {
    let guard = state.layout_state.read().await;
    facility_edit_seed(guard.as_ref(), &facility_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashMap};
    use std::path::PathBuf;

    use bowties_core::layout::channels::{
        ChannelBinding, ChannelOwnership, ChannelRole, ChannelsDocument, InformationChannel,
    };
    use bowties_core::layout::facilities::{
        BlockSignalsRecord, FacilitiesDocument, Facility, LitWhen, PanelEntry, PanelRecord,
        SignalRecord, SignalResources,
    };
    use bowties_core::layout::io::LayoutDirectoryReadData;
    use bowties_core::layout::manifest::LayoutManifest;
    use bowties_core::layout::types::LayoutFile;
    use bowties_core::node_key::NodeKey;
    use bowties_core::node_tree::{build_node_config_tree, ConfigNode, ConfigValue, LeafType, NodeConfigTree};
    use bowties_core::signaling::slots::LeafPathIndex;
    use bowties_core::signaling::{
        EntranceEnd, ExitEnd, FacilitySignalSettings, Movements, SelectedBlock, TravelDirection,
    };

    const CDI: &str = include_str!("../../../../docs/ref/RR-CirKits_Inc__Signal-LCC_rev-C7c.cdi.xml");
    const BOARD: &str = "050101010700";

    fn channel(id: &str, role: ChannelRole, binding: ChannelBinding) -> InformationChannel {
        InformationChannel {
            id: id.into(),
            name: format!("name-{id}"),
            role,
            style: "s".into(),
            ownership: ChannelOwnership::UserOwned,
            binding,
        }
    }

    fn board_with_pin(row: u32, pin: i64) -> NodeConfigTree {
        fn zero(nodes: &mut [ConfigNode]) {
            for n in nodes {
                match n {
                    ConfigNode::Leaf(l) if l.element_type == LeafType::Int => l.value = Some(ConfigValue::Int { value: 0 }),
                    ConfigNode::Leaf(_) => {}
                    ConfigNode::Group(g) => zero(&mut g.children),
                }
            }
        }
        let mut tree = build_node_config_tree("05.01.01.01.07.00", &lcc_rs::cdi::parser::parse_cdi(CDI).unwrap());
        for seg in &mut tree.segments {
            zero(&mut seg.children);
        }
        set_pin(&mut tree, &format!("Direct Lamp Control/Lamp[{row}]/Lamp Selection"), pin);
        tree
    }

    fn set_pin(tree: &mut NodeConfigTree, path: &str, pin: i64) {
        fn set(nodes: &mut [ConfigNode], at: (u8, u32), value: i64) {
            for n in nodes {
                match n {
                    ConfigNode::Leaf(l) if (l.space, l.address) == at => l.value = Some(ConfigValue::Int { value }),
                    ConfigNode::Leaf(_) => {}
                    ConfigNode::Group(g) => set(&mut g.children, at, value),
                }
            }
        }
        let at = LeafPathIndex::new(tree).leaf(path).map(|l| (l.space, l.address)).unwrap();
        for seg in &mut tree.segments {
            set(&mut seg.children, at, pin);
        }
    }

    fn layout(facilities: Vec<Facility>, channels: Vec<InformationChannel>) -> LayoutState {
        let mut layout = LayoutState::from_loaded(
            PathBuf::from("facility-seed-test"),
            LayoutDirectoryReadData {
                manifest: LayoutManifest {
                    schema_version: 4,
                    layout_id: "t".into(),
                    captured_at: "2026-12-20T00:00:00Z".into(),
                    last_saved_at: "2026-12-20T00:00:00Z".into(),
                    active_mode: "offline_file".into(),
                    match_thresholds: Default::default(),
                    connections: vec![],
                },
                node_snapshots: vec![],
                bowties: LayoutFile::default(),
                pending_changes: vec![],
                recovery_occurred: false,
                channels: ChannelsDocument::new(channels),
                facilities: FacilitiesDocument::new(facilities),
                load_warnings: vec![],
                panel_migration: None,
            },
            HashMap::new(),
            HashMap::new(),
        );
        let mut board = board_with_pin(5, 9);
        // The board's rules moved mast 1's red to #10 (the channel binding no longer names pins).
        for (rule, slot, pin) in [(1, 1, 10), (2, 1, 10), (2, 2, 1), (3, 1, 1)] {
            set_pin(&mut board, &format!("Rule to Aspect/Mast[1]/Rule[{rule}]/Appearance[{slot}]/Lamp Selection"), pin);
        }
        layout.set_config_tree(NodeKey::parse(BOARD).unwrap(), board);
        layout
    }

    fn abs_facility() -> Facility {
        Facility {
            facility_id: "abs-1".into(),
            template_id: "automatic-block-signals".into(),
            name: "Main ABS".into(),
            slot_bindings: BTreeMap::new(),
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
                    signal_id: "sig-a".into(),
                    name: "Main 1 West".into(),
                    run: bowties_core::signaling::SignalRun::WithList,
                    protected_block: "blk-1".into(),
                    channel_id: "ch-sig-a".into(),
                    resources: SignalResources { node_key: BOARD.into(), mast: 1, track_circuits: vec![] },
                }],
            }),
            panel: None,
        }
    }

    fn panel_facility() -> Facility {
        Facility {
            facility_id: "pnl-1".into(),
            template_id: "panel".into(),
            name: "Yard Panel".into(),
            slot_bindings: BTreeMap::new(),
            block_signals: None,
            panel: Some(PanelRecord {
                lit_when: LitWhen::Occupied,
                entries: vec![
                    PanelEntry { entry_id: "e1".into(), block_id: "blk-1".into(), lamp_channel_id: Some("lamp-5".into()), lit_when: Some(LitWhen::Clear) },
                    PanelEntry { entry_id: "e2".into(), block_id: "blk-2".into(), lamp_channel_id: Some("lamp-7".into()), lit_when: None },
                ],
            }),
        }
    }

    fn channels() -> Vec<InformationChannel> {
        let block = |id: &str, input| {
            channel(id, ChannelRole::BlockOccupancy, ChannelBinding::ConnectorInput {
                node_key: "05010101FF01".into(),
                connector: "detector".into(),
                input,
            })
        };
        vec![
            block("blk-1", 1),
            block("blk-2", 2),
            channel("ch-sig-a", ChannelRole::SignalIndication, ChannelBinding::SignalLccOutputs {
                node_key: BOARD.into(),
            }),
            channel("lamp-5", ChannelRole::LampIndicator, ChannelBinding::LampRow { node_key: BOARD.into(), row_ordinal: 5 }),
            channel("lamp-7", ChannelRole::LampIndicator, ChannelBinding::LampRow { node_key: BOARD.into(), row_ordinal: 7 }),
        ]
    }

    #[test]
    fn block_signals_seed_is_the_line_and_wiring_the_editor_composes_with() {
        let ls = layout(vec![abs_facility(), panel_facility()], channels());

        let v = serde_json::to_value(facility_edit_seed(Some(&ls), "abs-1").unwrap()).unwrap();

        assert_eq!(v["kind"], "blockSignals");
        assert_eq!(v["line"]["facilityId"], "abs-1");
        assert_eq!(v["line"]["facilityName"], "Main ABS");
        assert_eq!(v["line"]["blocks"][0]["blockId"], "blk-1");
        assert_eq!(
            v["wiring"],
            serde_json::json!([{ "signalId": "sig-a", "nodeKey": BOARD, "pins": { "stop": 10, "clear": 1 } }])
        );
    }

    #[test]
    fn panel_seed_carries_blocks_overrides_and_pins_and_omits_a_lamp_without_a_pin() {
        let ls = layout(vec![abs_facility(), panel_facility()], channels());

        let v = serde_json::to_value(facility_edit_seed(Some(&ls), "pnl-1").unwrap()).unwrap();

        assert_eq!(v["kind"], "panel");
        assert_eq!(
            v["entries"],
            serde_json::json!([
                { "entryId": "e1", "blockId": "blk-1", "blockName": "name-blk-1", "litWhen": "clear",
                  "lamp": { "nodeKey": BOARD, "output": 9 } },
                { "entryId": "e2", "blockId": "blk-2", "blockName": "name-blk-2" }
            ])
        );
    }

    #[test]
    fn a_missing_layout_or_facility_is_an_error_string() {
        let ls = layout(vec![abs_facility()], channels());
        assert_eq!(facility_edit_seed(None, "abs-1").unwrap_err(), "No layout is open.");
        assert!(facility_edit_seed(Some(&ls), "nope").unwrap_err().contains("nope"));
    }
}
