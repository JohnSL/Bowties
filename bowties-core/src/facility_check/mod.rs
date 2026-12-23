//! Saved-facility check (spec 022 S8): what a saved facility produces on its nodes.
//!
//! [`compile_saved_facility`] is the one owner of "record + bindings -> the
//! values the facility writes". It reads only the facility's saved inputs
//! (its record and resources, its recorded Logic placement, the wiring and
//! block channels, and the mast set-aspect events and Link Addresses the
//! recipe reads without ever writing at their own path) and runs the pure emit
//! stage. It allocates nothing, picks no free slot, reads no slot in-use or
//! claimed flag, no output owner or hardware evidence and releases nothing, so
//! drift on the board, or an outside owner, cannot erase what the facility
//! expects. A facility whose inputs are not all there is reported as
//! [`SavedFacilityCompile::CannotCheck`], never as having no expectations.
//!
//! A Panel facility compiles in [`panel`]: see [`saved_panel_input`] for its mapping.

mod panel;
pub use panel::{lamp_selection, panel_pin_clashes, saved_panel_input, PinClash, SavedPanelEntry, SavedPanelLamp};

use std::borrow::Cow;
use std::collections::HashMap;

use serde::Serialize;

use crate::layout::channels::{ChannelBinding, ChannelRole, InformationChannel};
use crate::layout::facilities::{
    canonical_node_key, BlockSignalsRecord, Facility, PlacedLogicGroup, SignalResources,
};
use crate::layout::state::LayoutState;
use crate::node_key::NodeKey;
use crate::node_tree::NodeConfigTree;
use crate::signaling::compiler::{
    aspect_events_of, link_address_of, mast_lamp_selection_paths, scope_issues, usable, NodeConfigEdit,
    NodeSlotFacts, SignalLamp, SignalWiring,
};
use crate::signaling::outputs::{mast_lamp_board_pins, signal_lamp_records};
use crate::signaling::detection::block_occupancy_events;
use crate::signaling::emit::{emit_block_signals, BlockSignalsEmitInput, NextSignalEmit, SignalEmit};
use crate::signaling::slots::node_slot_facts;
use crate::signaling::{
    derive_line_signals, BlockSignalsRequest, NextSignal, SavedSignalBoard, SavedSignalIdentity, SignalPreview,
};

/// Why a saved facility's expectations could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CannotCheckReason {
    /// The record is not whole: a signal without resources, a Track Circuit missing, no record.
    RecordInconsistent,
    /// A signal has no `signalLccRgOutputs` binding.
    SignalWiringMissing,
    /// A signal's lamp is set to different pins in different aspect rules on its board.
    SignalLampMixed,
    /// A signal's Logic group is not in the recorded placement.
    LogicGroupMissing,
    /// A protected block has no block-occupancy channel.
    BlockChannelMissing,
    /// A protected block's occupied or clear event is not available.
    OccupancyEventsMissing,
    /// A mast's set-aspect events are not read.
    AspectEventsMissing,
    /// The next signal's mast Link Address is not read.
    LinkAddressMissing,
    /// A node the recipe reads has no configuration tree.
    NodeTreeMissing,
    /// The record asks for something this release does not compile.
    UnsupportedScope,
}

/// The signal and lamp a can't-check is about, when one is known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UncheckedPart {
    /// The signal's id (the facility part id).
    pub part_id: String,
    pub lamp: SignalLamp,
}

/// A reason with the sentence that explains it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unchecked {
    pub reason: CannotCheckReason,
    pub detail: String,
    pub part: Option<UncheckedPart>,
}

fn unchecked<T>(reason: CannotCheckReason, detail: impl Into<String>) -> Result<T, Unchecked> {
    Err(Unchecked { reason, detail: detail.into(), part: None })
}

/// The outcome of compiling one saved facility.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedFacilityCompile {
    /// Not a kind this check compiles (a Block Indicator or an unknown id).
    NotApplicable,
    /// The values the facility writes, and the paths it reads from the node
    /// (no expectation may be derived from a read path): an ABS signal's mast
    /// lamp slots and a Panel's lamp rows' Lamp Selection, which the board owns.
    Produced {
        facility_id: String,
        name: String,
        edits: Vec<NodeConfigEdit>,
        node_read: Vec<(String, String)>,
    },
    CannotCheck {
        facility_id: String,
        name: String,
        /// The nodes the facility's saved inputs name.
        node_keys: Vec<String>,
        reason: CannotCheckReason,
        detail: String,
        /// The signal and lamp the reason is about, when known.
        part: Option<UncheckedPart>,
    },
}

/// The saved signals of an existing facility, so editing keeps their IDs.
/// Empty when the facility is new or has no Automatic Block Signals record.
pub fn saved_signals_from_layout(layout: &LayoutState, facility_id: &str) -> Vec<SavedSignalIdentity> {
    layout
        .effective_facilities()
        .facilities
        .iter()
        .find(|f| f.facility_id == facility_id)
        .and_then(|f| f.block_signals.as_ref())
        .map(|record| {
            record
                .signals
                .iter()
                .map(|s| SavedSignalIdentity {
                    signal_id: s.signal_id.clone(),
                    protected_block: s.protected_block.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Each saved signal's mast and lamp pins: as the effective configuration holds
/// them and as of the last Save (the saved layer's tree). A signal whose board
/// tree is not loaded is left out.
pub fn saved_signal_boards_from_layout(layout: &LayoutState, facility_id: &str) -> Vec<SavedSignalBoard> {
    let Some(record) = layout
        .effective_facilities()
        .facilities
        .iter()
        .find(|f| f.facility_id == facility_id)
        .and_then(|f| f.block_signals.as_ref())
    else {
        return Vec::new();
    };
    record
        .signals
        .iter()
        .filter_map(|signal| {
            let key = NodeKey::parse(&signal.resources.node_key).ok()?;
            let effective = layout.effective_config_tree(&key)?;
            let saved = layout.saved_node(&key).and_then(|node| node.tree.as_ref());
            Some(SavedSignalBoard {
                signal_id: signal.signal_id.clone(),
                node_key: signal.resources.node_key.clone(),
                mast: signal.resources.mast,
                lamps: signal_lamp_records(&effective, saved, signal.resources.mast),
            })
        })
        .collect()
}

/// The pin each lamp of a signal uses on its board: a lamp shows one only when
/// the board settles it on a single pin. Derived from the board, never saved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalBoardPins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub red: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub green: Option<u32>,
}

/// The board pins of one saved signal's recorded mast, read from the effective
/// tree ([`mast_lamp_board_pins`]). `None` when the board's tree is not loaded.
fn signal_board_pins(layout: &LayoutState, signal: &crate::layout::facilities::SignalRecord) -> Option<SignalBoardPins> {
    let key = NodeKey::parse(&signal.resources.node_key).ok()?;
    let tree = layout.effective_config_tree(&key)?;
    let lamps = mast_lamp_board_pins(&tree, signal.resources.mast);
    let pin_of = |lamp: SignalLamp| {
        let lamp = lamps.iter().find(|l| l.lamp == lamp)?;
        match lamp.pins.as_slice() {
            [only] => Some(only.pin),
            _ => None,
        }
    };
    Some(SignalBoardPins { red: pin_of(SignalLamp::Red), green: pin_of(SignalLamp::Green) })
}

/// Board pins of every saved ABS signal, keyed by the signal's channel id, for
/// the channel listing. A signal with no loaded board tree has no entry.
pub fn signal_board_pins_by_channel(layout: &LayoutState) -> HashMap<String, SignalBoardPins> {
    layout
        .effective_facilities()
        .facilities
        .iter()
        .filter_map(|f| f.block_signals.as_ref())
        .flat_map(|record| record.signals.iter())
        .filter_map(|signal| Some((signal.channel_id.clone(), signal_board_pins(layout, signal)?)))
        .collect()
}

/// A saved signal's wiring as the board holds it: the node its channel is bound
/// to and the pin each lamp uses on that board. A lamp on several pins, or on
/// none, has no pin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSignalWiring {
    pub signal_id: String,
    pub node_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub red_output: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub green_output: Option<u32>,
}

/// The one mapping from a saved Automatic Block Signals record and its channel
/// bindings to compile input: the Line (without `saved_signals`, which the
/// compile fills from the layout) and the wiring of each signal whose channel is
/// bound to `signalLccRgOutputs`. The board owns the pins: each lamp's pin is
/// read from the effective tree of the signal's recorded mast
/// ([`mast_lamp_board_pins`]), settled on one pin or none. A signal with no such
/// binding is left out of the wiring, as the editors show it; the compile
/// reports it.
pub fn saved_block_signals_input(
    layout: &LayoutState,
    facility_id: &str,
) -> Result<(BlockSignalsRequest, Vec<SavedSignalWiring>), Unchecked> {
    let Some(facility) = layout.effective_facilities().facilities.iter().find(|f| f.facility_id == facility_id)
    else {
        return unchecked(CannotCheckReason::RecordInconsistent, format!("No facility '{facility_id}' is saved."));
    };
    let Some(record) = facility.block_signals.as_ref() else {
        return unchecked(
            CannotCheckReason::RecordInconsistent,
            format!("'{}' has no Automatic Block Signals record.", facility.name),
        );
    };
    let line = BlockSignalsRequest {
        facility_id: facility.facility_id.clone(),
        facility_name: facility.name.clone(),
        direction: record.direction.clone(),
        movements: record.movements.clone(),
        blocks: record.blocks.clone(),
        entrance_end: record.entrance_end.clone(),
        exit_end: record.exit_end.clone(),
        settings: record.settings.clone(),
        signal_overrides: Vec::new(),
        signal_names: record.signals.iter().map(|s| (s.signal_id.clone(), s.name.clone())).collect(),
        release: Vec::new(),
        bindings: Vec::new(),
        saved_signals: Vec::new(),
        signal_boards: Vec::new(),
    };
    let channels = &layout.effective_channels().channels;
    let wiring = record
        .signals
        .iter()
        .filter_map(|signal| {
            let channel = channels.iter().find(|c| c.id == signal.channel_id)?;
            match &channel.binding {
                ChannelBinding::SignalLccRgOutputs { node_key, .. } => {
                    let pins = signal_board_pins(layout, signal).unwrap_or_default();
                    Some(SavedSignalWiring {
                        signal_id: signal.signal_id.clone(),
                        node_key: node_key.clone(),
                        red_output: pins.red,
                        green_output: pins.green,
                    })
                }
                _ => None,
            }
        })
        .collect();
    Ok((line, wiring))
}

/// Compile a saved facility from its saved inputs alone.
pub fn compile_saved_facility(layout: &LayoutState, facility_id: &str) -> SavedFacilityCompile {
    let doc = layout.effective_facilities();
    let Some(facility) = doc.facilities.iter().find(|f| f.facility_id == facility_id) else {
        return SavedFacilityCompile::NotApplicable;
    };
    if facility.panel.is_some() && facility.template_id == "panel" {
        return panel::compile_panel_facility(layout, facility);
    }
    let Some(record) = facility.block_signals.as_ref() else {
        return SavedFacilityCompile::NotApplicable;
    };
    match compile_block_signals_record(layout, facility, record) {
        Ok((edits, node_read)) => SavedFacilityCompile::Produced {
            facility_id: facility.facility_id.clone(),
            name: facility.name.clone(),
            edits,
            node_read,
        },
        Err(Unchecked { reason, detail, part }) => SavedFacilityCompile::CannotCheck {
            facility_id: facility.facility_id.clone(),
            name: facility.name.clone(),
            node_keys: block_signals_node_keys(layout, facility, record),
            reason,
            detail,
            part,
        },
    }
}

/// The nodes an ABS facility's saved inputs name: its signals' resource nodes
/// and the boards that hold its Logic groups.
fn block_signals_node_keys(layout: &LayoutState, facility: &Facility, record: &BlockSignalsRecord) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    let mut add = |key: &str| {
        if !keys.iter().any(|k| canonical_node_key(k) == canonical_node_key(key)) {
            keys.push(key.to_string());
        }
    };
    for signal in &record.signals {
        add(&signal.resources.node_key);
    }
    for board in &layout.effective_facilities().logic_placement {
        if board.groups.iter().any(|g| g.facility_id == facility.facility_id) {
            add(&board.node_key);
        }
    }
    keys
}

/// Whether a saved signal's lamp is set to several different pins on its board
/// (as opposed to none): the board's rules disagree, so no single pin exists.
fn lamp_is_mixed(layout: &LayoutState, record: &BlockSignalsRecord, signal_id: &str, lamp: SignalLamp) -> bool {
    let Some(signal) = record.signals.iter().find(|s| s.signal_id == signal_id) else {
        return false;
    };
    let Some(tree) = NodeKey::parse(&signal.resources.node_key).ok().and_then(|key| layout.effective_config_tree(&key))
    else {
        return false;
    };
    mast_lamp_board_pins(&tree, signal.resources.mast)
        .iter()
        .any(|l| l.lamp == lamp && l.pins.len() > 1)
}

fn same_node(a: &str, b: &str) -> bool {
    canonical_node_key(a) == canonical_node_key(b)
}

fn compile_block_signals_record(
    layout: &LayoutState,
    facility: &Facility,
    record: &BlockSignalsRecord,
) -> Result<(Vec<NodeConfigEdit>, Vec<(String, String)>), Unchecked> {
    let (mut line, wiring) = saved_block_signals_input(layout, &facility.facility_id)?;
    line.saved_signals = saved_signals_from_layout(layout, &facility.facility_id);
    let signals = derive_line_signals(&line);
    if let Some((_, _, detail)) = scope_issues(&line, &signals).first() {
        return unchecked(CannotCheckReason::UnsupportedScope, *detail);
    }

    let channels = &layout.effective_channels().channels;
    let trees = effective_trees_of(layout, record, &line, channels, &wiring);
    let tree_of = |key: &NodeKey| trees.get(key).map(|tree| &**tree);
    let facts_of = |node_key: &str| -> Result<NodeSlotFacts, Unchecked> {
        let tree = NodeKey::parse(node_key).ok().and_then(|key| trees.get(&key).map(|tree| &**tree));
        match tree {
            Some(tree) => Ok(node_slot_facts(node_key, tree, &[])),
            None => unchecked(
                CannotCheckReason::NodeTreeMissing,
                format!("The configuration of node {node_key} is not available."),
            ),
        }
    };
    let placed_on = |signal_id: &str, node_key: &str| -> Option<&PlacedLogicGroup> {
        layout
            .effective_facilities()
            .logic_placement
            .iter()
            .filter(|board| same_node(&board.node_key, node_key))
            .flat_map(|board| board.groups.iter())
            .find(|g| g.facility_id == facility.facility_id && g.signal_id == signal_id)
    };

    let resources_of = |signal: &SignalPreview| -> Result<&SignalResources, Unchecked> {
        match record.signals.iter().find(|s| s.signal_id == signal.signal_id) {
            Some(saved) => Ok(&saved.resources),
            None => unchecked(
                CannotCheckReason::RecordInconsistent,
                format!("{} has no saved mast and Logic.", signal.name),
            ),
        }
    };
    let wiring_of = |signal: &SignalPreview| -> Result<SignalWiring, Unchecked> {
        let Some(saved) = wiring.iter().find(|w| w.signal_id == signal.signal_id) else {
            return Err(Unchecked {
                reason: CannotCheckReason::SignalWiringMissing,
                detail: format!("No Signal LCC outputs are bound to {}.", signal.name),
                part: None,
            });
        };
        match (saved.red_output, saved.green_output) {
            (Some(red_output), Some(green_output)) => Ok(SignalWiring {
                signal_id: saved.signal_id.clone(),
                node_key: saved.node_key.clone(),
                red_output,
                green_output,
            }),
            (red, _) => {
                let lamp = if red.is_none() { SignalLamp::Red } else { SignalLamp::Green };
                let reason = if lamp_is_mixed(layout, record, &signal.signal_id, lamp) {
                    CannotCheckReason::SignalLampMixed
                } else {
                    CannotCheckReason::SignalWiringMissing
                };
                Err(Unchecked {
                    reason,
                    detail: format!(
                        "The {} lamp of {} is not on a single output pin of its board.",
                        if red.is_none() { "red" } else { "green" },
                        signal.name
                    ),
                    part: Some(UncheckedPart { part_id: signal.signal_id.clone(), lamp }),
                })
            }
        }
    };

    let mut emit = BlockSignalsEmitInput::default();
    let mut node_read = Vec::new();
    for signal in &signals {
        let resources = resources_of(signal)?;
        let wired = wiring_of(signal)?;
        if !same_node(&resources.node_key, &wired.node_key) {
            return unchecked(
                CannotCheckReason::RecordInconsistent,
                format!("{} is wired to a different Signal LCC than the one holding its mast.", signal.name),
            );
        }
        let next_signal = match &signal.next {
            NextSignal::Signal { signal_id } => signals.iter().find(|s| &s.signal_id == signal_id),
            _ => None,
        };
        let needed_logic = signal.protected_block_ids.len().max(1) as u32 + u32::from(next_signal.is_some());
        let Some(group) = placed_on(&signal.signal_id, &wired.node_key) else {
            return unchecked(
                CannotCheckReason::LogicGroupMissing,
                format!("The Logic of {} is not in the recorded placement.", signal.name),
            );
        };
        if group.length != needed_logic {
            return unchecked(
                CannotCheckReason::LogicGroupMissing,
                format!("The recorded Logic of {} does not match the rungs it needs.", signal.name),
            );
        }

        let mut occupancy = Vec::new();
        for block_id in &signal.protected_block_ids {
            if !channels.iter().any(|c| &c.id == block_id && c.role == ChannelRole::BlockOccupancy) {
                return unchecked(
                    CannotCheckReason::BlockChannelMissing,
                    format!("The block '{block_id}' protected by {} has no occupancy channel.", signal.name),
                );
            }
            let events = block_occupancy_events(channels, block_id, tree_of);
            match (usable(events.occupied), usable(events.clear)) {
                (Some(occupied), Some(clear)) => occupancy.push((occupied, clear)),
                _ => {
                    return unchecked(
                        CannotCheckReason::OccupancyEventsMissing,
                        format!("A block protected by {} has no occupied and clear event IDs.", signal.name),
                    )
                }
            }
        }

        let board = facts_of(&wired.node_key)?;
        let Some(events) = aspect_events_of(Some(&board), resources.mast, next_signal.is_some()) else {
            return unchecked(
                CannotCheckReason::AspectEventsMissing,
                format!("The set-aspect events of {}'s mast have not been read.", signal.name),
            );
        };
        let next = match next_signal {
            Some(next) => {
                let next_resources = resources_of(next)?;
                let next_wired = wiring_of(next)?;
                let Some(circuit) = resources.track_circuits.first().copied() else {
                    return unchecked(
                        CannotCheckReason::RecordInconsistent,
                        format!("{} has no saved Track Circuit.", signal.name),
                    );
                };
                let next_board = facts_of(&next_wired.node_key)?;
                let (Some(link), Some(approach)) =
                    (link_address_of(Some(&next_board), next_resources.mast), events.approach)
                else {
                    return unchecked(
                        CannotCheckReason::LinkAddressMissing,
                        format!("The Link Address of {}'s mast has not been read.", next.name),
                    );
                };
                Some(NextSignalEmit { name: next.name.clone(), circuit, link, approach })
            }
            None => None,
        };
        // The board owns each lamp's pin: the lamp slots are read, never expected.
        node_read.extend(mast_lamp_selection_paths(resources.mast).into_iter().map(|path| (wired.node_key.clone(), path)));
        emit.signals.push(SignalEmit {
            signal_id: signal.signal_id.clone(),
            name: signal.name.clone(),
            node_key: wired.node_key.clone(),
            red_output: wired.red_output,
            green_output: wired.green_output,
            mast: resources.mast,
            first_logic: group.first,
            occupancy,
            stop: events.stop,
            clear: events.clear,
            next,
        });
    }
    Ok((emit_block_signals(&emit), node_read))
}

/// The effective trees of the nodes the compile reads: the record's boards, the
/// wired boards and the detector nodes of the protected blocks.
fn effective_trees_of<'a>(
    layout: &'a LayoutState,
    record: &BlockSignalsRecord,
    line: &BlockSignalsRequest,
    channels: &[InformationChannel],
    wiring: &[SavedSignalWiring],
) -> HashMap<NodeKey, Cow<'a, NodeConfigTree>> {
    let detectors = line.blocks.iter().filter_map(|block| {
        match &channels.iter().find(|c| c.id == block.block_id)?.binding {
            ChannelBinding::ConnectorInput { node_key, .. } => Some(node_key.as_str()),
            _ => None,
        }
    });
    let keys = record
        .signals
        .iter()
        .map(|s| s.resources.node_key.as_str())
        .chain(wiring.iter().map(|w| w.node_key.as_str()))
        .chain(detectors);
    let mut trees = HashMap::new();
    for key in keys.filter_map(|k| NodeKey::parse(k).ok()) {
        if let Some(tree) = layout.effective_config_tree(&key) {
            trees.insert(key, tree);
        }
    }
    trees
}
