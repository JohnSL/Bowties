//! Fixtures shared by the integration tests that open a layout with a Signal-LCC
//! and a block detector.

use bowties_core::layout::channels::{ChannelBinding, ChannelOwnership, ChannelRole, InformationChannel};
use bowties_core::node_tree::{
    build_node_config_tree, ConfigNode, ConfigValue, ConnectorProfile, ConnectorSlot, GroupNode, LeafNode,
    LeafType, NodeConfigTree, SegmentNode,
};
use bowties_core::signaling::compiler::mast_link_address_path;
use bowties_core::signaling::slots::LeafPathIndex;
use lcc_rs::cdi::parser::parse_cdi;
use lcc_rs::cdi::EventRole;

const CDI: &str = include_str!("../../../docs/ref/RR-CirKits_Inc__Signal-LCC_rev-C7c.cdi.xml");
pub const DETECTOR: &str = "05010101FF01";

fn set_leaf_int(nodes: &mut [ConfigNode], at: (u8, u32), value: i64) {
    for node in nodes {
        match node {
            ConfigNode::Leaf(l) if (l.space, l.address) == at => l.value = Some(ConfigValue::Int { value }),
            ConfigNode::Leaf(_) => {}
            ConfigNode::Group(g) => set_leaf_int(&mut g.children, at, value),
        }
    }
}

fn set_leaf_event(nodes: &mut [ConfigNode], at: (u8, u32), bytes: [u8; 8]) {
    for node in nodes {
        match node {
            ConfigNode::Leaf(l) if (l.space, l.address) == at => {
                l.value = Some(ConfigValue::EventId { bytes, hex: String::new() });
            }
            ConfigNode::Leaf(_) => {}
            ConfigNode::Group(g) => set_leaf_event(&mut g.children, at, bytes),
        }
    }
}

fn zero_ints(nodes: &mut [ConfigNode]) {
    for node in nodes {
        match node {
            ConfigNode::Leaf(l) if l.element_type == LeafType::Int => l.value = Some(ConfigValue::Int { value: 0 }),
            ConfigNode::Leaf(_) => {}
            ConfigNode::Group(g) => zero_ints(&mut g.children),
        }
    }
}

pub fn location(tree: &NodeConfigTree, path: &str) -> (u8, u32) {
    LeafPathIndex::new(tree).leaf(path).map(|l| (l.space, l.address)).expect(path)
}

pub fn set_int(tree: &mut NodeConfigTree, path: &str, value: i64) {
    let at = location(tree, path);
    for seg in &mut tree.segments {
        set_leaf_int(&mut seg.children, at, value);
    }
}

fn set_event(tree: &mut NodeConfigTree, path: &str, bytes: [u8; 8]) {
    let at = location(tree, path);
    for seg in &mut tree.segments {
        set_leaf_event(&mut seg.children, at, bytes);
    }
}

/// A Signal-LCC with every mast unused, set-aspect events on masts 1 and 2 and a
/// Link Address on each of them.
pub fn bare_board_tree() -> NodeConfigTree {
    let mut tree = build_node_config_tree("05.01.01.01.07.00", &parse_cdi(CDI).expect("CDI parses"));
    for seg in &mut tree.segments {
        zero_ints(&mut seg.children);
    }
    for mast in 1..=2u8 {
        for rule in 1..=3u8 {
            set_event(
                &mut tree,
                &format!("Rule to Aspect/Mast[{mast}]/Rule[{rule}]/set aspect"),
                [2, 0, 0, 0, 0, 0, mast, rule],
            );
        }
        set_event(&mut tree, &mast_link_address_path(u32::from(mast)), [3, 0, 0, 0, 0, 0, mast, 0]);
    }
    tree
}

fn event_leaf(name: &str, path: Vec<String>, hex: &str) -> ConfigNode {
    ConfigNode::Leaf(LeafNode {
        name: name.to_string(),
        description: None,
        element_type: LeafType::EventId,
        address: 0,
        size: 8,
        space: 253,
        path,
        value: Some(ConfigValue::EventId { bytes: [0; 8], hex: hex.to_string() }),
        event_role: Some(EventRole::Producer),
        constraints: None,
        button_text: None,
        dialog_text: None,
        action_value: 0,
        hint_slider: None,
        hint_radio: false,
        read_only: false,
        excluded_from_layout: false,
    })
}

/// A detector node with two block inputs: input N's events are 05.01.01.01.01.00.NN.01 (occupied) and .02 (clear).
pub fn detector_tree() -> NodeConfigTree {
    let line_path = |n: u32| vec!["seg:0".to_string(), format!("elem:0#{n}")];
    let line = |n: u32| {
        let mut occupied = line_path(n);
        occupied.push("elem:0".into());
        let mut clear = line_path(n);
        clear.push("elem:1".into());
        ConfigNode::Group(GroupNode {
            name: "Line".to_string(),
            has_name: true,
            description: None,
            instance: n,
            instance_label: format!("Line {n}"),
            replication_of: "Line".to_string(),
            replication_count: 2,
            path: line_path(n),
            children: vec![
                event_leaf("Occupied", occupied, &format!("050101010100{n:02X}01")),
                event_leaf("Clear", clear, &format!("050101010100{n:02X}02")),
            ],
            display_name: None,
            hideable: false,
            hidden_by_default: false,
            read_only: false,
        })
    };
    NodeConfigTree {
        node_id: "05.01.01.01.FF.01".to_string(),
        identity: None,
        connector_profile: Some(ConnectorProfile {
            node_id: "05.01.01.01.FF.01".to_string(),
            carrier_key: "test::detector".to_string(),
            slots: vec![ConnectorSlot {
                slot_id: "detector".to_string(),
                label: "Detector".to_string(),
                order: 0,
                allow_none_installed: true,
                supported_daughterboard_ids: vec![],
                affected_paths: vec![],
                resolved_affected_paths: vec![line_path(1), line_path(2)],
                base_behavior_when_empty: None,
                supported_daughterboard_constraints: vec![],
            }],
            supported_daughterboards: vec![],
        }),
        connector_profile_warning: None,
        unknown_variants: vec![],
        profile_applied: true,
        segments: vec![SegmentNode {
            name: "Inputs".to_string(),
            description: None,
            origin: 0,
            space: 253,
            children: vec![line(1), line(2)],
        }],
    }
}

pub fn block_channel(id: &str, input: u32) -> InformationChannel {
    InformationChannel {
        id: id.to_string(),
        name: format!("Block {input}"),
        role: ChannelRole::BlockOccupancy,
        style: "bod-block-detector-input".to_string(),
        ownership: ChannelOwnership::HardwareOwned,
        binding: ChannelBinding::ConnectorInput {
            node_key: DETECTOR.to_string(),
            connector: "detector".to_string(),
            input,
        },
    }
}
