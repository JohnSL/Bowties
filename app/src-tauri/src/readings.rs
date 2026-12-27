//! Readings of blocks and lamps for one connection (ADR-0021).
//!
//! Owner: backend module. [`ReadingsService`] reads the connection's ordered
//! broadcast and the layout's change announcements, lets the pure rules in
//! `bowties_core::readings` decide each reading, and publishes the whole
//! snapshot through the app-wide [`ReadingsBoard`] as `readings-changed`.
//! It sends nothing on the bus.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bowties_core::layout::state::LayoutState;
use bowties_core::readings::{
    channel_readings, derive_targets, ChannelReading, ReadingTarget, ReportLedger,
};
use lcc_rs::{GridConnectFrame, NodeID, ReceivedMessage, MTI};
use serde::Serialize;
use tokio::sync::{broadcast, watch, RwLock};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::state::AppState;

/// How long changes are gathered before one snapshot is published.
const PUBLISH_WINDOW: Duration = Duration::from_millis(50);

/// Every reading there is, numbered so the frontend can keep the latest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingsSnapshot {
    pub sequence: u64,
    pub readings: Vec<ChannelReading>,
}

/// Receives each published snapshot.
pub trait ReadingsEmitter: Send + Sync {
    fn readings_changed(&self, snapshot: &ReadingsSnapshot);
}

/// Emits `readings-changed` on the Tauri app.
pub struct TauriReadingsEmitter(pub tauri::AppHandle);

impl ReadingsEmitter for TauriReadingsEmitter {
    fn readings_changed(&self, snapshot: &ReadingsSnapshot) {
        use tauri::Emitter;
        let _ = self.0.emit("readings-changed", snapshot);
    }
}

#[derive(Default)]
struct Board {
    snapshot: ReadingsSnapshot,
    emitter: Option<Arc<dyn ReadingsEmitter>>,
}

impl Board {
    fn replace(&mut self, readings: Vec<ChannelReading>) {
        self.snapshot = ReadingsSnapshot { sequence: self.snapshot.sequence + 1, readings };
        if let Some(emitter) = &self.emitter {
            // Emitted under the lock so snapshots leave in sequence order.
            emitter.readings_changed(&self.snapshot);
        }
    }
}

/// The published snapshot and its sequence counter. App-wide: cloned with
/// `AppState` and kept across connections.
#[derive(Clone, Default)]
pub struct ReadingsBoard(Arc<Mutex<Board>>);

impl ReadingsBoard {
    /// Install the emitter. Until then snapshots are kept but not announced.
    pub fn set_emitter(&self, emitter: Arc<dyn ReadingsEmitter>) {
        self.0.lock().unwrap().emitter = Some(emitter);
    }

    /// The latest published snapshot.
    pub fn current(&self) -> ReadingsSnapshot {
        self.0.lock().unwrap().snapshot.clone()
    }

    /// Publish `readings` if they differ from the latest snapshot.
    pub(crate) fn publish(&self, readings: Vec<ChannelReading>) {
        let mut board = self.0.lock().unwrap();
        if board.snapshot.readings != readings {
            board.replace(readings);
        }
    }

    /// Announce that the connection ended: always a new, empty snapshot.
    fn publish_disconnected(&self) {
        self.0.lock().unwrap().replace(Vec::new());
    }
}

/// What the connection has said, taken frame by frame in arrival order.
struct BusListener {
    our_alias: u16,
    aliases: HashMap<u16, NodeID>,
    ledger: ReportLedger,
}

impl BusListener {
    fn new(our_alias: u16) -> Self {
        Self { our_alias, aliases: HashMap::new(), ledger: ReportLedger::default() }
    }

    /// Take in one frame. `Some` when it recorded an event report, holding the
    /// sender's node ID if its alias has been mapped to one.
    fn hear(&mut self, frame: &GridConnectFrame) -> Option<Option<NodeID>> {
        let (mti, alias) = frame.get_mti().ok()?;
        if alias == self.our_alias {
            return None;
        }
        match mti {
            MTI::AliasMapDefinition | MTI::VerifiedNode | MTI::InitializationComplete => {
                let node_id = frame.data.get(..6)?.try_into().ok()?;
                self.aliases.insert(alias, NodeID::new(node_id));
                None
            }
            MTI::AliasMapReset => {
                self.aliases.remove(&alias);
                None
            }
            MTI::ProducerConsumerEventReport => {
                let event_id = frame.data.get(..8)?.try_into().ok()?;
                let source = self.aliases.get(&alias).copied();
                self.ledger.record_event_report(event_id, source);
                Some(source)
            }
            _ => None,
        }
    }
}

async fn targets_of(layout: &RwLock<Option<LayoutState>>) -> Vec<ReadingTarget> {
    match layout.read().await.as_ref() {
        Some(layout) => derive_targets(&layout.effective_channels().channels, |key| {
            layout.config_tree(key)
        }),
        None => Vec::new(),
    }
}

async fn run(
    mut bus: broadcast::Receiver<ReceivedMessage>,
    mut listener: BusListener,
    layout: Arc<RwLock<Option<LayoutState>>>,
    mut layout_changes: watch::Receiver<u64>,
    board: ReadingsBoard,
) {
    let mut targets = Vec::new();
    let mut targets_stale = true;
    let mut bus_open = true;
    let mut publish_at = Some(Instant::now());

    loop {
        tokio::select! {
            received = bus.recv(), if bus_open => match received {
                Ok(msg) => {
                    if listener.hear(&msg.frame).is_some() {
                        publish_at.get_or_insert_with(|| Instant::now() + PUBLISH_WINDOW);
                    }
                }
                // Recovering the lost frames is Spec 025 S2.
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => bus_open = false,
            },
            changed = layout_changes.changed() => {
                if changed.is_err() {
                    break;
                }
                targets_stale = true;
                publish_at.get_or_insert_with(|| Instant::now() + PUBLISH_WINDOW);
            }
            _ = tokio::time::sleep_until(publish_at.unwrap_or_else(Instant::now)),
                if publish_at.is_some() =>
            {
                publish_at = None;
                if targets_stale {
                    targets_stale = false;
                    targets = targets_of(&layout).await;
                }
                board.publish(channel_readings(&targets, &listener.ledger));
            }
        }
    }
}

/// The running readings task of one connection.
pub struct ReadingsService {
    task: JoinHandle<()>,
    board: ReadingsBoard,
}

impl ReadingsService {
    /// Start listening. `bus` must be the connection's `subscribe_all` stream,
    /// subscribed before anything could answer on it.
    pub fn start(
        bus: broadcast::Receiver<ReceivedMessage>,
        our_alias: u16,
        state: &AppState,
    ) -> Self {
        let task = tokio::spawn(run(
            bus,
            BusListener::new(our_alias),
            state.layout_state.clone(),
            // Subscribed here so no change can fall between start and the task.
            state.layout_changes.subscribe(),
            state.readings.clone(),
        ));
        Self { task, board: state.readings.clone() }
    }

    /// End the service and publish the empty snapshot. The task has finished
    /// before that snapshot, so no stale one can follow it.
    pub async fn stop(mut self) {
        self.task.abort();
        let _ = (&mut self.task).await;
        self.board.publish_disconnected();
    }
}

impl Drop for ReadingsService {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::state::AppState;
    use bowties_core::layout::channels::{
        ChannelBinding, ChannelOwnership, ChannelRole, ChannelsDocument, InformationChannel,
    };
    use bowties_core::layout::io::LayoutDirectoryReadData;
    use bowties_core::layout::manifest::LayoutManifest;
    use bowties_core::layout::state::LayoutState;
    use bowties_core::node_tree::{
        build_node_config_tree, ConfigNode, ConfigValue, LeafType, NodeConfigTree,
    };
    use bowties_core::readings::{ReadingState, ReadingValue};
    use lcc_rs::cdi::{parser::parse_cdi, EventRole};
    use std::collections::HashMap;

    const BOARD: &str = "050101010100";
    const BOARD_ID: [u8; 6] = [5, 1, 1, 1, 1, 0];
    const LIT: [u8; 8] = [5, 1, 1, 1, 1, 0, 2, 1];
    const UNLIT: [u8; 8] = [5, 1, 1, 1, 1, 0, 2, 2];
    const OUR_ALIAS: u16 = 0xAAA;
    const ALIAS: u16 = 0x123;

    #[derive(Default)]
    pub(crate) struct Recorder(Mutex<Vec<ReadingsSnapshot>>);

    impl ReadingsEmitter for Recorder {
        fn readings_changed(&self, snapshot: &ReadingsSnapshot) {
            self.0.lock().unwrap().push(snapshot.clone());
        }
    }

    impl Recorder {
        pub(crate) fn seen(&self) -> Vec<ReadingsSnapshot> {
            self.0.lock().unwrap().clone()
        }
    }

    pub(crate) fn frame(mti: MTI, alias: u16, data: &[u8]) -> ReceivedMessage {
        ReceivedMessage {
            frame: GridConnectFrame::from_mti(mti, alias, data.to_vec()).unwrap(),
            timestamp: std::time::Instant::now(),
        }
    }

    fn report(event: [u8; 8]) -> ReceivedMessage {
        frame(MTI::ProducerConsumerEventReport, ALIAS, &event)
    }

    /// A layout with one direct-lamp channel and the board's held tree.
    fn layout() -> LayoutState {
        let lamp = InformationChannel {
            id: "lamp".into(),
            name: "lamp".into(),
            role: ChannelRole::LampIndicator,
            style: "single-led-direct-lamp".into(),
            ownership: ChannelOwnership::HardwareOwned,
            binding: ChannelBinding::LampRow { node_key: BOARD.into(), row_ordinal: 1 },
        };
        let mut layout = LayoutState::from_loaded(
            std::env::temp_dir().join("bowties_readings"),
            LayoutDirectoryReadData {
                manifest: LayoutManifest::new("id".into(), "t".into(), "t".into()),
                node_snapshots: vec![],
                bowties: Default::default(),
                pending_changes: vec![],
                recovery_occurred: false,
                channels: ChannelsDocument {
                    schema_version: ChannelsDocument::SCHEMA_VERSION.into(),
                    channels: vec![lamp],
                },
                facilities: Default::default(),
                load_warnings: vec![],
                panel_migration: None,
            },
            HashMap::new(),
            HashMap::new(),
        );
        layout.set_config_tree(crate::node_key::NodeKey::parse(BOARD).unwrap(), tree());
        layout
    }

    fn tree() -> NodeConfigTree {
        fn set_events(children: &mut [ConfigNode], events: &mut impl Iterator<Item = [u8; 8]>) {
            for child in children {
                match child {
                    ConfigNode::Group(group) => set_events(&mut group.children, events),
                    ConfigNode::Leaf(leaf) if leaf.element_type == LeafType::EventId => {
                        leaf.event_role = Some(EventRole::Consumer);
                        leaf.value = events.next().map(|bytes| ConfigValue::EventId {
                            bytes,
                            hex: lcc_rs::EventID::new(bytes).to_canonical(),
                        });
                    }
                    ConfigNode::Leaf(_) => {}
                }
            }
        }
        let cdi = parse_cdi(
            r#"<cdi><segment space="253" origin="0">
                <name>Direct Lamp Control</name>
                <group replication="2">
                    <name>Lamp</name><repname>Lamp</repname>
                    <eventid><name>Lamp On</name></eventid>
                    <eventid><name>Lamp Off</name></eventid>
                </group>
            </segment></cdi>"#,
        )
        .expect("CDI parse");
        let mut tree = build_node_config_tree("05.01.01.01.01.00", &cdi);
        set_events(&mut tree.segments[0].children, &mut [LIT, UNLIT].into_iter());
        tree
    }

    /// Longer than the publish window, so anything pending has been published.
    pub(crate) async fn settle() {
        tokio::time::sleep(PUBLISH_WINDOW * 4).await;
    }

    fn lamp_states(snapshot: &ReadingsSnapshot) -> Vec<ReadingValue> {
        snapshot.readings.iter().map(|r| r.value).collect()
    }

    #[tokio::test]
    async fn readings_heard_on_the_connection_are_published_as_whole_snapshots() {
        let lit = ReadingValue::State(ReadingState::Lit);
        let unlit = ReadingValue::State(ReadingState::Unlit);
        let state = AppState::new();
        let recorder = Arc::new(Recorder::default());
        state.readings.set_emitter(recorder.clone());
        let (bus, rx) = broadcast::channel(64);
        let _service = ReadingsService::start(rx, OUR_ALIAS, &state);

        // Heard before any configuration names the event.
        bus.send(report(LIT)).unwrap();
        settle().await;
        assert!(recorder.seen().is_empty());

        *state.layout_write().await = Some(layout());
        settle().await;
        let seen = recorder.seen();
        assert_eq!(seen.len(), 1);
        assert_eq!((seen[0].sequence, lamp_states(&seen[0])), (1, vec![lit]));

        // A burst is one publish. Our own echoes and short frames are ignored.
        for event in [UNLIT, LIT, UNLIT] {
            bus.send(report(event)).unwrap();
        }
        bus.send(frame(MTI::ProducerConsumerEventReport, OUR_ALIAS, &LIT)).unwrap();
        bus.send(frame(MTI::ProducerConsumerEventReport, ALIAS, &LIT[..6])).unwrap();
        settle().await;
        let seen = recorder.seen();
        assert_eq!(seen.len(), 2);
        assert_eq!((seen[1].sequence, lamp_states(&seen[1])), (2, vec![unlit]));

        // No change, no publish.
        bus.send(report(UNLIT)).unwrap();
        settle().await;
        assert_eq!(recorder.seen().len(), 2);

        // A layout change publishes, and never clears what was heard.
        *state.layout_write().await = None;
        settle().await;
        *state.layout_write().await = Some(layout());
        settle().await;
        let seen = recorder.seen();
        assert_eq!(seen.len(), 4);
        assert!(seen[2].readings.is_empty());
        assert_eq!((seen[3].sequence, lamp_states(&seen[3])), (4, vec![unlit]));
        assert_eq!(state.readings.current(), seen[3]);
        assert_eq!(
            serde_json::to_value(&seen[3]).unwrap(),
            serde_json::json!({
                "sequence": 4,
                "readings": [{ "channelId": "lamp", "state": "unlit", "appearanceCurrent": true }],
            }),
        );
    }

    #[test]
    fn a_report_carries_its_senders_node_id_while_the_alias_is_known() {
        let mut bus = BusListener::new(OUR_ALIAS);
        let source = |bus: &mut BusListener| bus.hear(&report(LIT).frame).unwrap();

        assert_eq!(source(&mut bus), None);
        for mti in [MTI::AliasMapDefinition, MTI::VerifiedNode, MTI::InitializationComplete] {
            assert!(bus.hear(&frame(mti, ALIAS, &BOARD_ID).frame).is_none());
            assert_eq!(source(&mut bus), Some(NodeID::new(BOARD_ID)), "{mti:?}");
            bus.hear(&frame(MTI::AliasMapReset, ALIAS, &BOARD_ID).frame);
            assert_eq!(source(&mut bus), None, "reset after {mti:?}");
        }
    }
}
