//! What the bus has said on this connection, by event and source node, and what
//! is still to be asked.

use std::collections::{HashMap, HashSet};

use lcc_rs::NodeID;

use super::{ReadingReason, ReadingTarget};
use crate::node_key::NodeKey;

/// What a node's Producer Identified answer says about an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProducerState {
    Valid,
    Invalid,
    Unknown,
}

/// How a board that is no longer on the bus was lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardLoss {
    /// It stopped answering.
    NotResponding,
    /// It was removed, or gave up its alias.
    Removed,
}

/// What one source has said about one event, each with its arrival order.
#[derive(Debug, Default)]
struct Entry {
    report: Option<u64>,
    answer: Option<(ProducerState, u64)>,
}

/// Every event report and query answer heard on this connection, with when each
/// board was found and each event asked.
///
/// It records what happened on the bus, so a change of layout or targets never
/// clears it; only the current targets are published and asked about.
#[derive(Debug, Default)]
pub struct ReadingLedger {
    heard: HashMap<[u8; 8], HashMap<Option<NodeID>, Entry>>,
    /// When each board was last found.
    found: HashMap<NodeKey, u64>,
    /// The boards lost and not found since. A lag reset keeps them.
    lost: HashMap<NodeKey, BoardLoss>,
    /// When each event was last asked.
    asked: HashMap<[u8; 8], u64>,
    /// The one arrival order of everything recorded here.
    last_sequence: u64,
}

/// Whether an answer from `source` counts for a channel owned by `owner`.
fn answer_counts(source: Option<NodeID>, owner: &NodeKey, any_answer: bool) -> bool {
    any_answer || source.map(NodeKey::from_node_id) == Some(*owner)
}

impl ReadingLedger {
    /// Record an event report, whether or not any target uses the event yet.
    /// Call in arrival order; `source` is `None` when the sender is unknown.
    pub fn record_event_report(&mut self, event_id: [u8; 8], source: Option<NodeID>) {
        let sequence = self.next_sequence();
        let entry = self.entry(event_id, source);
        entry.report = Some(sequence);
        entry.answer = None;
    }

    /// Record a Producer Identified answer, in the same order as reports.
    /// Invalid and Unknown withdraw what the source said before. Valid keeps its
    /// report, which counts even where its answer does not.
    pub fn record_producer_identified(
        &mut self,
        event_id: [u8; 8],
        source: Option<NodeID>,
        state: ProducerState,
    ) {
        let sequence = self.next_sequence();
        let entry = self.entry(event_id, source);
        if state != ProducerState::Valid {
            entry.report = None;
        }
        entry.answer = Some((state, sequence));
    }

    /// Record that a board is on the bus. Seeing a found board again changes
    /// nothing.
    pub fn board_found(&mut self, board: NodeKey) {
        if !self.found.contains_key(&board) {
            self.find(board);
        }
    }

    /// Record that a board started up (Initialization Complete): what was
    /// heard about it is forgotten and it is found anew, so its events are due
    /// again.
    pub fn board_restarted(&mut self, board: NodeKey, targets: &[ReadingTarget]) {
        self.forget_board(board, BoardLoss::Removed, targets);
        self.find(board);
    }

    /// Forget a board that restarted or was lost: everything any node said
    /// about the events of the channels it owns, with when they were asked,
    /// everything it said itself, and that it was found.
    pub fn forget_board(&mut self, board: NodeKey, loss: BoardLoss, targets: &[ReadingTarget]) {
        let owned: HashSet<[u8; 8]> = targets
            .iter()
            .filter(|target| target.owner == board)
            .flat_map(|target| target.events.iter().map(|e| e.event_id))
            .collect();
        for event_id in &owned {
            self.heard.remove(event_id);
            self.asked.remove(event_id);
        }
        for sources in self.heard.values_mut() {
            sources.retain(|source, _| source.map(NodeKey::from_node_id) != Some(board));
        }
        self.found.remove(&board);
        self.lost.insert(board, loss);
    }

    /// The next event to ask about: one a non-blocked target uses, whose owner
    /// was found after the event was last asked, or which was never asked. One
    /// ask covers every board then found.
    pub fn next_due_event(&self, targets: &[ReadingTarget]) -> Option<[u8; 8]> {
        targets.iter().filter(|target| target.blocked.is_none()).find_map(|target| {
            let found = self.found.get(&target.owner)?;
            // `None`, never asked, is older than any time a board was found.
            target
                .events
                .iter()
                .map(|e| e.event_id)
                .find(|id| self.asked.get(id) < Some(found))
        })
    }

    /// Record that an event was asked about.
    pub fn mark_asked(&mut self, event_id: [u8; 8]) {
        let sequence = self.next_sequence();
        self.asked.insert(event_id, sequence);
    }

    /// Recover from lost frames: drop what was heard and asked, and take
    /// `boards` as the ones now on the bus, so that everything is due again.
    /// A lost board stays lost even if listed; only a frame from it finds it.
    pub fn reset_after_lag(&mut self, boards: impl IntoIterator<Item = NodeKey>) {
        let lost = std::mem::take(&mut self.lost);
        self.clear();
        for board in boards {
            if !lost.contains_key(&board) {
                self.board_found(board);
            }
        }
        self.lost = lost;
    }

    /// Forget everything, as on disconnect.
    pub fn clear(&mut self) {
        self.heard.clear();
        self.found.clear();
        self.lost.clear();
        self.asked.clear();
    }

    /// Arrival order of the latest thing that made an event current: an event
    /// report from any node, or a Valid answer from `owner` (from any node when
    /// `any_answer`).
    pub(super) fn current_since(
        &self,
        event_id: &[u8; 8],
        owner: &NodeKey,
        any_answer: bool,
    ) -> Option<u64> {
        self.heard
            .get(event_id)?
            .iter()
            .filter_map(|(source, entry)| {
                let counts = answer_counts(*source, owner, any_answer);
                let valid = match entry.answer {
                    Some((ProducerState::Valid, sequence)) if counts => Some(sequence),
                    _ => None,
                };
                entry.report.max(valid)
            })
            .max()
    }

    /// Why `board` is not on the bus, or `None` if it has been found.
    pub(super) fn board_missing(&self, board: &NodeKey) -> Option<ReadingReason> {
        if self.found.contains_key(board) {
            return None;
        }
        Some(match self.lost.get(board) {
            Some(BoardLoss::NotResponding) => ReadingReason::BoardOffline,
            Some(BoardLoss::Removed) | None => ReadingReason::BoardNotFound,
        })
    }

    /// Why a target with no current event has none, or `None` if its events
    /// were neither answered nor asked. An answer counts from the same sources
    /// as a Valid one does.
    pub(super) fn why_nothing_current(&self, target: &ReadingTarget) -> Option<ReadingReason> {
        let mut events = target.events.iter().map(|e| &e.event_id);
        let answered = events.clone().any(|event_id| {
            self.heard.get(event_id).is_some_and(|sources| {
                sources.iter().any(|(source, entry)| {
                    entry.answer.is_some()
                        && answer_counts(*source, &target.owner, target.any_answer)
                })
            })
        });
        if answered {
            Some(ReadingReason::BoardDoesNotKnow)
        } else if events.any(|event_id| self.asked.contains_key(event_id)) {
            Some(ReadingReason::NoAnswer)
        } else {
            None
        }
    }

    fn find(&mut self, board: NodeKey) {
        self.lost.remove(&board);
        let sequence = self.next_sequence();
        self.found.insert(board, sequence);
    }

    fn next_sequence(&mut self) -> u64 {
        self.last_sequence += 1;
        self.last_sequence
    }

    fn entry(&mut self, event_id: [u8; 8], source: Option<NodeID>) -> &mut Entry {
        self.heard.entry(event_id).or_default().entry(source).or_default()
    }
}
