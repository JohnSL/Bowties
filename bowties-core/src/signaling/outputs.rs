//! Signal-LCC physical output ownership, read from the effective
//! configuration. Pure over [`NodeConfigTree`]; no I/O.
//!
//! Two owners are documented for Signal-LCC outputs: Direct Lamp Control rows
//! and active Rule-to-Aspect masts. A mast is ONE owner of every lamp it uses
//! across all of its rules (a mast normally reuses a lamp, e.g. red in Stop
//! and Approach), so the same mast selecting an output twice is not a
//! conflict. The number of replicated Direct Lamp rows is the authoritative
//! output capacity.


use super::{OutputClaim, OutputFacility, SignalHardwareHost, SignalOutput, SignalOutputOwner};
use crate::layout::channels::ChannelsDocument;
use crate::layout::facilities::{FacilitiesDocument, Facility};
use crate::panel::panel_lamp_rows;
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

/// Name the Bowties facility behind each claimed output: the facility with
/// a signal whose resources hold the output's owning mast, or the panel whose
/// lamp channel is bound to the output's owning Direct Lamp row. Node keys
/// are compared canonically. Unclaimed owners stay `None`.
pub fn attribute_output_facilities(
    hosts: &mut [SignalHardwareHost],
    facilities: &FacilitiesDocument,
    channels: &ChannelsDocument,
) {
    for host in hosts {
        let Ok(host_key) = NodeKey::parse(&host.node_key) else { continue };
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
        }
    }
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
        attribute_output_facilities(&mut hosts, &doc, &channels);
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
        attribute_output_facilities(&mut hosts, &mast_facility_doc("050101010700", 1), &ChannelsDocument::default());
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
