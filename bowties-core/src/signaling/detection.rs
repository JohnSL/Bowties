//! Block-occupancy detection events resolved from node configuration trees.
//!
//! Pure over core types: the caller supplies the channel and a lookup from node
//! key to the configuration tree it wants read (the app's proposal facts, or
//! the effective trees of a saved layout). One owner for both the proposal and
//! the saved-facility compile.

use std::collections::HashMap;

use super::compiler::BlockOccupancyEvents;
use crate::layout::channels::{ChannelBinding, ChannelRole, InformationChannel};
use crate::node_key::NodeKey;
use crate::node_tree::{parse_event_id_hex, NodeConfigTree};

/// The occupied/clear events of a detection channel, keyed by state name; empty
/// when the channel is not a connector input, its style has no mapping, or its
/// node has no tree.
pub fn resolved_detection_events<'a>(
    channel: &InformationChannel,
    tree_of: impl Fn(&NodeKey) -> Option<&'a NodeConfigTree>,
) -> HashMap<String, String> {
    let ChannelBinding::ConnectorInput { node_key, connector, input } = &channel.binding else {
        return HashMap::new();
    };
    let Ok(node_key) = NodeKey::parse(node_key) else {
        return HashMap::new();
    };
    let Some(tree) = tree_of(&node_key) else {
        return HashMap::new();
    };
    let Some(mapping) = detection_event_mapping(&channel.style) else {
        return HashMap::new();
    };
    crate::channel_events::resolve_channel_event_ids(tree, connector, *input, &mapping)
}

fn detection_event_mapping(style: &str) -> Option<HashMap<String, u32>> {
    match style {
        "bod-block-detector-input" => {
            Some(HashMap::from([("occupied".to_string(), 0), ("clear".to_string(), 1)]))
        }
        _ => None,
    }
}

/// A block's occupied/clear events; each is `None` when the block has no
/// occupancy channel or the event is unknown.
pub fn block_occupancy_events<'a>(
    channels: &[InformationChannel],
    block_id: &str,
    tree_of: impl Fn(&NodeKey) -> Option<&'a NodeConfigTree>,
) -> BlockOccupancyEvents {
    let events = channels
        .iter()
        .find(|c| c.id == block_id && c.role == ChannelRole::BlockOccupancy)
        .map(|channel| resolved_detection_events(channel, tree_of))
        .unwrap_or_default();
    let event = |state: &str| events.get(state).and_then(|hex| parse_event_id_hex(hex));
    BlockOccupancyEvents { block_id: block_id.to_string(), occupied: event("occupied"), clear: event("clear") }
}
