//! The one reader of a saved signal's lamp pins: the facility's effective
//! record gives the signal's mast and lamp set, and the effective
//! configuration gives the board's pins. No function here takes a tree and a
//! lamp set from a caller, so a lamp set can't be paired with another layer's
//! board.

use super::compiler::{appearance_lamp_path, MAST_RECIPE};
use super::lamp_set::{LampSet, SignalLamp};
use super::outputs::LampPin;
use super::slots::LeafPathIndex;
use super::SignalLampRecord;
use crate::layout::state::LayoutState;
use crate::node_key::NodeKey;
use crate::node_tree::{ConfigValue, NodeConfigTree};

/// One saved signal as its board holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalLamps {
    /// The node key of the signal's recorded mast, as the record writes it.
    pub node_key: String,
    pub mast: u32,
    /// One record per lamp of the set, in lamp-set order.
    pub lamps: Vec<SignalLampRecord>,
}

impl SignalLamps {
    /// Which lamp uses `pin` on the board: the first in lamp-set order when
    /// several do.
    pub fn lamp_on_pin(&self, pin: u32) -> Option<SignalLamp> {
        self.lamps.iter().find(|lamp| lamp.pins.iter().any(|p| p.pin == pin)).map(|lamp| lamp.lamp)
    }
}

/// The lamps of signal `signal_id` of facility `facility_id`. `None` when the
/// layout has no such saved signal or its board's tree is not loaded.
pub fn signal_lamps(layout: &LayoutState, facility_id: &str, signal_id: &str) -> Option<SignalLamps> {
    let record = layout
        .effective_facilities()
        .facilities
        .iter()
        .find(|f| f.facility_id == facility_id)?
        .block_signals
        .as_ref()?;
    let resources = &record.signals.iter().find(|s| s.signal_id == signal_id)?.resources;
    let tree = layout.effective_config_tree(&NodeKey::parse(&resources.node_key).ok()?)?;
    let lamp_set = record.settings.signal_type.lamp_set();
    Some(SignalLamps {
        node_key: resources.node_key.clone(),
        mast: resources.mast,
        lamps: board_lamps(&tree, resources.mast, lamp_set),
    })
}

/// The board pins of each lamp of mast `mast`, in lamp-set order, read from its
/// rules through the tables the emit stage writes from ([`MAST_RECIPE`] and
/// [`LampSet`]): slot `n` of rule `r` holds the `n`th lamp lit for that rule's
/// aspect. A zero or unreadable selection is no pin.
fn board_lamps(tree: &NodeConfigTree, mast: u32, lamp_set: LampSet) -> Vec<SignalLampRecord> {
    let index = LeafPathIndex::new(tree);
    let mut lamps: Vec<SignalLampRecord> = lamp_set
        .lamps()
        .iter()
        .map(|&lamp| SignalLampRecord { lamp, pins: Vec::new() })
        .collect();
    for (rule, recipe) in MAST_RECIPE.iter().enumerate() {
        for (slot, lamp) in lamp_set.lit(recipe.aspect).iter().enumerate() {
            let path = appearance_lamp_path(mast, rule as u32 + 1, slot as u32 + 1);
            let pin = match index.leaf(&path).and_then(|leaf| leaf.value.as_ref()) {
                Some(ConfigValue::Int { value }) => u32::try_from(*value).ok().filter(|pin| *pin != 0),
                _ => None,
            };
            let (Some(pin), Some(board)) = (pin, lamps.iter_mut().find(|l| l.lamp == *lamp)) else { continue };
            match board.pins.iter_mut().find(|p| p.pin == pin) {
                Some(existing) => existing.aspects.push(recipe.aspect),
                None => board.pins.push(LampPin { pin, aspects: vec![recipe.aspect] }),
            }
        }
    }
    lamps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node_tree::{build_node_config_tree, ConfigNode, LeafType};
    use crate::signaling::compiler::SignalAspect;
    use lcc_rs::cdi::parser::parse_cdi;

    const CDI: &str = include_str!("../../../docs/ref/RR-CirKits_Inc__Signal-LCC_rev-C7c.cdi.xml");

    fn zero_ints(nodes: &mut [ConfigNode]) {
        for node in nodes {
            match node {
                ConfigNode::Leaf(l) if l.element_type == LeafType::Int => {
                    l.value = Some(ConfigValue::Int { value: 0 });
                }
                ConfigNode::Leaf(_) => {}
                ConfigNode::Group(g) => zero_ints(&mut g.children),
            }
        }
    }

    fn tree() -> NodeConfigTree {
        let mut tree = build_node_config_tree("050101010700", &parse_cdi(CDI).expect("CDI parses"));
        for seg in &mut tree.segments {
            zero_ints(&mut seg.children);
        }
        tree
    }

    fn set_lamp(tree: &mut NodeConfigTree, rule: u32, slot: u32, pin: i64) {
        let path = appearance_lamp_path(1, rule, slot);
        let at = LeafPathIndex::new(tree).leaf(&path).map(|l| (l.space, l.address)).expect("slot");
        crate::node_tree::update_leaf_value(tree, at.0, at.1, ConfigValue::Int { value: pin });
    }

    fn pins_of(tree: &NodeConfigTree, lamp: SignalLamp) -> Vec<(u32, Vec<SignalAspect>)> {
        board_lamps(tree, 1, LampSet::TwoLed)
            .into_iter()
            .find(|l| l.lamp == lamp)
            .expect("lamp present")
            .pins
            .into_iter()
            .map(|p| (p.pin, p.aspects))
            .collect()
    }

    #[test]
    fn a_lamp_on_one_board_pin_is_settled_across_its_aspects() {
        let mut tree = tree();
        set_lamp(&mut tree, 1, 1, 10); // Stop: red
        set_lamp(&mut tree, 2, 1, 10); // Approach: red
        set_lamp(&mut tree, 2, 2, 4); // Approach: green
        assert_eq!(pins_of(&tree, SignalLamp::Stop), vec![(10, vec![SignalAspect::Stop, SignalAspect::Approach])]);
        assert_eq!(pins_of(&tree, SignalLamp::Clear), vec![(4, vec![SignalAspect::Approach])]);
    }

    #[test]
    fn a_lamp_on_different_pins_per_aspect_is_mixed() {
        let mut tree = tree();
        set_lamp(&mut tree, 1, 1, 8); // Stop: red
        set_lamp(&mut tree, 2, 1, 10); // Approach: red
        assert_eq!(
            pins_of(&tree, SignalLamp::Stop),
            vec![(8, vec![SignalAspect::Stop]), (10, vec![SignalAspect::Approach])]
        );
    }

    #[test]
    fn a_lamp_with_no_pin_on_the_board_is_unset() {
        assert!(pins_of(&tree(), SignalLamp::Stop).is_empty());
        assert!(pins_of(&tree(), SignalLamp::Clear).is_empty());
    }
}
