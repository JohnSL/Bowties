//! Saved Panel facility: the mapping from a panel record and its bindings to
//! the values its lamps write (spec 022 S8, D2/D4).
//!
//! [`saved_panel_input`] is the one owner of "panel record + effective channels
//! -> the entries the Panel editor shows". [`compile_saved_panel`] runs the pure
//! emit stage over those entries. It keeps each lamp on the row its channel is
//! bound to, so it allocates nothing, and it checks no pin owner, so an outside
//! Direct Lamp row, a repeated pin or a drifted pin cannot empty the other
//! expectations. The row's Lamp Selection is the pin (ADR-0013): it is read
//! from the effective tree and declared in `node_read`, never an expectation
//! of its own. A pin that cannot be read (no tree, or 0 = unused) gives no
//! Lamp Selection edit; the lamp's On, Off and Description edits stand.

use std::borrow::Cow;
use std::collections::HashMap;

use super::{
    same_node, unchecked, CannotCheckReason, SavedFacilityCompile, Unchecked,
};
use crate::layout::channels::{ChannelBinding, ChannelRole};
use crate::layout::facilities::{Facility, LitWhen};
use crate::layout::state::LayoutState;
use crate::node_key::NodeKey;
use crate::node_tree::{ConfigValue, NodeConfigTree};
use crate::panel::emit::{emit_panel, LampEmit, PanelEmitInput};
use crate::signaling::compiler::{direct_lamp_path, usable};
use crate::signaling::detection::block_occupancy_events;
use crate::panel::compiler::{classify_pin_claim, PinClaim};
use crate::signaling::outputs::{output_claimants, owning_facility};
use crate::signaling::slots::LeafPathIndex;
use crate::signaling::{OutputFacility, SignalOutputOwner};

/// The lamp a panel entry's channel is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPanelLamp {
    pub channel_id: String,
    /// The lamp channel's name, which is the row's Lamp Description.
    pub name: String,
    pub node_key: String,
    /// 1-based Direct Lamp row.
    pub row: u32,
    /// The row's Lamp Selection as `pin_of` resolved it; `None` when unset or unreadable.
    pub pin: Option<u32>,
}

/// One entry of a saved panel, in panel order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPanelEntry {
    pub entry_id: String,
    pub block_id: String,
    /// The block-occupancy channel's name; empty when the channel is gone.
    pub block_name: String,
    pub lit_when: Option<LitWhen>,
    /// The entry's lamp channel, bound or not. `None` is the structural "needs a lamp".
    pub lamp_channel_id: Option<String>,
    /// `Some` only when that channel exists and is bound to a lamp row.
    pub lamp: Option<SavedPanelLamp>,
}

/// The one mapping from a saved Panel record and its channel bindings to the
/// entries the editor shows and the compile reads. Lenient, like the Automatic
/// Block Signals mapping: an unbound lamp is `lamp: None`, and the compile
/// reports it. `pin_of(node_key, row)` resolves a row's current Lamp Selection.
pub fn saved_panel_input(
    layout: &LayoutState,
    facility_id: &str,
    pin_of: impl Fn(&str, u32) -> Option<u32>,
) -> Result<Vec<SavedPanelEntry>, Unchecked> {
    let Some(facility) = layout.effective_facilities().facilities.iter().find(|f| f.facility_id == facility_id)
    else {
        return unchecked(CannotCheckReason::RecordInconsistent, format!("No facility '{facility_id}' is saved."));
    };
    let Some(record) = facility.panel.as_ref().filter(|_| facility.template_id == "panel") else {
        return unchecked(CannotCheckReason::RecordInconsistent, format!("'{}' has no Panel record.", facility.name));
    };
    let channels = &layout.effective_channels().channels;
    Ok(record
        .entries
        .iter()
        .map(|entry| {
            let lamp = entry
                .lamp_channel_id
                .as_ref()
                .and_then(|id| channels.iter().find(|c| &c.id == id))
                .and_then(|channel| match &channel.binding {
                    ChannelBinding::LampRow { node_key, row_ordinal } => Some(SavedPanelLamp {
                        channel_id: channel.id.clone(),
                        name: channel.name.clone(),
                        node_key: node_key.clone(),
                        row: *row_ordinal,
                        pin: pin_of(node_key, *row_ordinal),
                    }),
                    _ => None,
                });
            SavedPanelEntry {
                entry_id: entry.entry_id.clone(),
                block_id: entry.block_id.clone(),
                block_name: channels.iter().find(|c| c.id == entry.block_id).map(|c| c.name.clone()).unwrap_or_default(),
                lit_when: entry.lit_when,
                lamp_channel_id: entry.lamp_channel_id.clone(),
                lamp,
            }
        })
        .collect())
}

/// The nodes a Panel's saved inputs name: the boards its lamp channels are bound to.
pub(super) fn panel_node_keys(layout: &LayoutState, facility: &Facility) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for (node_key, _) in crate::panel::panel_lamp_rows(facility, layout.effective_channels()) {
        if !keys.iter().any(|k| same_node(k, &node_key)) {
            keys.push(node_key);
        }
    }
    keys
}

/// The effective Lamp Selection of a row: its positive value, else `None`.
/// A Direct Lamp row's pin: its Lamp Selection, `None` when unset (0) or unreadable.
/// The one reader, shared by the saved compile and the editor seed.
pub fn lamp_selection(tree: &NodeConfigTree, row: u32) -> Option<u32> {
    let path = format!("{}/Lamp Selection", direct_lamp_path(row));
    match LeafPathIndex::new(tree).leaf(&path)?.value.as_ref()? {
        ConfigValue::Int { value } => u32::try_from(*value).ok().filter(|pin| *pin > 0),
        _ => None,
    }
}

/// Compile a saved Panel from its saved inputs alone: `(edits, node_read)`.
pub(super) fn compile_saved_panel(
    layout: &LayoutState,
    facility: &Facility,
) -> Result<(Vec<crate::signaling::compiler::NodeConfigEdit>, Vec<(String, String)>), Unchecked> {
    let record = facility.panel.as_ref().expect("caller matched a Panel record");
    let channels = &layout.effective_channels().channels;
    let tree_for = |key: &str| -> Option<Cow<'_, NodeConfigTree>> {
        layout.effective_config_tree(&NodeKey::parse(key).ok()?)
    };
    let pin_of = |node_key: &str, row: u32| tree_for(node_key).and_then(|tree| lamp_selection(&tree, row));
    let entries = saved_panel_input(layout, &facility.facility_id, pin_of)?;

    // Detector trees for the blocks' events; each is a declared input.
    let mut trees: HashMap<NodeKey, Cow<'_, NodeConfigTree>> = HashMap::new();
    for entry in &entries {
        if let Some(ChannelBinding::ConnectorInput { node_key, .. }) =
            channels.iter().find(|c| c.id == entry.block_id).map(|c| &c.binding)
        {
            if let Some((key, tree)) = NodeKey::parse(node_key).ok().and_then(|k| Some((k.clone(), tree_for(node_key)?))) {
                trees.insert(key, tree);
            }
        }
    }
    let tree_of = |key: &NodeKey| trees.get(key).map(|tree| &**tree);

    let mut emit = PanelEmitInput::default();
    for entry in &entries {
        if entry.lamp_channel_id.is_none() {
            continue;
        }
        let Some(lamp) = &entry.lamp else {
            return unchecked(
                CannotCheckReason::RecordInconsistent,
                format!("The lamp of the entry for '{}' is not bound to a Direct Lamp row.", entry.block_name),
            );
        };
        if !channels.iter().any(|c| c.id == entry.block_id && c.role == ChannelRole::BlockOccupancy) {
            return unchecked(
                CannotCheckReason::BlockChannelMissing,
                format!("The block '{}' has no occupancy channel.", entry.block_id),
            );
        }
        let events = block_occupancy_events(channels, &entry.block_id, tree_of);
        let (Some(occupied), Some(clear)) = (usable(events.occupied), usable(events.clear)) else {
            return unchecked(
                CannotCheckReason::OccupancyEventsMissing,
                format!("The block '{}' has no occupied and clear event IDs.", entry.block_name),
            );
        };
        let (on, off) = match entry.lit_when.unwrap_or(record.lit_when) {
            LitWhen::Occupied => (occupied, clear),
            LitWhen::Clear => (clear, occupied),
        };
        emit.lamps.push(LampEmit {
            entry_id: entry.entry_id.clone(),
            node_key: lamp.node_key.clone(),
            row: lamp.row,
            pin: lamp.pin,
            on,
            off,
            name: lamp.name.clone(),
        });
    }
    let out = emit_panel(&emit);
    Ok((out.edits, out.node_read))
}

/// The compile outcome for a saved Panel facility.
pub(super) fn compile_panel_facility(layout: &LayoutState, facility: &Facility) -> SavedFacilityCompile {
    match compile_saved_panel(layout, facility) {
        Ok((edits, node_read)) => SavedFacilityCompile::Produced {
            facility_id: facility.facility_id.clone(),
            name: facility.name.clone(),
            edits,
            node_read,
        },
        Err(Unchecked { reason, detail }) => SavedFacilityCompile::CannotCheck {
            facility_id: facility.facility_id.clone(),
            name: facility.name.clone(),
            node_keys: panel_node_keys(layout, facility),
            reason,
            detail,
        },
    }
}

/// Who else holds a panel lamp's pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinClashOwner {
    /// A mast, or a Direct Lamp row or mast of another facility; `facility` names it when Bowties owns it.
    Elsewhere { owner: SignalOutputOwner, facility: Option<OutputFacility> },
    /// Another lamp row of the same panel.
    SamePanel { row: u32 },
    /// A Direct Lamp row configured outside Bowties.
    OutsideRow { row: u32 },
}

/// A panel lamp whose pin another owner also selects on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinClash {
    pub facility_id: String,
    pub entry_id: String,
    pub node_key: String,
    pub pin: u32,
    pub owner: PinClashOwner,
}

/// Every panel lamp whose pin, as the effective tree reads now, another owner
/// also selects. Informational: the pin is read from the node, so a clash adds
/// no expectation and hides none. A lamp with no readable pin or no tree has
/// none. The owner rule is the proposal compile's [`classify_pin_claim`].
pub fn panel_pin_clashes(layout: &LayoutState) -> Vec<PinClash> {
    let facilities = layout.effective_facilities();
    let channels = layout.effective_channels();
    let mut clashes = Vec::new();
    for facility in facilities.facilities.iter().filter(|f| f.template_id == "panel" && f.panel.is_some()) {
        let tree_for = |key: &str| layout.effective_config_tree(&NodeKey::parse(key).ok()?);
        let pin_of = |node_key: &str, row: u32| tree_for(node_key).and_then(|tree| lamp_selection(&tree, row));
        let Ok(entries) = saved_panel_input(layout, &facility.facility_id, pin_of) else { continue };
        for (entry, lamp, pin) in entries.iter().filter_map(|e| {
            let lamp = e.lamp.as_ref()?;
            Some((e, lamp, lamp.pin?))
        }) {
            let Some(tree) = tree_for(&lamp.node_key) else { continue };
            let Ok(board) = NodeKey::parse(&lamp.node_key) else { continue };
            for &owner in output_claimants(&tree).on_output(pin) {
                let attributed = owning_facility(owner, &board, facilities, channels)
                    .map(|f| OutputFacility { facility_id: f.facility_id.clone(), name: f.name.clone() });
                let claim = classify_pin_claim(owner, attributed.as_ref(), Some(lamp.row), &facility.facility_id);
                let clash_owner = match (claim, owner) {
                    (PinClaim::Own, _) => continue,
                    (PinClaim::SamePanelOtherRow, SignalOutputOwner::DirectLamp(row)) => PinClashOwner::SamePanel { row },
                    (PinClaim::OutsideRow, SignalOutputOwner::DirectLamp(row)) => PinClashOwner::OutsideRow { row },
                    // A same-panel or outside claim is always a Direct Lamp row; a mast is another owner's.
                    _ => PinClashOwner::Elsewhere { owner, facility: attributed },
                };
                clashes.push(PinClash {
                    facility_id: facility.facility_id.clone(),
                    entry_id: entry.entry_id.clone(),
                    node_key: lamp.node_key.clone(),
                    pin,
                    owner: clash_owner,
                });
            }
        }
    }
    clashes
}
