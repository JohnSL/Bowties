//! The record of the bus: each frame, what it means to the bench, and the
//! timeline the judge reads.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bowties_core::signaling::TravelDirection;
use lcc_rs::{
    EventID, GridConnectFrame, NodeID, ReceivedMessage, TransportHandle, TransportHealth,
    TransportTermination, MTI,
};
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::bus::{announced_alias, initialized, missed, mti, BusError, Watch};
use crate::layout::BlockEvents;
use crate::timeline::{Event, Timeline};

/// How a frame speaks of an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Says {
    /// The event happened.
    Report,
    /// Asking who produces it.
    Question,
    /// Its producer says it holds.
    Yes,
    /// Its producer says it does not.
    No,
    Unknown,
}

/// What a frame means to the bench.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Meaning {
    /// The Tower announced itself after a reboot or power-up.
    Restart,
    /// Blocks count from 0 at the west end.
    Block { index: usize, clear: bool, says: Says, judged: bool },
    /// `permitted` is the value of the event named.
    Output { direction: TravelDirection, permitted: bool, says: Says, from_tower: bool },
}

impl Meaning {
    /// What the judge is told, if anything.
    pub fn event(&self) -> Option<Event> {
        match self {
            Meaning::Restart => Some(Event::Restart),
            &Meaning::Block { index, clear, judged, .. } => {
                judged.then_some(Event::Block { index, clear })
            }
            Meaning::Output { from_tower: false, .. } => None,
            Meaning::Output { direction, permitted, says, .. } => {
                let (direction, permitted) = (direction.clone(), *permitted);
                match says {
                    Says::Report => Some(Event::Output { direction, permitted }),
                    Says::Yes => Some(Event::Answer { direction, permitted }),
                    // Not valid for one of the two events means the other holds.
                    Says::No => Some(Event::Answer { direction, permitted: !permitted }),
                    Says::Question | Says::Unknown => None,
                }
            }
        }
    }
}

/// A frame, when it arrived and what it meant then.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub at: Duration,
    pub frame: GridConnectFrame,
    pub meaning: Option<Meaning>,
}

/// Reads the meaning of frames, following the Tower's alias.
pub(crate) struct Listener {
    watch: Watch,
    tower: NodeID,
    tower_alias: u16,
}

#[derive(Default)]
struct Record {
    timeline: Timeline,
    frames: Vec<Recorded>,
    error: Option<BusError>,
}

impl Listener {
    async fn run(
        mut self,
        mut frames: broadcast::Receiver<ReceivedMessage>,
        record: Arc<Mutex<Record>>,
        start: Instant,
    ) {
        loop {
            let received = frames.recv().await;
            let at = start.elapsed();
            let mut record = record.lock().unwrap();
            match received {
                Ok(message) => {
                    let meaning = self.decode(&message.frame);
                    if let Some(event) = meaning.as_ref().and_then(Meaning::event) {
                        record.timeline.push(at, event);
                    }
                    record.frames.push(Recorded { at, frame: message.frame, meaning });
                }
                Err(error) => {
                    let closed = error == broadcast::error::RecvError::Closed;
                    record.error.get_or_insert(missed(error));
                    if closed {
                        break;
                    }
                }
            }
        }
    }

    pub(crate) fn new(watch: Watch, tower: NodeID, tower_alias: u16) -> Self {
        Listener { watch, tower, tower_alias }
    }

    /// What `frame` means. Frames must be given in the order they arrived.
    pub(crate) fn decode(&mut self, frame: &GridConnectFrame) -> Option<Meaning> {
        if let Some(alias) = announced_alias(frame, self.tower) {
            self.tower_alias = alias;
        }
        if initialized(frame) {
            return (frame.data == self.tower.as_bytes()).then_some(Meaning::Restart);
        }
        let event = EventID::from_slice(&frame.data).ok()?;
        let says = says(mti(frame))?;
        let outputs = [
            (TravelDirection::Eastward, self.watch.eastward),
            (TravelDirection::Westward, self.watch.westward),
        ];
        let output = outputs.into_iter().find_map(|(direction, pair)| {
            if event == pair.on_true.event {
                Some((direction, true))
            } else if event == pair.on_false.event {
                Some((direction, false))
            } else {
                None
            }
        });
        if let Some((direction, permitted)) = output {
            let from_tower = frame.source_alias() == self.tower_alias;
            return Some(Meaning::Output { direction, permitted, says, from_tower });
        }
        if says == Says::Yes {
            if let Some((index, clear)) = block(&self.watch.detectors, event) {
                return Some(Meaning::Block { index, clear, says, judged: true });
            }
        }
        let (index, clear) = block(&self.watch.blocks, event)?;
        Some(Meaning::Block { index, clear, says, judged: says == Says::Report })
    }
}

fn says(mti: u32) -> Option<Says> {
    [
        (MTI::ProducerConsumerEventReport, Says::Report),
        (MTI::IdentifyProducers, Says::Question),
        (MTI::ProducerIdentifiedValid, Says::Yes),
        (MTI::ProducerIdentifiedInvalid, Says::No),
        (MTI::ProducerIdentifiedUnknown, Says::Unknown),
    ]
    .into_iter()
    .find_map(|(kind, says)| (kind.value() == mti).then_some(says))
}

/// The block and state `event` reports.
fn block(blocks: &[BlockEvents], event: EventID) -> Option<(usize, bool)> {
    blocks.iter().enumerate().find_map(|(index, block)| {
        let clear = block.clear == event;
        (clear || block.occupied == event).then_some((index, clear))
    })
}

/// Records the bus from the moment it is made until it is dropped.
pub struct Recorder {
    start: Instant,
    record: Arc<Mutex<Record>>,
    task: JoinHandle<()>,
    health: Option<watch::Receiver<TransportHealth>>,
    termination: Option<watch::Receiver<Option<TransportTermination>>>,
}

impl Recorder {
    /// Starts listening on `handle`.
    pub(crate) fn start(handle: &TransportHandle, watch: Watch, tower: NodeID, alias: u16) -> Self {
        let start = Instant::now();
        let record = Arc::new(Mutex::new(Record::default()));
        let listener = Listener::new(watch, tower, alias);
        let task = tokio::spawn(listener.run(handle.subscribe_all(), record.clone(), start));
        Recorder {
            start,
            record,
            task,
            health: handle.subscribe_health(),
            termination: handle.subscribe_termination(),
        }
    }

    /// The time now, as the timeline counts it.
    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    /// What has happened so far, or why the record cannot be trusted.
    pub fn timeline(&self) -> Result<Timeline, BusError> {
        if let Some(termination) = &self.termination {
            if let Some(TransportTermination::ReaderError { reason }) = &*termination.borrow() {
                return Err(BusError(format!("the connection failed: {reason}")));
            }
        }
        if let Some(health) = &self.health {
            if let TransportHealth::Wedged { reason } = &*health.borrow() {
                return Err(BusError(format!("the connection stopped sending: {reason}")));
            }
        }
        let record = self.record.lock().unwrap();
        match &record.error {
            Some(error) => Err(error.clone()),
            None => Ok(record.timeline.clone()),
        }
    }

    /// Every frame, for the log.
    pub fn frames(&self) -> Vec<Recorded> {
        self.record.lock().unwrap().frames.clone()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{EventField, EventPair, Field};

    #[tokio::test]
    async fn a_recorder_that_falls_behind_reports_the_missed_frames() {
        let (sent, frames) = broadcast::channel(2);
        let field = Field { space: 253, offset: 0, size: 8 };
        let on = EventField { field, event: EventID([1; 8]) };
        let pair = EventPair { on_true: on, on_false: on };
        let watch = Watch {
            blocks: Vec::new(),
            detectors: Vec::new(),
            eastward: pair,
            westward: pair,
        };
        for _ in 0..5 {
            let frame = GridConnectFrame::new(0x19100123, vec![0; 6]).unwrap();
            let message = ReceivedMessage { frame, timestamp: std::time::Instant::now() };
            sent.send(message).unwrap();
        }
        drop(sent);
        let record = Arc::new(Mutex::new(Record::default()));
        let listener = Listener::new(watch, NodeID([0; 6]), 0);
        listener.run(frames, record.clone(), Instant::now()).await;
        let error = record.lock().unwrap().error.clone().unwrap().to_string();
        assert_eq!(error, "3 frames were missed");
    }
}
