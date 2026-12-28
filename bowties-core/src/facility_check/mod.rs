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
use std::collections::{BTreeSet, HashMap, HashSet};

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
    NodeSlotFacts, SignalWiring,
};
use crate::signaling::lamp_set::{LampPins, SignalLamp};
use crate::signaling::signal_lamps::signal_lamps;
use crate::signaling::detection::block_occupancy_events;
use crate::signaling::emit::{emit_block_signals, BlockSignalsEmitInput, NextSignalEmit, SignalEmit};
use crate::signaling::slots::node_slot_facts;
use crate::signaling::{
    derive_line_signals, signal_blocks, BlockSignalsRequest, LayoutSignalFacts, NextSignal, SavedSignalBoard, SavedSignalIdentity, SignalPreview,
};

/// Why a saved facility's expectations could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CannotCheckReason {
    /// The record is not whole: a signal without resources, a Track Circuit missing, no record.
    RecordInconsistent,
    /// A signal has no `signalLccOutputs` binding.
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
        .map(saved_signal_identities)
        .unwrap_or_default()
}

fn saved_signal_identities(record: &BlockSignalsRecord) -> Vec<SavedSignalIdentity> {
    let groups: Vec<Vec<&String>> = signal_blocks(&record.blocks)
        .into_iter()
        .map(|group| group.into_iter().map(|i| &record.blocks[i].block_id).collect())
        .collect();
    record
        .signals
        .iter()
        .map(|s| SavedSignalIdentity {
            signal_id: s.signal_id.clone(),
            protected_block: s.protected_block.clone(),
            run: s.run.clone(),
            name: s.name.clone(),
            signal_block: groups
                .iter()
                .find(|group| group.contains(&&s.protected_block))
                .map(|group| group.iter().copied().cloned().collect())
                .unwrap_or_default(),
        })
        .collect()
}

/// The Line a saved record describes, as signal derivation takes it.
fn saved_line_request(facility: &Facility, record: &BlockSignalsRecord) -> BlockSignalsRequest {
    BlockSignalsRequest {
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
    }
}

/// The signal of the Line that `signal` reads, when one follows it.
fn next_signal_of<'a>(signal: &SignalPreview, signals: &'a [SignalPreview]) -> Option<&'a SignalPreview> {
    match &signal.next {
        NextSignal::Signal { signal_id } => signals.iter().find(|s| &s.signal_id == signal_id),
        _ => None,
    }
}

/// The saved signals of a facility that another signal follows.
pub(crate) fn followed_signal_ids(facility: &Facility, record: &BlockSignalsRecord) -> HashSet<String> {
    let layout = LayoutSignalFacts { saved_signals: saved_signal_identities(record), ..Default::default() };
    let signals = derive_line_signals(&saved_line_request(facility, record), &layout);
    signals
        .iter()
        .filter(|signal| next_signal_of(signal, &signals).is_some())
        .map(|signal| signal.signal_id.clone())
        .collect()
}

/// Each saved signal's mast and lamp pins, as [`signal_lamps`] reads them. A
/// signal whose board tree is not loaded is left out.
pub fn saved_signal_boards_from_layout(layout: &LayoutState, facility_id: &str) -> Vec<SavedSignalBoard> {
    saved_signals_from_layout(layout, facility_id)
        .into_iter()
        .filter_map(|signal| {
            let read = signal_lamps(layout, facility_id, &signal.signal_id)?;
            Some(SavedSignalBoard {
                signal_id: signal.signal_id,
                node_key: read.node_key,
                mast: read.mast,
                lamps: read.lamps,
            })
        })
        .collect()
}

/// The one gathering of what signal derivation reads from the effective layout
/// (drafts included) for the facility a request names.
pub fn layout_signal_facts(layout: &LayoutState, facility_id: &str) -> LayoutSignalFacts {
    LayoutSignalFacts {
        saved_signals: saved_signals_from_layout(layout, facility_id),
        signal_boards: saved_signal_boards_from_layout(layout, facility_id),
        block_names: layout
            .effective_channels()
            .channels
            .iter()
            .filter(|c| c.role == ChannelRole::BlockOccupancy)
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect(),
        signal_names_in_use: signal_names_in_use(layout, facility_id),
    }
}

/// Signal names held outside `facility_id`: the saved signals of other
/// facilities and every signal channel that is not one of its own.
fn signal_names_in_use(layout: &LayoutState, facility_id: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut own_channels = HashSet::new();
    for facility in &layout.effective_facilities().facilities {
        let Some(record) = facility.block_signals.as_ref() else {
            continue;
        };
        if facility.facility_id == facility_id {
            own_channels.extend(record.signals.iter().map(|s| s.channel_id.as_str()));
        } else {
            names.extend(record.signals.iter().map(|s| s.name.clone()));
        }
    }
    names.extend(
        layout
            .effective_channels()
            .channels
            .iter()
            .filter(|c| matches!(c.binding, ChannelBinding::SignalLccOutputs { .. }))
            .filter(|c| !own_channels.contains(c.id.as_str()))
            .map(|c| c.name.clone()),
    );
    names
}

/// The pin one lamp of a signal uses on its board: a lamp shows one only when
/// the board settles it on a single pin. Derived from the board, never saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalBoardPin {
    pub lamp: SignalLamp,
    pub pin: Option<u32>,
}

/// The board pins of one saved signal's recorded mast, one entry per lamp of
/// the facility's signal type, in lamp-set order ([`signal_lamps`]).
/// `None` when the board's tree is not loaded.
fn signal_board_pins(layout: &LayoutState, facility_id: &str, signal_id: &str) -> Option<Vec<SignalBoardPin>> {
    let pins = signal_lamps(layout, facility_id, signal_id)?
        .lamps
        .iter()
        .map(|board| SignalBoardPin { lamp: board.lamp, pin: board.settled_pin() })
        .collect();
    Some(pins)
}

/// Board pins of every saved ABS signal, keyed by the signal's channel id, for
/// the channel listing. A signal with no loaded board tree has no entry.
pub fn signal_board_pins_by_channel(layout: &LayoutState) -> HashMap<String, Vec<SignalBoardPin>> {
    layout
        .effective_facilities()
        .facilities
        .iter()
        .filter_map(|f| Some((f, f.block_signals.as_ref()?)))
        .flat_map(|(f, record)| record.signals.iter().map(move |signal| (f, signal)))
        .filter_map(|(f, signal)| {
            let pins = signal_board_pins(layout, &f.facility_id, &signal.signal_id)?;
            Some((signal.channel_id.clone(), pins))
        })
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
    pub pins: LampPins,
}

/// The one mapping from a saved Automatic Block Signals record and its channel
/// bindings to compile input: the Line (the saved signals themselves are
/// [`layout_signal_facts`]) and the wiring of each signal whose channel is
/// bound to `signalLccOutputs`. The board owns the pins: each lamp's pin is
/// read from the effective tree of the signal's recorded mast
/// ([`signal_lamps`]), settled on one pin or none. A signal with no such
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
    let line = saved_line_request(facility, record);
    let channels = &layout.effective_channels().channels;
    let wiring = record
        .signals
        .iter()
        .filter_map(|signal| {
            let channel = channels.iter().find(|c| c.id == signal.channel_id)?;
            match &channel.binding {
                ChannelBinding::SignalLccOutputs { node_key, .. } => {
                    let board = signal_board_pins(layout, facility_id, &signal.signal_id).unwrap_or_default();
                    let pins = board.into_iter().filter_map(|b| Some((b.lamp, b.pin?))).collect();
                    Some(SavedSignalWiring {
                        signal_id: signal.signal_id.clone(),
                        node_key: node_key.clone(),
                        pins,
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
fn lamp_is_mixed(layout: &LayoutState, facility_id: &str, signal_id: &str, lamp: SignalLamp) -> bool {
    signal_lamps(layout, facility_id, signal_id)
        .is_some_and(|read| read.lamps.iter().any(|l| l.lamp == lamp && l.pins.len() > 1))
}

fn same_node(a: &str, b: &str) -> bool {
    canonical_node_key(a) == canonical_node_key(b)
}

fn compile_block_signals_record(
    layout: &LayoutState,
    facility: &Facility,
    record: &BlockSignalsRecord,
) -> Result<(Vec<NodeConfigEdit>, Vec<(String, String)>), Unchecked> {
    let (line, wiring) = saved_block_signals_input(layout, &facility.facility_id)?;
    let signals = derive_line_signals(&line, &layout_signal_facts(layout, &facility.facility_id));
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
    let lamps = record.settings.signal_type.lamp_set();
    let wiring_of = |signal: &SignalPreview| -> Result<SignalWiring, Unchecked> {
        let Some(saved) = wiring.iter().find(|w| w.signal_id == signal.signal_id) else {
            return Err(Unchecked {
                reason: CannotCheckReason::SignalWiringMissing,
                detail: format!("No Signal LCC outputs are bound to {}.", signal.name),
                part: None,
            });
        };
        match lamps.lamps().iter().copied().find(|lamp| !saved.pins.contains_key(lamp)) {
            None => Ok(SignalWiring {
                signal_id: saved.signal_id.clone(),
                node_key: saved.node_key.clone(),
                pins: saved.pins.clone(),
            }),
            Some(lamp) => {
                let reason = if lamp_is_mixed(layout, &facility.facility_id, &signal.signal_id, lamp) {
                    CannotCheckReason::SignalLampMixed
                } else {
                    CannotCheckReason::SignalWiringMissing
                };
                Err(Unchecked {
                    reason,
                    detail: format!(
                        "A lamp of {} is not on a single output pin of its board.",
                        signal.name
                    ),
                    part: Some(UncheckedPart { part_id: signal.signal_id.clone(), lamp }),
                })
            }
        }
    };

    let mut emit = BlockSignalsEmitInput { lamps, signals: Vec::new() };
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
        let next_signal = next_signal_of(signal, &signals);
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
        node_read.extend(mast_lamp_selection_paths(resources.mast, lamps).into_iter().map(|path| (wired.node_key.clone(), path)));
        emit.signals.push(SignalEmit {
            signal_id: signal.signal_id.clone(),
            name: signal.name.clone(),
            node_key: wired.node_key.clone(),
            pins: wired.pins.clone(),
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
