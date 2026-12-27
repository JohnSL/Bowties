//! What the bus last reported about each block and lamp channel (ADR-0021).
//!
//! Pure rules with no screen or IPC concerns: [`derive_targets`] turns the
//! layout's channels and the held configuration trees into what can be heard,
//! [`ReadingLedger`] records what the bus said, and [`channel_readings`] joins
//! the two.

use serde::Serialize;

use crate::channel_events::{channel_state_events, has_unread_state_events};
use crate::layout::channels::{ChannelBinding, ChannelRole, InformationChannel};
use crate::node_key::NodeKey;
use crate::node_tree::{parse_event_id_hex, NodeConfigTree};

mod ledger;

pub use ledger::{ProducerState, ReadingLedger};

/// The state a channel can be read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadingState {
    Occupied,
    Clear,
    Lit,
    Unlit,
}

/// Why a channel cannot be asked, and so has no state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadingReason {
    /// No tree is held for the board, or its events have not been read.
    ConfigNotRead,
    /// The held tree gives the channel neither of its events.
    EventsNotConfigured,
}

/// A reading is a state or the reason there is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadingValue {
    State(ReadingState),
    Reason(ReadingReason),
}

/// An event that, when reported, puts its channel in `state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetEvent {
    pub state: ReadingState,
    pub event_id: [u8; 8],
}

/// A channel that readings are published for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadingTarget {
    pub channel_id: String,
    /// The board the channel is bound to.
    pub owner: NodeKey,
    pub events: Vec<TargetEvent>,
    /// Set for lamps, which other nodes drive: a Valid answer from any node
    /// counts, not only one from `owner`.
    pub any_answer: bool,
    /// Set when the channel cannot be asked; it then never shows a state.
    pub blocked: Option<ReadingReason>,
}

/// A channel's published reading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelReading {
    pub channel_id: String,
    /// Serialized as a `state` or a `reason` field.
    #[serde(flatten)]
    pub value: ReadingValue,
    /// Whether the channel's appearance matches what the board will show.
    pub appearance_current: bool,
}

/// The block and lamp channels, with the events held configuration gives them.
pub fn derive_targets<'a>(
    channels: &[InformationChannel],
    tree_of: impl Fn(&NodeKey) -> Option<&'a NodeConfigTree>,
) -> Vec<ReadingTarget> {
    channels
        .iter()
        .filter_map(|channel| {
            // A shared event reads as the state listed last.
            let states = match channel.role {
                ChannelRole::BlockOccupancy => {
                    [("occupied", ReadingState::Occupied), ("clear", ReadingState::Clear)]
                }
                ChannelRole::LampIndicator => {
                    [("lit", ReadingState::Lit), ("unlit", ReadingState::Unlit)]
                }
                ChannelRole::SignalIndication => return None,
            };
            let (ChannelBinding::ConnectorInput { node_key, .. }
            | ChannelBinding::LampRow { node_key, .. }
            | ChannelBinding::SignalLccOutputs { node_key }) = &channel.binding;
            let owner = NodeKey::parse(node_key).ok()?;
            let tree = tree_of(&owner);
            let resolved = channel_state_events(channel, |_| tree);
            let events: Vec<_> = states
                .into_iter()
                .filter_map(|(name, state)| {
                    let event_id = parse_event_id_hex(resolved.get(name)?)?;
                    Some(TargetEvent { state, event_id })
                })
                .collect();
            let blocked = match tree {
                _ if !events.is_empty() => None,
                Some(tree) if !has_unread_state_events(channel, tree) => {
                    Some(ReadingReason::EventsNotConfigured)
                }
                _ => Some(ReadingReason::ConfigNotRead),
            };
            Some(ReadingTarget {
                channel_id: channel.id.clone(),
                owner,
                events,
                any_answer: channel.role == ChannelRole::LampIndicator,
                blocked,
            })
        })
        .collect()
}

/// The readings of the targets: the reason for a blocked one, else the state of
/// its most recently current event. A usable channel with no current event has no
/// entry.
pub fn channel_readings(targets: &[ReadingTarget], ledger: &ReadingLedger) -> Vec<ChannelReading> {
    targets
        .iter()
        .filter_map(|target| {
            let value = match target.blocked {
                Some(reason) => ReadingValue::Reason(reason),
                None => {
                    let (_, state) = target
                        .events
                        .iter()
                        .filter_map(|e| {
                            let since = ledger.current_since(
                                &e.event_id,
                                &target.owner,
                                target.any_answer,
                            )?;
                            Some((since, e.state))
                        })
                        .max_by_key(|(sequence, _)| *sequence)?;
                    ReadingValue::State(state)
                }
            };
            Some(ChannelReading {
                channel_id: target.channel_id.clone(),
                value,
                appearance_current: true,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::channels::ChannelOwnership;
    use lcc_rs::NodeID;
    use crate::node_tree::{
        build_node_config_tree, replication_instances, ConfigNode, ConfigValue, ConnectorProfile,
        ConnectorSlot, LeafType,
    };
    use lcc_rs::cdi::{parser::parse_cdi, EventRole};

    const NODE: &str = "050101010100";
    const OCCUPIED: [u8; 8] = [5, 1, 1, 1, 1, 0, 1, 1];
    const CLEAR: [u8; 8] = [5, 1, 1, 1, 1, 0, 1, 2];
    const LIT: [u8; 8] = [5, 1, 1, 1, 1, 0, 2, 1];
    const UNLIT: [u8; 8] = [5, 1, 1, 1, 1, 0, 2, 2];

    fn set_events(
        children: &mut [ConfigNode],
        role: EventRole,
        events: &mut impl Iterator<Item = Option<[u8; 8]>>,
    ) {
        for child in children {
            match child {
                ConfigNode::Group(group) => set_events(&mut group.children, role, events),
                ConfigNode::Leaf(leaf) if leaf.element_type == LeafType::EventId => {
                    leaf.event_role = Some(role);
                    leaf.value = events.next().flatten().map(|bytes| ConfigValue::EventId {
                        bytes,
                        hex: lcc_rs::EventID::new(bytes).to_canonical(),
                    });
                }
                ConfigNode::Leaf(_) => {}
            }
        }
    }

    /// A board with one block detector line and one direct lamp.
    fn tree(block: [Option<[u8; 8]>; 2], lamp: [Option<[u8; 8]>; 2]) -> NodeConfigTree {
        let cdi = parse_cdi(
            r#"<cdi>
                <segment space="253" origin="0">
                    <name>Port I/O</name>
                    <group replication="2">
                        <name>Line</name>
                        <repname>Line</repname>
                        <eventid><name>Active</name></eventid>
                        <eventid><name>Inactive</name></eventid>
                    </group>
                </segment>
                <segment space="253" origin="1000">
                    <name>Direct Lamp Control</name>
                    <group replication="2">
                        <name>Lamp</name>
                        <repname>Lamp</repname>
                        <eventid><name>Lamp On</name></eventid>
                        <eventid><name>Lamp Off</name></eventid>
                    </group>
                </segment>
            </cdi>"#,
        )
        .expect("CDI parse");
        let mut tree = build_node_config_tree("05.01.01.01.01.00", &cdi);
        set_events(&mut tree.segments[0].children, EventRole::Producer, &mut block.into_iter());
        set_events(&mut tree.segments[1].children, EventRole::Consumer, &mut lamp.into_iter());
        let lines = replication_instances(&tree.segments[0].children, "Line")
            .into_iter()
            .map(|line| line.path.clone())
            .collect();
        tree.connector_profile = Some(ConnectorProfile {
            node_id: NODE.to_string(),
            carrier_key: "test".to_string(),
            slots: vec![ConnectorSlot {
                slot_id: "connector-a".to_string(),
                label: "Connector A".to_string(),
                order: 0,
                allow_none_installed: true,
                supported_daughterboard_ids: vec![],
                affected_paths: vec![],
                resolved_affected_paths: lines,
                base_behavior_when_empty: None,
                supported_daughterboard_constraints: vec![],
            }],
            supported_daughterboards: vec![],
        });
        tree
    }

    fn configured_tree() -> NodeConfigTree {
        tree([Some(OCCUPIED), Some(CLEAR)], [Some(LIT), Some(UNLIT)])
    }

    fn channel(id: &str, role: ChannelRole) -> InformationChannel {
        let node_key = NODE.to_string();
        let (style, binding) = match role {
            ChannelRole::BlockOccupancy => (
                "bod-block-detector-input",
                ChannelBinding::ConnectorInput {
                    node_key,
                    connector: "connector-a".to_string(),
                    input: 1,
                },
            ),
            ChannelRole::LampIndicator => {
                ("single-led-direct-lamp", ChannelBinding::LampRow { node_key, row_ordinal: 1 })
            }
            ChannelRole::SignalIndication => {
                ("three-lamp", ChannelBinding::SignalLccOutputs { node_key })
            }
        };
        InformationChannel {
            id: id.to_string(),
            name: id.to_string(),
            role,
            style: style.to_string(),
            ownership: ChannelOwnership::HardwareOwned,
            binding,
        }
    }

    fn all_channels() -> Vec<InformationChannel> {
        vec![
            channel("block", ChannelRole::BlockOccupancy),
            channel("lamp", ChannelRole::LampIndicator),
            channel("signal", ChannelRole::SignalIndication),
        ]
    }

    fn states(targets: &[ReadingTarget], ledger: &ReadingLedger) -> Vec<(String, ReadingState)> {
        channel_readings(targets, ledger)
            .into_iter()
            .map(|r| match r.value {
                ReadingValue::State(state) => (r.channel_id, state),
                ReadingValue::Reason(reason) => panic!("{}: {reason:?}", r.channel_id),
            })
            .collect()
    }

    fn entry(id: &str, state: ReadingState) -> (String, ReadingState) {
        (id.to_string(), state)
    }

    #[test]
    fn a_channel_shows_the_state_of_its_most_recently_reported_event() {
        let tree = configured_tree();
        let channels = all_channels();
        let board = Some(NodeID::new([5, 1, 1, 1, 1, 0]));
        let other = Some(NodeID::new([2, 1, 0x57, 0, 0, 1]));
        let mut ledger = ReadingLedger::default();

        // Heard before any configuration names the event.
        ledger.record_event_report(OCCUPIED, board);
        let targets = derive_targets(&channels, |_| Some(&tree));
        let ids: Vec<_> = targets.iter().map(|t| t.channel_id.as_str()).collect();
        assert_eq!(ids, ["block", "lamp"]);
        // The unheard lamp has no entry.
        assert_eq!(states(&targets, &ledger), [entry("block", ReadingState::Occupied)]);

        ledger.record_event_report(CLEAR, other);
        ledger.record_event_report(LIT, None);
        assert_eq!(
            states(&targets, &ledger),
            [entry("block", ReadingState::Clear), entry("lamp", ReadingState::Lit)],
        );
        ledger.record_event_report(OCCUPIED, board);
        ledger.record_event_report(UNLIT, board);
        let heard = [entry("block", ReadingState::Occupied), entry("lamp", ReadingState::Unlit)];
        assert_eq!(states(&targets, &ledger), heard);

        // Changing the targets only changes what is published.
        assert!(states(&derive_targets(&[], |_| Some(&tree)), &ledger).is_empty());
        assert_eq!(states(&derive_targets(&channels, |_| Some(&tree)), &ledger), heard);

        // One event for both states reads as clear.
        let shared = self::tree([Some(CLEAR), Some(CLEAR)], [None, None]);
        let block = [channel("block", ChannelRole::BlockOccupancy)];
        assert_eq!(
            states(&derive_targets(&block, |_| Some(&shared)), &ledger),
            [entry("block", ReadingState::Clear)],
        );

        ledger.clear();
        assert!(states(&targets, &ledger).is_empty());
    }

    #[test]
    fn a_channel_that_cannot_be_asked_publishes_the_reason_instead_of_a_state() {
        use serde_json::json;

        let channels = all_channels();
        let mut ledger = ReadingLedger::default();
        ledger.record_event_report(OCCUPIED, None);
        let publish = |tree: Option<&NodeConfigTree>, ledger: &ReadingLedger| {
            let targets = derive_targets(&channels, |_| tree);
            serde_json::to_value(channel_readings(&targets, ledger)).unwrap()
        };
        let both = |reason: &str| {
            json!([
                { "channelId": "block", "reason": reason, "appearanceCurrent": true },
                { "channelId": "lamp", "reason": reason, "appearanceCurrent": true },
            ])
        };

        assert_eq!(publish(None, &ledger), both("configNotRead"));

        let unread = tree([None, None], [None, None]);
        assert_eq!(publish(Some(&unread), &ledger), both("configNotRead"));

        // Neither the connector input nor the lamp row resolves to any event.
        let mut unmapped = configured_tree();
        unmapped.connector_profile = None;
        unmapped.segments.pop();
        assert_eq!(publish(Some(&unmapped), &ledger), both("eventsNotConfigured"));

        // One event is enough: usable, so listed as a target and omitted until heard.
        let partial = tree([Some(OCCUPIED), None], [None, Some(UNLIT)]);
        let targets = derive_targets(&channels, |_| Some(&partial));
        assert!(targets.iter().all(|t| t.blocked.is_none() && t.events.len() == 1));
        assert_eq!(targets.len(), 2);
        assert_eq!(
            publish(Some(&partial), &ledger),
            json!([{ "channelId": "block", "state": "occupied", "appearanceCurrent": true }]),
        );
        ledger.record_event_report(UNLIT, None);
        assert_eq!(
            publish(Some(&partial), &ledger),
            json!([
                { "channelId": "block", "state": "occupied", "appearanceCurrent": true },
                { "channelId": "lamp", "state": "unlit", "appearanceCurrent": true },
            ]),
        );
    }

    #[test]
    fn only_an_event_report_or_a_valid_answer_that_counts_makes_an_event_current() {
        use ProducerState::{Invalid, Unknown, Valid};
        use ReadingState::{Clear, Lit, Occupied, Unlit};

        let tree = configured_tree();
        let targets = derive_targets(&all_channels(), |_| Some(&tree));
        let board = Some(NodeID::new([5, 1, 1, 1, 1, 0]));
        let other = Some(NodeID::new([2, 1, 0x57, 0, 0, 1]));
        let mut ledger = ReadingLedger::default();
        let block = |state| [entry("block", state)];

        ledger.record_producer_identified(OCCUPIED, board, Valid);
        assert_eq!(states(&targets, &ledger), block(Occupied));
        // A block takes answers from its own board only.
        ledger.record_producer_identified(CLEAR, other, Valid);
        ledger.record_producer_identified(CLEAR, None, Valid);
        assert_eq!(states(&targets, &ledger), block(Occupied));
        // Another node's report counts, and its later answer does not undo it.
        ledger.record_event_report(CLEAR, other);
        ledger.record_producer_identified(CLEAR, other, Valid);
        assert_eq!(states(&targets, &ledger), block(Clear));
        // Invalid and Unknown replace only what that source said.
        ledger.record_producer_identified(CLEAR, board, Invalid);
        assert_eq!(states(&targets, &ledger), block(Clear));
        ledger.record_producer_identified(CLEAR, other, Unknown);
        assert_eq!(states(&targets, &ledger), block(Occupied));
        // Nor do they imply the opposite state.
        ledger.record_producer_identified(OCCUPIED, board, Invalid);
        assert!(states(&targets, &ledger).is_empty());

        // A lamp takes answers from any node, known or not.
        ledger.record_producer_identified(LIT, None, Valid);
        assert_eq!(states(&targets, &ledger), [entry("lamp", Lit)]);
        ledger.record_producer_identified(UNLIT, other, Valid);
        assert_eq!(states(&targets, &ledger), [entry("lamp", Unlit)]);
    }

    fn due_target(board: u8, events: &[[u8; 8]], blocked: Option<ReadingReason>) -> ReadingTarget {
        ReadingTarget {
            channel_id: format!("board-{board}"),
            owner: NodeKey::from_node_id(NodeID::new([5, 1, 1, 1, 1, board])),
            events: events
                .iter()
                .map(|&event_id| TargetEvent { state: ReadingState::Occupied, event_id })
                .collect(),
            any_answer: false,
            blocked,
        }
    }

    /// Ask everything due, as the service does one event at a time.
    fn ask_all(ledger: &mut ReadingLedger, targets: &[ReadingTarget]) -> Vec<[u8; 8]> {
        std::iter::from_fn(|| {
            let event_id = ledger.next_due_event(targets)?;
            ledger.mark_asked(event_id);
            Some(event_id)
        })
        .take(10)
        .collect()
    }

    #[test]
    fn an_event_is_due_once_each_time_a_board_that_uses_it_is_found() {
        let first = due_target(0, &[[0; 8], OCCUPIED, CLEAR], None);
        let second = due_target(1, &[OCCUPIED], None);
        let blocked = due_target(0, &[LIT], Some(ReadingReason::ConfigNotRead));
        let targets = [first.clone(), second.clone(), blocked];
        let (one, two) = (first.owner, second.owner);
        let mut ledger = ReadingLedger::default();
        let none: [[u8; 8]; 0] = [];

        // Nothing is asked before its board is found.
        assert_eq!(ask_all(&mut ledger, &targets), none);
        // Never the all-zero event or a blocked target's.
        ledger.board_found(one);
        assert_eq!(ask_all(&mut ledger, &targets), [OCCUPIED, CLEAR]);
        // Seeing the board again does not find it anew.
        ledger.board_found(one);
        assert_eq!(ask_all(&mut ledger, &targets), none);
        // A second board found later gives one more ask of the shared event.
        ledger.board_found(two);
        assert_eq!(ask_all(&mut ledger, &targets), [OCCUPIED]);
        // A channel added for a board found before the ask shares that answer.
        let added = [first.clone(), second.clone(), due_target(0, &[CLEAR], None)];
        assert_eq!(ask_all(&mut ledger, &added), none);
        // A restart always finds the board anew, known or not.
        ledger.board_restarted(one, &targets);
        assert_eq!(ask_all(&mut ledger, &targets), [OCCUPIED, CLEAR]);
        ledger.board_restarted(NodeKey::from_node_id(NodeID::new([5, 1, 1, 1, 1, 2])), &targets);
        assert_eq!(ask_all(&mut ledger, &[due_target(2, &[UNLIT], None)]), [UNLIT]);
        // Two boards found before the ask share it.
        ledger.board_restarted(one, &targets);
        ledger.board_restarted(two, &targets);
        assert_eq!(ask_all(&mut ledger, &[first, second]), [OCCUPIED, CLEAR]);
        // Disconnect forgets the boards.
        ledger.clear();
        assert_eq!(ask_all(&mut ledger, &targets), none);
    }

    #[test]
    fn forgetting_a_board_drops_everything_heard_about_its_events_and_from_it() {
        let lost = due_target(0, &[OCCUPIED], None);
        let kept = due_target(1, &[CLEAR], None);
        let targets = [lost.clone(), kept.clone()];
        let node = |key: NodeKey| key.as_node_id();
        let other = Some(NodeID::new([2, 1, 0x57, 0, 0, 1]));
        let mut ledger = ReadingLedger::default();
        ledger.board_found(lost.owner);
        ledger.board_found(kept.owner);
        assert_eq!(ask_all(&mut ledger, &targets), [OCCUPIED, CLEAR]);
        ledger.record_event_report(OCCUPIED, other);
        ledger.record_producer_identified(OCCUPIED, node(lost.owner), ProducerState::Valid);
        // What the lost board said about an event it does not own goes too.
        ledger.record_event_report(CLEAR, node(lost.owner));
        ledger.record_event_report(LIT, node(lost.owner));
        ledger.record_event_report(UNLIT, other);

        ledger.forget_board(lost.owner, &targets);

        let extra = |event| {
            let mut target = due_target(1, &[event], None);
            target.any_answer = true;
            [target]
        };
        assert!(channel_readings(&targets, &ledger).is_empty());
        assert!(channel_readings(&extra(LIT), &ledger).is_empty());
        assert_eq!(channel_readings(&extra(UNLIT), &ledger).len(), 1);
        // It is no longer found, and its events are due when it is again.
        assert_eq!(ask_all(&mut ledger, &targets), [[0u8; 8]; 0]);
        ledger.board_found(lost.owner);
        assert_eq!(ask_all(&mut ledger, &targets), [OCCUPIED]);
    }

    #[test]
    fn a_lag_reset_drops_what_was_heard_and_makes_the_supplied_boards_due_again() {
        let first = due_target(0, &[OCCUPIED], None);
        let second = due_target(1, &[CLEAR], None);
        let third = due_target(2, &[LIT], None);
        let targets = [first.clone(), second.clone(), third.clone()];
        let mut ledger = ReadingLedger::default();
        ledger.board_found(first.owner);
        ledger.board_found(second.owner);
        ledger.record_event_report(OCCUPIED, None);
        assert_eq!(ask_all(&mut ledger, &targets), [OCCUPIED, CLEAR]);

        ledger.reset_after_lag([first.owner, third.owner]);

        assert!(channel_readings(&targets, &ledger).is_empty());
        // The second board is no longer there; the third now is.
        assert_eq!(ask_all(&mut ledger, &targets), [OCCUPIED, LIT]);
    }
}
