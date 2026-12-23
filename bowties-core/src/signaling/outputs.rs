//! Signal-LCC physical output ownership, read from the effective
//! configuration. Pure over [`NodeConfigTree`]; no I/O.
//!
//! Two owners are documented for Signal-LCC outputs: Direct Lamp Control rows
//! and active Rule-to-Aspect masts. A mast is ONE owner of every lamp it uses
//! across all of its rules (a mast normally reuses a lamp, e.g. red in Stop
//! and Approach), so the same mast selecting an output twice is not a
//! conflict. The number of replicated Direct Lamp rows is the authoritative
//! output capacity.


use super::compiler::{appearance_lamp_path, SignalAspect, SignalLamp, MAST_RECIPE};
use super::slots::LeafPathIndex;
use super::{OutputClaim, OutputFacility, PinClaimant, SignalHardwareHost, SignalOutput, SignalOutputOwner};
use crate::layout::channels::ChannelsDocument;
use crate::layout::facilities::{FacilitiesDocument, Facility};
use crate::panel::{panel_lamp_rows, panel_saved_rows};
use crate::node_key::NodeKey;
use crate::node_tree::{
    replication_instances, ConfigNode, ConfigValue, NodeConfigTree,
};

/// Every owner that selects each physical output, read leniently from the
/// configuration. A pin selected by two owners lists both, so a caller can
/// name a clash that [`signal_outputs_from_configuration`] reports as an error.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputClaimants {
    /// Replicated Direct Lamp rows: the board's output capacity.
    pub output_count: u32,
    /// Owners per output ordinal, in reading order; an owner is listed once
    /// per output (a mast reusing a lamp across rules counts once).
    by_output: std::collections::BTreeMap<u32, Vec<SignalOutputOwner>>,
    /// What could not be read or does not add up, in reading order. The first
    /// is the error the strict interpretation returns.
    problems: Vec<Problem>,
}

/// One thing that does not add up. A clash (two owners on one output) leaves
/// the board readable; a structural problem does not.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Problem {
    text: String,
    clash: bool,
}

impl OutputClaimants {
    /// The owners selecting `ordinal`, in reading order.
    pub fn on_output(&self, ordinal: u32) -> &[SignalOutputOwner] {
        self.by_output.get(&ordinal).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The first problem that makes the board unreadable (anything but a
    /// clash), in reading order.
    pub fn structural_problem(&self) -> Option<&str> {
        self.problems.iter().find(|p| !p.clash).map(|p| p.text.as_str())
    }

    /// One [`SignalOutput`] per physical output: the first claimant as owner,
    /// any others as `contested_by`. Facilities are attributed later.
    pub fn outputs(&self) -> Vec<SignalOutput> {
        (1..=self.output_count)
            .map(|ordinal| {
                let mut owners = self.on_output(ordinal).iter().copied();
                SignalOutput {
                    ordinal,
                    label: signal_lcc_output_label(ordinal),
                    owner: owners.next(),
                    facility: None,
                    contested_by: owners.map(|owner| OutputClaim { owner, facility: None }).collect(),
                    pin_claimants: Vec::new(),
                }
            })
            .collect()
    }

    fn problem(&mut self, text: String) {
        self.problems.push(Problem { text, clash: false });
    }

    fn claim(&mut self, selection: i64, owner: SignalOutputOwner) {
        if selection == 0 {
            return;
        }
        let Some(ordinal) = u32::try_from(selection).ok().filter(|o| (1..=self.output_count).contains(o)) else {
            self.problem(format!("{owner} selects invalid output {selection}."));
            return;
        };
        let owners = self.by_output.entry(ordinal).or_default();
        if owners.contains(&owner) {
            return;
        }
        if let Some(previous) = owners.last() {
            let text = format!("Output {ordinal} is claimed by both {previous} and {owner}.");
            self.problems.push(Problem { text, clash: true });
        }
        owners.push(owner);
    }
}

/// Read every output's claimants from the configuration. Pure over the tree.
pub fn output_claimants(tree: &NodeConfigTree) -> OutputClaimants {
    let mut out = OutputClaimants::default();
    let Some(direct_lamp_segment) = tree.segments.iter().find(|segment| segment.name == "Direct Lamp Control")
    else {
        out.problem("Direct Lamp Control configuration is unavailable.".to_string());
        return out;
    };
    let lamps = replication_instances(&direct_lamp_segment.children, "Lamp");
    if lamps.is_empty() {
        out.problem("Direct Lamp Control has no authoritative output rows.".to_string());
        return out;
    }
    out.output_count = lamps.len() as u32;
    for lamp in lamps {
        match required_int_leaf(&lamp.children, "Lamp Selection") {
            Ok(selection) => out.claim(selection, SignalOutputOwner::DirectLamp(lamp.instance)),
            Err(problem) => out.problem(problem),
        }
    }

    let Some(mast_segment) = tree.segments.iter().find(|segment| segment.name == "Rule to Aspect") else {
        out.problem("Rule to Aspect configuration is unavailable.".to_string());
        return out;
    };
    for mast in replication_instances(&mast_segment.children, "Mast") {
        let processing = match required_int_leaf(&mast.children, "Mast Processing") {
            Ok(processing) => processing,
            Err(problem) => {
                out.problem(problem);
                continue;
            }
        };
        if processing == 0 {
            continue;
        }
        if !(1..=2).contains(&processing) {
            out.problem(format!("Mast {} has an unknown Mast Processing value {}.", mast.instance, processing));
            continue;
        }
        for rule in replication_instances(&mast.children, "Rule") {
            for appearance in replication_instances(&rule.children, "Appearance") {
                match required_int_leaf(&appearance.children, "Lamp Selection") {
                    Ok(selection) => out.claim(selection, SignalOutputOwner::Mast(mast.instance)),
                    Err(problem) => out.problem(problem),
                }
            }
        }
    }
    out
}

/// Interpret the configuration into one [`SignalOutput`] per physical output.
/// Strict: the first problem [`output_claimants`] reads is the error.
pub fn signal_outputs_from_configuration(tree: &NodeConfigTree) -> Result<Vec<SignalOutput>, String> {
    let claimants = output_claimants(tree);
    if let Some(problem) = claimants.problems.first() {
        return Err(problem.text.clone());
    }
    Ok(claimants.outputs())
}

/// Name the Bowties facility behind each claimed output (the facility with
/// a signal whose resources hold the output's owning mast, or the panel whose
/// lamp channel is bound to the output's owning Direct Lamp row) and project
/// every claim to its [`PinClaimant`]. Node keys are compared canonically.
/// `tree_of` supplies a board's effective tree for outside Lamp Descriptions.
/// Unclaimed owners stay `None`.
pub fn attribute_output_facilities<'t>(
    hosts: &mut [SignalHardwareHost],
    facilities: &FacilitiesDocument,
    channels: &ChannelsDocument,
    tree_of: impl Fn(&NodeKey) -> Option<&'t NodeConfigTree>,
) {
    for host in hosts {
        let Ok(host_key) = NodeKey::parse(&host.node_key) else { continue };
        let tree = tree_of(&host_key);
        for output in &mut host.outputs {
            let attribute = |owner| {
                owning_facility(owner, &host_key, facilities, channels).map(|facility| OutputFacility {
                    facility_id: facility.facility_id.clone(),
                    name: facility.name.clone(),
                })
            };
            output.facility = output.owner.and_then(attribute);
            for claim in &mut output.contested_by {
                claim.facility = attribute(claim.owner);
            }
            output.pin_claimants = output
                .claimants()
                .into_iter()
                .map(|claim| pin_claimant(claim.owner, claim.facility, output.ordinal, &host_key, facilities, channels, tree))
                .collect();
        }
    }
}

/// Project one claim on pin `pin` of board `node_key` to its [`PinClaimant`]:
/// a mast carries its facility's signal and which lamp the pin is; a Direct
/// Lamp row carries its panel entry, or its Lamp Description when outside Bowties.
pub fn pin_claimant(
    owner: SignalOutputOwner,
    facility: Option<OutputFacility>,
    pin: u32,
    node_key: &NodeKey,
    facilities: &FacilitiesDocument,
    channels: &ChannelsDocument,
    tree: Option<&NodeConfigTree>,
) -> PinClaimant {
    let same_node = |key: &str| NodeKey::parse(key).is_ok_and(|key| &key == node_key);
    match owner {
        SignalOutputOwner::Mast(mast) => {
            let signal = owning_facility(owner, node_key, facilities, channels)
                .and_then(|f| f.block_signals.as_ref())
                .and_then(|record| {
                    record.signals.iter().find(|s| s.resources.mast == mast && same_node(&s.resources.node_key))
                });
            let lamp = tree.and_then(|tree| lamp_on_pin(tree, mast, pin));
            PinClaimant::Mast { mast, facility, part_id: signal.map(|s| s.signal_id.clone()), lamp }
        }
        SignalOutputOwner::DirectLamp(row) => {
            let part_id = owning_facility(owner, node_key, facilities, channels).and_then(|f| {
                panel_saved_rows(f, channels)
                    .into_iter()
                    .find(|a| a.row == row && same_node(&a.node_key))
                    .map(|a| a.entry_id)
            });
            let description = facility.is_none().then(|| outside_lamp_description(tree?, row)).flatten();
            PinClaimant::DirectLamp { row, facility, part_id, description }
        }
    }
}

/// One output pin a mast lamp uses on the board, with the aspects whose rules select it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LampPin {
    pub pin: u32,
    pub aspects: Vec<SignalAspect>,
}

/// The board pins one mast lamp (red or green) uses, read from the mast's rules.
/// One pin is settled, several are mixed, none is unset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LampBoardPins {
    pub lamp: SignalLamp,
    pub pins: Vec<LampPin>,
}

/// Red then green board pins of mast `mast`, read from its rules on `tree`
/// through the same recipe table the emit stage writes ([`MAST_RECIPE`]): slot
/// `n` of rule `r` holds the recipe's `n`th lamp for that aspect. A zero or
/// unreadable selection is no pin.
pub fn mast_lamp_board_pins(tree: &NodeConfigTree, mast: u32) -> Vec<LampBoardPins> {
    let index = LeafPathIndex::new(tree);
    let mut lamps = vec![
        LampBoardPins { lamp: SignalLamp::Red, pins: Vec::new() },
        LampBoardPins { lamp: SignalLamp::Green, pins: Vec::new() },
    ];
    for (rule, recipe) in MAST_RECIPE.iter().enumerate() {
        for (slot, lamp) in recipe.lamps.iter().enumerate() {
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

/// The red and green lamp records of mast `mast`: the pins on the `effective`
/// tree and the settled pin on the `saved` (last Save) tree, when there is one.
pub fn signal_lamp_records(
    effective: &NodeConfigTree,
    saved: Option<&NodeConfigTree>,
    mast: u32,
) -> Vec<super::SignalLampRecord> {
    let saved_lamps = saved.map(|tree| mast_lamp_board_pins(tree, mast));
    mast_lamp_board_pins(effective, mast)
        .into_iter()
        .map(|board| {
            let saved_pin = saved_lamps
                .as_ref()
                .and_then(|lamps| lamps.iter().find(|l| l.lamp == board.lamp))
                .and_then(|l| match l.pins.as_slice() {
                    [only] => Some(only.pin),
                    _ => None,
                });
            super::SignalLampRecord { lamp: board.lamp, pins: board.pins, saved_pin }
        })
        .collect()
}

/// Which lamp of mast `mast` uses `pin` on the board: red when both do.
fn lamp_on_pin(tree: &NodeConfigTree, mast: u32, pin: u32) -> Option<SignalLamp> {
    mast_lamp_board_pins(tree, mast)
        .into_iter()
        .find(|lamp| lamp.pins.iter().any(|p| p.pin == pin))
        .map(|lamp| lamp.lamp)
}

/// The Lamp Description of Direct Lamp row `row`, when set.
fn outside_lamp_description(tree: &NodeConfigTree, row: u32) -> Option<String> {
    LeafPathIndex::new(tree)
        .leaf(&format!("Direct Lamp Control/Lamp[{row}]/Lamp Description"))
        .and_then(|leaf| match &leaf.value {
            Some(ConfigValue::String { value }) if !value.trim().is_empty() => Some(value.clone()),
            _ => None,
        })
}

/// The Bowties facility that holds `owner` on the board `node_key`: the one
/// with a signal whose resources name the mast, or the panel whose lamp channel
/// is bound to the Direct Lamp row. Node keys are compared canonically.
pub fn owning_facility<'a>(
    owner: SignalOutputOwner,
    node_key: &NodeKey,
    facilities: &'a FacilitiesDocument,
    channels: &ChannelsDocument,
) -> Option<&'a Facility> {
    let same_node = |key: &str| NodeKey::parse(key).is_ok_and(|key| &key == node_key);
    match owner {
        SignalOutputOwner::Mast(mast) => facilities.facilities.iter().find(|facility| {
            facility.block_signals.as_ref().is_some_and(|record| {
                record.signals.iter().any(|s| s.resources.mast == mast && same_node(&s.resources.node_key))
            })
        }),
        SignalOutputOwner::DirectLamp(row) => facilities.facilities.iter().find(|facility| {
            panel_lamp_rows(facility, channels).iter().any(|(key, lamp_row)| *lamp_row == row && same_node(key))
        }),
    }
}

fn required_int_leaf(children: &[ConfigNode], name: &str) -> Result<i64, String> {
    find_int_leaf(children, name)
        .unwrap_or_else(|| Err(format!("{name} is missing from the configuration evidence.")))
}

fn find_int_leaf(children: &[ConfigNode], name: &str) -> Option<Result<i64, String>> {
    for child in children {
        match child {
            ConfigNode::Leaf(leaf) if leaf.name == name => {
                return Some(match leaf.value.as_ref() {
                    Some(ConfigValue::Int { value }) => Ok(*value),
                    Some(_) => Err(format!("{name} has a non-integer configuration value.")),
                    None => Err(format!("{name} has no current configuration evidence.")),
                });
            }
            ConfigNode::Group(group) => {
                if let Some(value) = find_int_leaf(&group.children, name) {
                    return Some(value);
                }
            }
            ConfigNode::Leaf(_) => {}
        }
    }
    None
}

fn signal_lcc_output_label(ordinal: u32) -> String {
    const POSITIONS: [&str; 4] = ["G", "Y", "R", "L"];
    let head = ((ordinal - 1) / 4) + 1;
    let position = POSITIONS[((ordinal - 1) % 4) as usize];
    format!("#{} H{}-{}", ordinal, head, position)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node_tree::{build_node_config_tree, LeafType};
    use crate::signaling::slots::LeafPathIndex;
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

    fn set_leaf(nodes: &mut [ConfigNode], space: u8, address: u32, value: i64) {
        for node in nodes {
            match node {
                ConfigNode::Leaf(l) if l.space == space && l.address == address => {
                    l.value = Some(ConfigValue::Int { value });
                }
                ConfigNode::Leaf(_) => {}
                ConfigNode::Group(g) => set_leaf(&mut g.children, space, address, value),
            }
        }
    }

    fn set_int(tree: &mut NodeConfigTree, path: &str, value: i64) {
        let at = LeafPathIndex::new(tree)
            .leaf(path)
            .map(|l| (l.space, l.address))
            .expect(path);
        for seg in &mut tree.segments {
            set_leaf(&mut seg.children, at.0, at.1, value);
        }
    }

    fn tree() -> NodeConfigTree {
        let mut tree = build_node_config_tree("050101010700", &parse_cdi(CDI).expect("CDI parses"));
        for seg in &mut tree.segments {
            zero_ints(&mut seg.children);
        }
        tree
    }

    fn mast_lamp(mast: u32, rule: u32, appearance: u32) -> String {
        format!("Rule to Aspect/Mast[{mast}]/Rule[{rule}]/Appearance[{appearance}]/Lamp Selection")
    }

    fn mast_processing(mast: u32) -> String {
        format!("Rule to Aspect/Mast[{mast}]/Mast Processing")
    }

    fn owner_of(outputs: &[SignalOutput], ordinal: u32) -> Option<String> {
        outputs[(ordinal - 1) as usize].owner.map(|o| o.to_string())
    }

    fn mast_facility_doc(node_key: &str, mast: u32) -> FacilitiesDocument {
        use crate::layout::facilities::{BlockSignalsRecord, Facility, SignalRecord, SignalResources};
        use crate::signaling::{
            EntranceEnd, ExitEnd, FacilitySignalSettings, Movements, TravelDirection,
        };
        let record = BlockSignalsRecord {
            direction: TravelDirection::default(),
            movements: Movements::default(),
            entrance_end: EntranceEnd::default(),
            exit_end: ExitEnd::default(),
            blocks: vec![],
            settings: FacilitySignalSettings::default(),
            signals: vec![SignalRecord {
                signal_id: "sig-1".into(),
                name: "Signal".into(),
                protected_block: "blk".into(),
                channel_id: "ch".into(),
                resources: SignalResources { node_key: node_key.to_string(), mast, track_circuits: vec![] },
            }],
        };
        FacilitiesDocument::new(vec![Facility {
            facility_id: "fac-1".into(),
            template_id: "automatic-block-signals".into(),
            name: "East Siding".into(),
            slot_bindings: Default::default(),
            block_signals: Some(record),
            panel: None,
        }])
    }

    #[test]
    fn claimed_mast_outputs_name_their_facility_and_others_stay_unattributed() {
        let mut tree = tree();
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_lamp(1, 1, 1), 3);
        set_int(&mut tree, &mast_processing(2), 1);
        set_int(&mut tree, &mast_lamp(2, 1, 1), 5);
        set_int(&mut tree, "Direct Lamp Control/Lamp[1]/Lamp Selection", 7);
        set_int(&mut tree, "Direct Lamp Control/Lamp[2]/Lamp Selection", 9);
        let outputs = signal_outputs_from_configuration(&tree).expect("no conflict");
        let mut hosts = vec![crate::signaling::SignalHardwareHost {
            node_key: "05.01.01.01.07.00".to_string(),
            node_name: "host".into(),
            style: crate::signaling::SignalStyle {
                style_id: "s".into(),
                binding_kind: "signalLccRgOutputs".into(),
                appearances: crate::signaling::SignalAppearanceSet {
                    stop: vec![],
                    approach: vec![],
                    clear: vec![],
                },
            },
            evidence: crate::signaling::SignalHardwareEvidence::Complete,
            evidence_detail: None,
            outputs,
        }];
        // Claimed slot uses the canonical (undotted) form of the same node key.
        let mut doc = mast_facility_doc("050101010700", 1);
        let mut panel: crate::layout::facilities::Facility = serde_json::from_value(serde_json::json!({
            "facilityId": "pnl-1", "name": "Yard Panel", "templateId": "panel",
            "slotBindings": { "lamps": ["lamp-ch"] }
        }))
        .expect("panel");
        panel.panel = None;
        doc.facilities.push(panel);
        let channels = crate::layout::channels::ChannelsDocument::new(vec![
            crate::layout::channels::InformationChannel {
                id: "lamp-ch".into(),
                name: "Lamp".into(),
                role: crate::layout::channels::ChannelRole::LampIndicator,
                style: "direct-lamp".into(),
                ownership: crate::layout::channels::ChannelOwnership::UserOwned,
                binding: crate::layout::channels::ChannelBinding::LampRow {
                    node_key: "05.01.01.01.07.00".into(),
                    row_ordinal: 2,
                },
            },
        ]);
        attribute_output_facilities(&mut hosts, &doc, &channels, |_| None);
        let facility = |ordinal: usize| hosts[0].outputs[ordinal - 1].facility.clone();
        assert_eq!(
            facility(3),
            Some(OutputFacility { facility_id: "fac-1".into(), name: "East Siding".into() })
        );
        assert_eq!(facility(5), None, "unclaimed mast stays unattributed");
        assert_eq!(facility(7), None, "unclaimed direct lamp stays unattributed");
        assert_eq!(
            facility(9),
            Some(OutputFacility { facility_id: "pnl-1".into(), name: "Yard Panel".into() }),
            "panel-claimed direct lamp names the panel"
        );
    }

    #[test]
    fn contested_claims_name_their_own_facility() {
        let mut tree = tree();
        set_int(&mut tree, "Direct Lamp Control/Lamp[1]/Lamp Selection", 3);
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_lamp(1, 1, 1), 3);
        let claimants = output_claimants(&tree);
        assert_eq!(claimants.structural_problem(), None);
        let mut hosts = vec![crate::signaling::SignalHardwareHost {
            node_key: "05.01.01.01.07.00".to_string(),
            node_name: "host".into(),
            style: crate::signaling::SignalStyle {
                style_id: "s".into(),
                binding_kind: "signalLccRgOutputs".into(),
                appearances: crate::signaling::SignalAppearanceSet { stop: vec![], approach: vec![], clear: vec![] },
            },
            evidence: crate::signaling::SignalHardwareEvidence::Complete,
            evidence_detail: None,
            outputs: claimants.outputs(),
        }];
        attribute_output_facilities(&mut hosts, &mast_facility_doc("050101010700", 1), &ChannelsDocument::default(), |_| None);
        let pin = &hosts[0].outputs[2];
        assert_eq!(pin.facility, None, "outside Direct lamp 1 has no facility");
        assert_eq!(
            pin.contested_by,
            vec![crate::signaling::OutputClaim {
                owner: SignalOutputOwner::Mast(1),
                facility: Some(OutputFacility { facility_id: "fac-1".into(), name: "East Siding".into() }),
            }]
        );
    }

    fn set_string(tree: &mut NodeConfigTree, path: &str, text: &str) {
        fn walk(nodes: &mut [ConfigNode], space: u8, address: u32, text: &str) {
            for node in nodes {
                match node {
                    ConfigNode::Leaf(l) if l.space == space && l.address == address => {
                        l.value = Some(ConfigValue::String { value: text.to_string() });
                    }
                    ConfigNode::Leaf(_) => {}
                    ConfigNode::Group(g) => walk(&mut g.children, space, address, text),
                }
            }
        }
        let at = LeafPathIndex::new(tree).leaf(path).map(|l| (l.space, l.address)).expect(path);
        for seg in &mut tree.segments {
            walk(&mut seg.children, at.0, at.1, text);
        }
    }

    /// The claimants of every pin, after facilities are attributed.
    fn attributed_pins(
        tree: &NodeConfigTree,
        doc: &FacilitiesDocument,
        channels: &ChannelsDocument,
    ) -> Vec<SignalOutput> {
        let mut hosts = vec![crate::signaling::SignalHardwareHost {
            node_key: "05.01.01.01.07.00".to_string(),
            node_name: "host".into(),
            style: crate::signaling::SignalStyle {
                style_id: "s".into(),
                binding_kind: "signalLccRgOutputs".into(),
                appearances: crate::signaling::SignalAppearanceSet { stop: vec![], approach: vec![], clear: vec![] },
            },
            evidence: crate::signaling::SignalHardwareEvidence::Complete,
            evidence_detail: None,
            outputs: output_claimants(tree).outputs(),
        }];
        let key = NodeKey::parse("050101010700").unwrap();
        attribute_output_facilities(&mut hosts, doc, channels, |k| (*k == key).then_some(tree));
        hosts.remove(0).outputs
    }

    fn signal_channels() -> ChannelsDocument {
        use crate::layout::channels::{ChannelBinding, ChannelOwnership, ChannelRole, InformationChannel};
        ChannelsDocument::new(vec![
            InformationChannel {
                id: "ch".into(),
                name: "Signal".into(),
                role: ChannelRole::SignalIndication,
                style: "s".into(),
                ownership: ChannelOwnership::UserOwned,
                binding: ChannelBinding::SignalLccRgOutputs { node_key: "05.01.01.01.07.00".into() },
            },
            InformationChannel {
                id: "lamp-ch".into(),
                name: "Lamp".into(),
                role: ChannelRole::LampIndicator,
                style: "direct-lamp".into(),
                ownership: ChannelOwnership::UserOwned,
                binding: ChannelBinding::LampRow { node_key: "05.01.01.01.07.00".into(), row_ordinal: 2 },
            },
        ])
    }

    fn east() -> Option<OutputFacility> {
        Some(OutputFacility { facility_id: "fac-1".into(), name: "East Siding".into() })
    }

    #[test]
    fn a_mast_claimant_names_its_signal_and_which_lamp_the_pin_is() {
        let mut tree = tree();
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_lamp(1, 1, 1), 3);
        set_int(&mut tree, &mast_lamp(1, 2, 2), 1); // Approach slot 2 is the recipe's green
        let pins = attributed_pins(&tree, &mast_facility_doc("050101010700", 1), &signal_channels());
        let mast = |lamp| PinClaimant::Mast { mast: 1, facility: east(), part_id: Some("sig-1".into()), lamp: Some(lamp) };
        assert_eq!(pins[2].pin_claimants, vec![mast(crate::signaling::compiler::SignalLamp::Red)]);
        assert_eq!(pins[0].pin_claimants, vec![mast(crate::signaling::compiler::SignalLamp::Green)]);
        assert!(pins[1].pin_claimants.is_empty(), "a free pin has no claimants");
    }

    fn pins_of(pins: &[LampBoardPins], lamp: SignalLamp) -> Vec<(u32, Vec<SignalAspect>)> {
        pins.iter()
            .find(|p| p.lamp == lamp)
            .expect("lamp present")
            .pins
            .iter()
            .map(|p| (p.pin, p.aspects.clone()))
            .collect()
    }

    #[test]
    fn a_lamp_on_one_board_pin_is_settled_across_its_aspects() {
        let mut tree = tree();
        set_int(&mut tree, &mast_lamp(1, 1, 1), 10); // Stop: red
        set_int(&mut tree, &mast_lamp(1, 2, 1), 10); // Approach: red
        set_int(&mut tree, &mast_lamp(1, 2, 2), 4); // Approach: green
        let pins = mast_lamp_board_pins(&tree, 1);
        assert_eq!(pins_of(&pins, SignalLamp::Red), vec![(10, vec![SignalAspect::Stop, SignalAspect::Approach])]);
        assert_eq!(pins_of(&pins, SignalLamp::Green), vec![(4, vec![SignalAspect::Approach])]);
    }

    #[test]
    fn a_lamp_on_different_pins_per_aspect_is_mixed() {
        let mut tree = tree();
        set_int(&mut tree, &mast_lamp(1, 1, 1), 8); // Stop: red
        set_int(&mut tree, &mast_lamp(1, 2, 1), 10); // Approach: red
        let pins = mast_lamp_board_pins(&tree, 1);
        assert_eq!(
            pins_of(&pins, SignalLamp::Red),
            vec![(8, vec![SignalAspect::Stop]), (10, vec![SignalAspect::Approach])]
        );
    }

    #[test]
    fn a_lamp_record_carries_the_board_pins_and_the_pin_as_of_the_last_save() {
        let mut saved = tree();
        set_int(&mut saved, &mast_lamp(1, 1, 1), 10); // Stop: red
        set_int(&mut saved, &mast_lamp(1, 2, 1), 10); // Approach: red
        let mut board = saved.clone();
        set_int(&mut board, &mast_lamp(1, 1, 1), 8);
        set_int(&mut board, &mast_lamp(1, 2, 1), 8);

        let records = signal_lamp_records(&board, Some(&saved), 1);
        let red = records.iter().find(|r| r.lamp == SignalLamp::Red).expect("red");
        assert_eq!(red.pins, vec![LampPin { pin: 8, aspects: vec![SignalAspect::Stop, SignalAspect::Approach] }]);
        assert_eq!(red.saved_pin, Some(10));

        let unsaved = signal_lamp_records(&board, None, 1);
        assert_eq!(unsaved.iter().find(|r| r.lamp == SignalLamp::Red).expect("red").saved_pin, None);
    }

    #[test]
    fn a_lamp_with_no_pin_on_the_board_is_unset() {
        let pins = mast_lamp_board_pins(&tree(), 1);
        assert!(pins_of(&pins, SignalLamp::Red).is_empty());
        assert!(pins_of(&pins, SignalLamp::Green).is_empty());
    }

    #[test]
    fn a_mast_claimant_lamp_follows_the_board_not_the_saved_binding() {
        // The binding says red #3 / green #1; the board's rules moved red to #8.
        let mut tree = tree();
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_lamp(1, 1, 1), 8);
        let pins = attributed_pins(&tree, &mast_facility_doc("050101010700", 1), &signal_channels());
        assert_eq!(
            pins[7].pin_claimants,
            vec![PinClaimant::Mast {
                mast: 1,
                facility: east(),
                part_id: Some("sig-1".into()),
                lamp: Some(SignalLamp::Red),
            }]
        );
    }

    #[test]
    fn a_pin_both_lamps_use_is_named_red() {
        let mut tree = tree();
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_lamp(1, 1, 1), 8); // Stop: red
        set_int(&mut tree, &mast_lamp(1, 3, 1), 8); // Clear: green
        let pins = attributed_pins(&tree, &mast_facility_doc("050101010700", 1), &signal_channels());
        let PinClaimant::Mast { lamp, .. } = &pins[7].pin_claimants[0] else { panic!("mast claimant") };
        assert_eq!(*lamp, Some(SignalLamp::Red), "red wins a pin both lamps use");
    }

    #[test]
    fn a_direct_lamp_claimant_names_the_panel_entry_bound_to_its_row() {
        use crate::layout::facilities::{Facility, LitWhen, PanelEntry, PanelRecord};
        let mut tree = tree();
        set_int(&mut tree, "Direct Lamp Control/Lamp[2]/Lamp Selection", 6);
        let mut panel: Facility = serde_json::from_value(serde_json::json!({
            "facilityId": "pnl-1", "name": "Yard Panel", "templateId": "panel",
            "slotBindings": { "lamps": ["lamp-ch"] }
        }))
        .expect("panel");
        panel.panel = Some(PanelRecord {
            lit_when: LitWhen::Occupied,
            entries: vec![PanelEntry {
                entry_id: "e7".into(),
                block_id: "b".into(),
                lamp_channel_id: Some("lamp-ch".into()),
                lit_when: None,
            }],
        });
        let doc = FacilitiesDocument::new(vec![panel]);
        let pins = attributed_pins(&tree, &doc, &signal_channels());
        assert_eq!(
            pins[5].pin_claimants,
            vec![PinClaimant::DirectLamp {
                row: 2,
                facility: Some(OutputFacility { facility_id: "pnl-1".into(), name: "Yard Panel".into() }),
                part_id: Some("e7".into()),
                description: None,
            }]
        );
    }

    #[test]
    fn an_outside_direct_lamp_claimant_carries_its_lamp_description() {
        let mut tree = tree();
        set_int(&mut tree, "Direct Lamp Control/Lamp[4]/Lamp Selection", 9);
        set_string(&mut tree, "Direct Lamp Control/Lamp[4]/Lamp Description", "Depot lamp");
        let pins = attributed_pins(&tree, &FacilitiesDocument::default(), &ChannelsDocument::default());
        assert_eq!(
            pins[8].pin_claimants,
            vec![PinClaimant::DirectLamp { row: 4, facility: None, part_id: None, description: Some("Depot lamp".into()) }]
        );
    }

    #[test]
    fn a_contested_pin_lists_every_claimant_owner_first() {
        let mut tree = tree();
        set_int(&mut tree, "Direct Lamp Control/Lamp[1]/Lamp Selection", 3);
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_lamp(1, 1, 1), 3);
        let pins = attributed_pins(&tree, &mast_facility_doc("050101010700", 1), &signal_channels());
        assert_eq!(
            pins[2].pin_claimants,
            vec![
                PinClaimant::DirectLamp { row: 1, facility: None, part_id: None, description: None },
                PinClaimant::Mast {
                    mast: 1,
                    facility: east(),
                    part_id: Some("sig-1".into()),
                    lamp: Some(crate::signaling::compiler::SignalLamp::Red),
                },
            ]
        );
        let json = serde_json::to_value(&pins[2].pin_claimants).unwrap();
        assert_eq!(json[0]["kind"], "directLamp");
        assert_eq!(json[1]["partId"], "sig-1");
        assert_eq!(json[1]["lamp"], "red");
    }

    #[test]
    fn mast_reusing_a_lamp_across_rules_owns_it_once() {
        let mut tree = tree();
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_lamp(1, 1, 1), 3);
        set_int(&mut tree, &mast_lamp(1, 2, 1), 3);
        set_int(&mut tree, &mast_lamp(1, 2, 2), 1);
        set_int(&mut tree, &mast_lamp(1, 3, 1), 1);
        let outputs = signal_outputs_from_configuration(&tree).expect("no conflict");
        assert_eq!(owner_of(&outputs, 3), Some("Mast 1".to_string()));
        assert_eq!(owner_of(&outputs, 1), Some("Mast 1".to_string()));
        assert_eq!(owner_of(&outputs, 2), None);
        assert_eq!(outputs[2].label, "#3 H1-R");
    }

    #[test]
    fn two_masts_on_one_output_conflict() {
        let mut tree = tree();
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_processing(2), 1);
        set_int(&mut tree, &mast_lamp(1, 1, 1), 3);
        set_int(&mut tree, &mast_lamp(2, 1, 1), 3);
        let err = signal_outputs_from_configuration(&tree).unwrap_err();
        assert_eq!(err, "Output 3 is claimed by both Mast 1 and Mast 2.");
    }

    #[test]
    fn direct_lamp_and_mast_on_one_output_conflict() {
        let mut tree = tree();
        set_int(&mut tree, "Direct Lamp Control/Lamp[1]/Lamp Selection", 3);
        set_int(&mut tree, &mast_processing(1), 1);
        set_int(&mut tree, &mast_lamp(1, 1, 1), 3);
        let err = signal_outputs_from_configuration(&tree).unwrap_err();
        assert_eq!(err, "Output 3 is claimed by both Direct lamp 1 and Mast 1.");
    }

    #[test]
    fn two_direct_lamps_on_one_output_conflict() {
        let mut tree = tree();
        set_int(&mut tree, "Direct Lamp Control/Lamp[1]/Lamp Selection", 3);
        set_int(&mut tree, "Direct Lamp Control/Lamp[2]/Lamp Selection", 3);
        let err = signal_outputs_from_configuration(&tree).unwrap_err();
        assert_eq!(err, "Output 3 is claimed by both Direct lamp 1 and Direct lamp 2.");
    }

    #[test]
    fn claimants_list_every_owner_of_a_contested_output() {
        let mut two_masts = tree();
        set_int(&mut two_masts, &mast_processing(1), 1);
        set_int(&mut two_masts, &mast_processing(2), 1);
        set_int(&mut two_masts, &mast_lamp(1, 1, 1), 3);
        set_int(&mut two_masts, &mast_lamp(2, 1, 1), 3);
        let mut lamp_and_mast = tree();
        set_int(&mut lamp_and_mast, "Direct Lamp Control/Lamp[1]/Lamp Selection", 3);
        set_int(&mut lamp_and_mast, &mast_processing(1), 1);
        set_int(&mut lamp_and_mast, &mast_lamp(1, 1, 1), 3);
        let mut two_lamps = tree();
        set_int(&mut two_lamps, "Direct Lamp Control/Lamp[1]/Lamp Selection", 3);
        set_int(&mut two_lamps, "Direct Lamp Control/Lamp[2]/Lamp Selection", 3);

        let claimants_of = |tree: &NodeConfigTree| output_claimants(tree).on_output(3).to_vec();

        assert_eq!(claimants_of(&two_masts), vec![SignalOutputOwner::Mast(1), SignalOutputOwner::Mast(2)]);
        assert_eq!(claimants_of(&lamp_and_mast), vec![SignalOutputOwner::DirectLamp(1), SignalOutputOwner::Mast(1)]);
        assert_eq!(claimants_of(&two_lamps), vec![SignalOutputOwner::DirectLamp(1), SignalOutputOwner::DirectLamp(2)]);
        assert_eq!(output_claimants(&two_lamps).output_count, 16);
    }

    #[test]
    fn unused_mast_selections_are_ignored() {
        let mut tree = tree();
        set_int(&mut tree, &mast_lamp(1, 1, 1), 3);
        let outputs = signal_outputs_from_configuration(&tree).expect("unused mast ignored");
        assert_eq!(owner_of(&outputs, 3), None);
        assert_eq!(outputs.len(), 16);
    }
}
