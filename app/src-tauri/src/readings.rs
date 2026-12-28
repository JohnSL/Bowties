//! Readings of blocks, lamps and signals for one connection (ADR-0021).
//!
//! Owner: backend module. [`ReadingsService`] reads the connection's ordered
//! broadcast and the layout's change announcements, lets the pure rules in
//! `bowties_core::readings` decide each reading, and publishes the whole
//! snapshot through the app-wide [`ReadingsBoard`] as `readings-changed`.
//! It asks the boards it finds about their events, sending only Identify
//! Producer.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bowties_core::layout::state::LayoutState;
use bowties_core::readings::{
    channel_readings, derive_targets, owner_of, BoardLoss, ChannelReading, ProducerState,
    ReadingLedger, ReadingTarget,
};
use bowties_core::node_key::NodeKey;
use lcc_rs::{GridConnectFrame, NodeID, ReceivedMessage, TransportHandle, MTI};
use serde::Serialize;
use tokio::sync::{broadcast, mpsc, watch, RwLock};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::state::AppState;

/// How long changes are gathered before one snapshot is published.
const PUBLISH_WINDOW: Duration = Duration::from_millis(50);

/// The gap between one query and the next.
const ASK_SPACING: Duration = Duration::from_millis(5);

/// How long to wait before asking again after a query could not be sent.
const ASK_RETRY_PAUSE: Duration = Duration::from_secs(1);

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
    /// Where the running service hears of boards lost without a bus frame.
    losses: Option<mpsc::UnboundedSender<(NodeKey, BoardLoss)>>,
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

    /// Tell the running service that a board is gone. For losses Bowties finds
    /// itself; those announced on the bus are heard there.
    pub(crate) fn board_lost(&self, board: NodeKey, loss: BoardLoss) {
        if let Some(losses) = &self.0.lock().unwrap().losses {
            // Fails only once the service has ended, when nothing is held.
            let _ = losses.send((board, loss));
        }
    }

    /// The losses announced from now on. One service listens at a time.
    fn subscribe_losses(&self) -> mpsc::UnboundedReceiver<(NodeKey, BoardLoss)> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.lock().unwrap().losses = Some(tx);
        rx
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
    ledger: ReadingLedger,
    /// What can be heard now; also says which events a lost board's channels use.
    targets: Vec<ReadingTarget>,
    /// Set when a board was forgotten, until the service has acted on it.
    forgot: bool,
    /// Set when a frame showed a board to be on the bus, until the service has
    /// acted on it.
    saw_board: bool,
}

impl BusListener {
    fn new(our_alias: u16) -> Self {
        Self {
            our_alias,
            aliases: HashMap::new(),
            ledger: ReadingLedger::default(),
            targets: Vec::new(),
            forgot: false,
            saw_board: false,
        }
    }

    /// Recover from lost frames: take `aliases` as who is on the bus, and drop
    /// what was heard and asked.
    fn recover(&mut self, aliases: HashMap<u16, [u8; 6]>) {
        self.aliases = aliases
            .into_iter()
            .filter(|(alias, _)| *alias != self.our_alias)
            .map(|(alias, id)| (alias, NodeID::new(id)))
            .collect();
        let boards = self.aliases.values().map(|id| NodeKey::from_node_id(*id));
        self.ledger.reset_after_lag(boards);
    }

    /// Take in one frame. `Some` when it recorded something said about an
    /// event, holding the sender's node ID if its alias has been mapped to one.
    fn hear(&mut self, frame: &GridConnectFrame) -> Option<Option<NodeID>> {
        let (mti, alias) = frame.get_mti().ok()?;
        if alias == self.our_alias {
            return None;
        }
        match mti {
            MTI::AliasMapDefinition | MTI::VerifiedNode | MTI::InitializationComplete => {
                let node_id = NodeID::new(frame.data.get(..6)?.try_into().ok()?);
                self.aliases.insert(alias, node_id);
                let board = NodeKey::from_node_id(node_id);
                if mti == MTI::InitializationComplete {
                    self.ledger.board_restarted(board, &self.targets);
                    self.forgot = true;
                } else {
                    self.ledger.board_found(board);
                    self.saw_board = true;
                }
                None
            }
            MTI::AliasMapReset => {
                let mapped = self.aliases.remove(&alias);
                let named = frame.data.get(..6).and_then(|id| id.try_into().ok()).map(NodeID::new);
                if let Some(node_id) = named.or(mapped) {
                    self.forget(NodeKey::from_node_id(node_id), BoardLoss::Removed);
                }
                None
            }
            MTI::ProducerConsumerEventReport => {
                let event_id = frame.data.get(..8)?.try_into().ok()?;
                let source = self.aliases.get(&alias).copied();
                self.ledger.record_event_report(event_id, source);
                Some(source)
            }
            MTI::ProducerIdentifiedValid => self.hear_answer(frame, alias, ProducerState::Valid),
            MTI::ProducerIdentifiedInvalid => {
                self.hear_answer(frame, alias, ProducerState::Invalid)
            }
            MTI::ProducerIdentifiedUnknown => {
                self.hear_answer(frame, alias, ProducerState::Unknown)
            }
            _ => None,
        }
    }

    /// Forget a board that is gone; it is found again when next heard of.
    fn forget(&mut self, board: NodeKey, loss: BoardLoss) {
        self.ledger.forget_board(board, loss, &self.targets);
        self.forgot = true;
    }

    fn hear_answer(
        &mut self,
        frame: &GridConnectFrame,
        alias: u16,
        state: ProducerState,
    ) -> Option<Option<NodeID>> {
        let event_id = frame.data.get(..8)?.try_into().ok()?;
        let source = self.aliases.get(&alias).copied();
        self.ledger.record_producer_identified(event_id, source, state);
        Some(source)
    }
}

/// A query on its way out, resolving to its event and whether it was queued.
type Query = Pin<Box<dyn Future<Output = ([u8; 8], bool)> + Send>>;

/// Sends Identify Producer, paced, with at most one query on its way.
struct Asker {
    transport: TransportHandle,
    our_alias: u16,
    pending: Option<Query>,
    /// The next query is sent no sooner than this.
    not_before: Instant,
}

impl Asker {
    fn new(transport: TransportHandle, our_alias: u16) -> Self {
        Self { transport, our_alias, pending: None, not_before: Instant::now() }
    }

    fn is_idle(&self) -> bool {
        self.pending.is_none()
    }

    /// Put a query for `event_id` on its way.
    fn ask(&mut self, event_id: [u8; 8]) {
        let transport = self.transport.clone();
        let (our_alias, not_before) = (self.our_alias, self.not_before);
        self.pending = Some(Box::pin(async move {
            tokio::time::sleep_until(not_before).await;
            let sent = match GridConnectFrame::from_mti(
                MTI::IdentifyProducers,
                our_alias,
                event_id.to_vec(),
            ) {
                Ok(frame) => transport.send(&frame).await.is_ok(),
                Err(_) => false,
            };
            (event_id, sent)
        }));
    }

    /// Drop the query on its way, if it has not been sent.
    fn cancel(&mut self) {
        self.pending = None;
    }

    /// Wait for the query on its way to leave: its event, or `None` if it could
    /// not be queued. Never resolves when idle. Safe to drop and call again.
    async fn left(&mut self) -> Option<[u8; 8]> {
        let Some(query) = self.pending.as_mut() else {
            return std::future::pending().await;
        };
        let (event_id, sent) = query.await;
        self.pending = None;
        self.not_before = Instant::now() + if sent { ASK_SPACING } else { ASK_RETRY_PAUSE };
        sent.then_some(event_id)
    }
}

async fn targets_of(layout: &RwLock<Option<LayoutState>>) -> Vec<ReadingTarget> {
    let guard = layout.read().await;
    let Some(layout) = guard.as_ref() else {
        return Vec::new();
    };
    let channels = &layout.effective_channels().channels;
    let facilities = &layout.effective_facilities().facilities;
    // A signal's board is the one its facility record names.
    let signal_boards = facilities
        .iter()
        .filter_map(|facility| facility.block_signals.as_ref())
        .flat_map(|record| &record.signals)
        .filter_map(|signal| NodeKey::parse(&signal.resources.node_key).ok());
    // Built once per board: each is the held tree with its unwritten changes.
    let effective: HashMap<NodeKey, _> = channels
        .iter()
        .filter_map(owner_of)
        .chain(signal_boards)
        .collect::<HashSet<_>>()
        .into_iter()
        .filter_map(|key| Some((key, layout.effective_config_tree(&key)?)))
        .collect();
    derive_targets(
        channels,
        facilities,
        |key| layout.config_tree(key),
        |key| effective.get(key).map(|tree| tree.as_ref()),
    )
}

async fn run(
    transport: TransportHandle,
    mut bus: broadcast::Receiver<ReceivedMessage>,
    mut listener: BusListener,
    layout: Arc<RwLock<Option<LayoutState>>>,
    mut layout_changes: watch::Receiver<u64>,
    mut losses: mpsc::UnboundedReceiver<(NodeKey, BoardLoss)>,
    board: ReadingsBoard,
) {
    let mut targets_stale = true;
    let mut publish_at = Some(Instant::now());
    let mut asker = Asker::new(transport.clone(), listener.our_alias);
    // Set by lost frames: nothing is asked until the backlog has been heard.
    let mut catching_up = false;

    loop {
        catching_up &= !bus.is_empty();
        if std::mem::take(&mut listener.forgot) {
            // A query not yet sent may be for the board that left.
            asker.cancel();
            board.publish(channel_readings(&listener.targets, &listener.ledger));
        }
        if asker.is_idle() && !catching_up {
            if let Some(event_id) = listener.ledger.next_due_event(&listener.targets) {
                asker.ask(event_id);
            }
        }
        tokio::select! {
            received = bus.recv() => match received {
                Ok(msg) => {
                    // Forgetting needs the targets as the layout has them now.
                    if targets_stale || layout_changes.has_changed().unwrap_or(false) {
                        targets_stale = false;
                        listener.targets = targets_of(&layout).await;
                    }
                    let heard = listener.hear(&msg.frame).is_some();
                    // Finding a board changes why its channels have no state.
                    if std::mem::take(&mut listener.saw_board) || heard {
                        publish_at.get_or_insert_with(|| Instant::now() + PUBLISH_WINDOW);
                    }
                }
                // What is still queued is newer than the loss, and is heard next.
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    // A query not yet sent is dropped, so it is never marked asked.
                    asker.cancel();
                    listener.recover(transport.alias_map_snapshot().await);
                    board.publish(channel_readings(&listener.targets, &listener.ledger));
                    catching_up = true;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            Some((lost, loss)) = losses.recv() => {
                if targets_stale || layout_changes.has_changed().unwrap_or(false) {
                    targets_stale = false;
                    listener.targets = targets_of(&layout).await;
                }
                // Frames already waiting are older than the loss: hear them
                // first, so that none of them restores what is forgotten.
                for _ in 0..bus.len() {
                    match bus.try_recv() {
                        Ok(msg) => {
                            listener.hear(&msg.frame);
                        }
                        Err(broadcast::error::TryRecvError::Lagged(_)) => {
                            asker.cancel();
                            listener.recover(transport.alias_map_snapshot().await);
                            catching_up = true;
                        }
                        Err(_) => break,
                    }
                }
                // Publishes at the top of the loop, with what was just heard.
                listener.forget(lost, loss);
            }
            // Waited for here, so that a full send queue never stops listening.
            queued = asker.left() => {
                if let Some(event_id) = queued {
                    listener.ledger.mark_asked(event_id);
                    // An asked event with no answer is now a reason of its own.
                    publish_at.get_or_insert_with(|| Instant::now() + PUBLISH_WINDOW);
                }
            }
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
                    listener.targets = targets_of(&layout).await;
                }
                board.publish(channel_readings(&listener.targets, &listener.ledger));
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
    /// Start listening. The connection's ordered broadcast is subscribed before
    /// this returns, so call it before anything could answer on the bus.
    pub fn start(transport: TransportHandle, our_alias: u16, state: &AppState) -> Self {
        let bus = transport.subscribe_all();
        let task = tokio::spawn(run(
            transport,
            bus,
            BusListener::new(our_alias),
            state.layout_state.clone(),
            // Subscribed here so no change can fall between start and the task.
            state.layout_changes.subscribe(),
            state.readings.subscribe_losses(),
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
    use tokio::sync::mpsc;
    use bowties_core::layout::channels::{
        ChannelBinding, ChannelOwnership, ChannelRole, ChannelsDocument, InformationChannel,
    };
    use bowties_core::layout::facilities::{
        BlockSignalsRecord, FacilitiesDocument, Facility, SignalRecord, SignalResources,
    };
    use bowties_core::layout::io::LayoutDirectoryReadData;
    use bowties_core::layout::manifest::LayoutManifest;
    use bowties_core::layout::state::LayoutState;
    use bowties_core::node_tree::{
        build_node_config_tree, ConfigNode, ConfigValue, LeafType, NodeConfigTree,
    };
    use bowties_core::readings::{ReadingReason, ReadingState, ReadingValue};
    use lcc_rs::cdi::{parser::parse_cdi, EventRole};
    use bowties_core::signaling::{FacilitySignalSettings, SelectedBlock, SignalRun};
    use lcc_rs::transport::mock::MockTransport;
    use std::collections::HashMap;

    const BOARD: &str = "050101010100";
    const BOARD_ID: [u8; 6] = [5, 1, 1, 1, 1, 0];
    const LIT: [u8; 8] = [5, 1, 1, 1, 1, 0, 2, 1];
    const UNLIT: [u8; 8] = [5, 1, 1, 1, 1, 0, 2, 2];
    const OUR_ALIAS: u16 = 0xAAA;
    const ALIAS: u16 = 0x123;
    const NOT_FOUND: ReadingValue = ReadingValue::Reason(ReadingReason::BoardNotFound);
    const OFFLINE: ReadingValue = ReadingValue::Reason(ReadingReason::BoardOffline);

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

    /// A fake connection: inbound frames are injected on the sender, and what is
    /// sent is read from the receiver, which holds `queue` frames.
    pub(crate) fn fake_bus(
        queue: usize,
    ) -> (broadcast::Sender<ReceivedMessage>, mpsc::Receiver<GridConnectFrame>, TransportHandle)
    {
        let (tx, sent) = mpsc::channel(queue);
        let (bus, _) = broadcast::channel(256);
        (bus.clone(), sent, TransportHandle::from_parts(tx, bus, Default::default()))
    }

    /// A layout as loaded from disk with these channels and facilities.
    fn loaded_layout(channels: Vec<InformationChannel>, facilities: Vec<Facility>) -> LayoutState {
        LayoutState::from_loaded(
            std::env::temp_dir().join("bowties_readings"),
            LayoutDirectoryReadData {
                manifest: LayoutManifest::new("id".into(), "t".into(), "t".into()),
                node_snapshots: vec![],
                bowties: Default::default(),
                pending_changes: vec![],
                recovery_occurred: false,
                channels: ChannelsDocument {
                    schema_version: ChannelsDocument::SCHEMA_VERSION.into(),
                    channels,
                },
                facilities: FacilitiesDocument { facilities, ..Default::default() },
                load_warnings: vec![],
                panel_migration: None,
            },
            HashMap::new(),
            HashMap::new(),
        )
    }

    /// A layout with one direct-lamp channel and the board's held tree.
    fn layout() -> LayoutState {
        lamp_layout(1)
    }

    /// The events of lamp row `row` (from 0): on, then off.
    fn lamp_events(row: u8) -> [[u8; 8]; 2] {
        [LIT, UNLIT].map(|mut event| {
            event[6] += row;
            event
        })
    }

    /// A layout with a channel on each of the board's `rows` lamp rows.
    fn lamp_layout(rows: u8) -> LayoutState {
        let lamps = (0..rows).map(|row| InformationChannel {
            id: if row == 0 { "lamp".into() } else { format!("lamp{row}") },
            name: "lamp".into(),
            role: ChannelRole::LampIndicator,
            style: "single-led-direct-lamp".into(),
            ownership: ChannelOwnership::HardwareOwned,
            binding: ChannelBinding::LampRow {
                node_key: BOARD.into(),
                row_ordinal: u32::from(row) + 1,
            },
        });
        let mut layout = loaded_layout(lamps.collect(), vec![]);
        layout.set_config_tree(crate::node_key::NodeKey::parse(BOARD).unwrap(), tree(rows));
        layout
    }

    fn tree(rows: u8) -> NodeConfigTree {
        tree_with(rows.max(2), (0..rows).flat_map(lamp_events))
    }

    /// Fill the event ID fields, in tree order, with `events`.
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

    /// The board's tree with `rows` lamp rows, filled with `events` in order.
    fn tree_with(rows: u8, mut events: impl Iterator<Item = [u8; 8]>) -> NodeConfigTree {
        let cdi = parse_cdi(&format!(
            r#"<cdi><segment space="253" origin="0">
                <name>Direct Lamp Control</name>
                <group replication="{}">
                    <name>Lamp</name><repname>Lamp</repname>
                    <eventid><name>Lamp On</name></eventid>
                    <eventid><name>Lamp Off</name></eventid>
                </group>
            </segment></cdi>"#,
            rows,
        ))
        .expect("CDI parse");
        let mut tree = build_node_config_tree("05.01.01.01.01.00", &cdi);
        set_events(&mut tree.segments[0].children, &mut events);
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
        let (bus, _sent, transport) = fake_bus(64);
        let _service = ReadingsService::start(transport, OUR_ALIAS, &state);

        // Heard before any configuration names the event.
        bus.send(frame(MTI::VerifiedNode, ALIAS, &BOARD_ID)).unwrap();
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

    /// The event of the next query sent, which must be an Identify Producer.
    async fn asked(sent: &mut mpsc::Receiver<GridConnectFrame>) -> [u8; 8] {
        let frame = tokio::time::timeout(Duration::from_secs(1), sent.recv())
            .await
            .expect("a query is sent")
            .unwrap();
        assert_eq!(frame.get_mti().unwrap(), (MTI::IdentifyProducers, OUR_ALIAS));
        frame.data.try_into().unwrap()
    }

    #[tokio::test]
    async fn a_found_boards_events_are_asked_and_its_answers_published() {
        const ROWS: u8 = 16;
        let events: Vec<_> = (0..ROWS).flat_map(lamp_events).collect();
        let state = AppState::new();
        let (bus, mut sent, transport) = fake_bus(64);
        let _service = ReadingsService::start(transport, OUR_ALIAS, &state);

        // The board is heard before the layout is opened.
        bus.send(frame(MTI::VerifiedNode, ALIAS, &BOARD_ID)).unwrap();
        settle().await;
        assert!(sent.try_recv().is_err());

        let started = Instant::now();
        *state.layout_write().await = Some(lamp_layout(ROWS));
        let mut queried = Vec::new();
        for _ in &events {
            let event = asked(&mut sent).await;
            queried.push(event);
            let answer = match events.iter().position(|e| *e == event).unwrap() % 2 {
                0 => MTI::ProducerIdentifiedValid,
                _ => MTI::ProducerIdentifiedInvalid,
            };
            bus.send(frame(answer, ALIAS, &event)).unwrap();
        }
        assert_eq!(queried, events);
        settle().await;
        let lit = ReadingValue::State(ReadingState::Lit);
        assert_eq!(lamp_states(&state.readings.current()), vec![lit; ROWS.into()]);
        assert!(started.elapsed() < Duration::from_secs(2));

        // Seeing the board again asks nothing; a restart asks everything anew.
        bus.send(frame(MTI::AliasMapDefinition, ALIAS, &BOARD_ID)).unwrap();
        settle().await;
        assert!(sent.try_recv().is_err());
        bus.send(frame(MTI::InitializationComplete, ALIAS, &BOARD_ID)).unwrap();
        for event in &events {
            assert_eq!(asked(&mut sent).await, *event);
        }
        settle().await;
        assert!(sent.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_restarted_or_reset_board_is_emptied_and_asked_again() {
        const OTHER_ALIAS: u16 = 0x456;
        let lit = ReadingValue::State(ReadingState::Lit);
        let state = AppState::new();
        *state.layout_write().await = Some(layout());
        let (bus, mut sent, transport) = fake_bus(64);
        let _service = ReadingsService::start(transport, OUR_ALIAS, &state);
        let from_other = || frame(MTI::ProducerConsumerEventReport, OTHER_ALIAS, &LIT);

        // A board first heard of through its startup is asked.
        bus.send(frame(MTI::InitializationComplete, ALIAS, &BOARD_ID)).unwrap();
        assert_eq!([asked(&mut sent).await, asked(&mut sent).await], [LIT, UNLIT]);

        for (lost, returns) in [
            (MTI::InitializationComplete, None),
            (MTI::AliasMapReset, Some(MTI::VerifiedNode)),
            (MTI::AliasMapReset, Some(MTI::AliasMapDefinition)),
        ] {
            // Another node's report on the board's event goes with the board.
            bus.send(from_other()).unwrap();
            settle().await;
            assert_eq!(lamp_states(&state.readings.current()), vec![lit], "{lost:?}");

            bus.send(frame(lost, ALIAS, &BOARD_ID)).unwrap();
            settle().await;
            // A restarted board is still there and asked again; a reset one is not.
            let unanswered = ReadingValue::Reason(ReadingReason::NoAnswer);
            let left = vec![if returns.is_some() { NOT_FOUND } else { unanswered }];
            assert_eq!(lamp_states(&state.readings.current()), left, "{lost:?}");
            if let Some(mti) = returns {
                assert!(sent.try_recv().is_err(), "a board that left is not asked");
                bus.send(frame(mti, ALIAS, &BOARD_ID)).unwrap();
            }
            assert_eq!([asked(&mut sent).await, asked(&mut sent).await], [LIT, UNLIT]);
        }
    }

    #[tokio::test]
    async fn a_board_marked_not_responding_or_removed_is_emptied_and_no_longer_asked() {
        use crate::live_values::{mark_not_responding, remove_board};
        const OTHER_ALIAS: u16 = 0x456;
        let lit = ReadingValue::State(ReadingState::Lit);
        let state = AppState::new();
        *state.layout_write().await = Some(layout());
        let (bus, mut sent, transport) = fake_bus(64);
        let _service = ReadingsService::start(transport, OUR_ALIAS, &state);
        bus.send(frame(MTI::VerifiedNode, ALIAS, &BOARD_ID)).unwrap();
        assert_eq!([asked(&mut sent).await, asked(&mut sent).await], [LIT, UNLIT]);

        let node_id = NodeID::new(BOARD_ID);
        let (_bus, _proxy_sent, proxy_transport) = fake_bus(8);
        let proxy = crate::node_proxy::NodeProxyHandle::Live(
            bowties_core::node_proxy::LiveNodeProxy::spawn(node_id, ALIAS, proxy_transport, OUR_ALIAS),
        );
        let registry = crate::node_registry::NodeRegistry::new();

        // Neither board has live values, so neither call reports any.
        for removed in [false, true] {
            bus.send(frame(MTI::ProducerConsumerEventReport, OTHER_ALIAS, &LIT)).unwrap();
            settle().await;
            assert_eq!(lamp_states(&state.readings.current()), vec![lit], "removed: {removed}");

            if removed {
                assert!(!remove_board(&registry, &node_id, &state.readings).await);
            } else {
                assert!(!mark_not_responding(&proxy, &state.readings).await);
            }
            settle().await;
            let left = lamp_states(&state.readings.current());
            let reason = if removed { NOT_FOUND } else { OFFLINE };
            assert_eq!(left, vec![reason], "removed: {removed}");

            // A board that is gone is not asked, even when the targets change.
            *state.layout_write().await = Some(layout());
            settle().await;
            assert!(sent.try_recv().is_err(), "removed: {removed}");
            bus.send(frame(MTI::VerifiedNode, ALIAS, &BOARD_ID)).unwrap();
            assert_eq!([asked(&mut sent).await, asked(&mut sent).await], [LIT, UNLIT]);
        }
    }

    #[tokio::test]
    async fn a_report_already_queued_when_a_board_is_lost_does_not_bring_its_state_back() {
        let state = AppState::new();
        *state.layout_write().await = Some(layout());
        let (bus, _sent, transport) = fake_bus(64);
        let _service = ReadingsService::start(transport, OUR_ALIAS, &state);
        settle().await;

        let find = || bus.send(frame(MTI::VerifiedNode, ALIAS, &BOARD_ID)).unwrap();
        find();

        // Both are waiting when the service next runs, in either order of notice.
        for attempt in 0..32 {
            bus.send(report(LIT)).unwrap();
            state.readings.board_lost(NodeKey::parse(BOARD).unwrap(), BoardLoss::Removed);
            settle().await;
            let lost = lamp_states(&state.readings.current());
            assert_eq!(lost, vec![NOT_FOUND], "attempt {attempt}");
            // Found again and republished, it holds no state from before.
            find();
            *state.layout_write().await = Some(layout());
            settle().await;
            let found = lamp_states(&state.readings.current());
            assert!(
                found.iter().all(|v| matches!(v, ReadingValue::Reason(r) if *r != ReadingReason::BoardNotFound)),
                "attempt {attempt}: {found:?}",
            );
        }
    }

    #[tokio::test]
    async fn channels_added_or_changed_are_asked_and_a_new_connection_starts_again() {
        let lit = ReadingValue::State(ReadingState::Lit);
        let state = AppState::new();
        *state.layout_write().await = Some(layout());
        let (bus, mut sent, transport) = fake_bus(64);
        let service = ReadingsService::start(transport, OUR_ALIAS, &state);
        let answer = |bus: &broadcast::Sender<ReceivedMessage>, event: [u8; 8]| {
            bus.send(frame(MTI::ProducerIdentifiedValid, ALIAS, &event)).unwrap();
        };
        bus.send(frame(MTI::VerifiedNode, ALIAS, &BOARD_ID)).unwrap();
        assert_eq!([asked(&mut sent).await, asked(&mut sent).await], [LIT, UNLIT]);
        answer(&bus, LIT);

        // A channel added: only its events are new.
        *state.layout_write().await = Some(lamp_layout(2));
        let [on, off] = lamp_events(1);
        assert_eq!([asked(&mut sent).await, asked(&mut sent).await], [on, off]);
        answer(&bus, on);
        settle().await;
        assert_eq!(lamp_states(&state.readings.current()), vec![lit, lit]);

        // A channel changed: its new events are asked and fill it in.
        let changed = lamp_events(5);
        let board = crate::node_key::NodeKey::parse(BOARD).unwrap();
        state
            .layout_write()
            .await
            .as_mut()
            .unwrap()
            .set_config_tree(board, tree_with(2, changed.into_iter().chain(lamp_events(1))));
        assert_eq!([asked(&mut sent).await, asked(&mut sent).await], changed);
        // The changed lamp has no answer yet; the other keeps its state.
        settle().await;
        let unanswered = ReadingValue::Reason(ReadingReason::NoAnswer);
        assert_eq!(lamp_states(&state.readings.current()), vec![unanswered, lit]);
        answer(&bus, changed[0]);
        settle().await;
        assert_eq!(lamp_states(&state.readings.current()), vec![lit, lit]);

        service.stop().await;
        assert!(state.readings.current().readings.is_empty());

        // The next connection holds nothing earlier and asks the boards again.
        *state.layout_write().await = Some(layout());
        let (bus, mut sent, transport) = fake_bus(64);
        let _service = ReadingsService::start(transport, OUR_ALIAS, &state);
        settle().await;
        assert_eq!(lamp_states(&state.readings.current()), vec![NOT_FOUND]);
        assert!(sent.try_recv().is_err());
        bus.send(frame(MTI::VerifiedNode, ALIAS, &BOARD_ID)).unwrap();
        assert_eq!([asked(&mut sent).await, asked(&mut sent).await], [LIT, UNLIT]);
        settle().await;
        let unanswered = lamp_states(&state.readings.current());
        assert!(!unanswered.contains(&lit), "{unanswered:?}");
        answer(&bus, LIT);
        settle().await;
        assert_eq!(lamp_states(&state.readings.current()), vec![lit]);
    }

    #[tokio::test]
    async fn every_gap_between_connecting_and_a_state_publishes_its_reason() {
        let reason = |reason| vec![ReadingValue::Reason(reason)];
        let state = AppState::new();
        let mut unread = layout();
        unread.set_config_tree(NodeKey::parse(BOARD).unwrap(), tree_with(2, std::iter::empty()));
        *state.layout_write().await = Some(unread);
        let (bus, mut sent, transport) = fake_bus(64);
        let _service = ReadingsService::start(transport, OUR_ALIAS, &state);
        let now = || lamp_states(&state.readings.current());
        settle().await;
        assert_eq!(now(), vec![NOT_FOUND]);

        // Finding the board publishes, even when there is nothing to ask.
        bus.send(frame(MTI::VerifiedNode, ALIAS, &BOARD_ID)).unwrap();
        settle().await;
        assert_eq!(now(), reason(ReadingReason::ConfigNotRead));
        assert!(sent.try_recv().is_err());

        *state.layout_write().await = Some(layout());
        assert_eq!([asked(&mut sent).await, asked(&mut sent).await], [LIT, UNLIT]);
        settle().await;
        assert_eq!(now(), reason(ReadingReason::NoAnswer));

        bus.send(frame(MTI::ProducerIdentifiedUnknown, ALIAS, &LIT)).unwrap();
        settle().await;
        assert_eq!(now(), reason(ReadingReason::BoardDoesNotKnow));

        bus.send(frame(MTI::ProducerIdentifiedValid, ALIAS, &LIT)).unwrap();
        settle().await;
        assert_eq!(now(), vec![ReadingValue::State(ReadingState::Lit)]);
    }

    #[tokio::test]
    async fn a_query_waiting_for_the_send_queue_does_not_stop_listening() {
        let state = AppState::new();
        *state.layout_write().await = Some(layout());
        let (bus, mut sent, transport) = fake_bus(1);
        let _service = ReadingsService::start(transport, OUR_ALIAS, &state);
        bus.send(frame(MTI::AliasMapDefinition, ALIAS, &BOARD_ID)).unwrap();
        settle().await;

        // The first query fills the queue, so the second cannot be sent yet.
        bus.send(report(LIT)).unwrap();
        settle().await;
        let lit = ReadingValue::State(ReadingState::Lit);
        assert_eq!(lamp_states(&state.readings.current()), vec![lit]);

        assert_eq!(asked(&mut sent).await, LIT);
        assert_eq!(asked(&mut sent).await, UNLIT);
    }

    const STOP: [u8; 8] = [5, 1, 1, 1, 1, 0, 3, 1];
    const APPROACH: [u8; 8] = [5, 1, 1, 1, 1, 0, 3, 2];
    const CLEAR: [u8; 8] = [5, 1, 1, 1, 1, 0, 3, 3];

    /// A signal board's tree: mast 1 has Stop, Approach and Clear events.
    fn signal_tree() -> NodeConfigTree {
        let cdi = parse_cdi(
            r#"<cdi><segment space="253" origin="0">
                <name>Rule to Aspect</name>
                <group replication="2">
                    <name>Mast</name><repname>Mast</repname>
                    <int size="1"><name>Mast Processing</name></int>
                    <eventid><name>Link Address</name></eventid>
                    <group replication="3">
                        <name>Rule</name><repname>Rule</repname>
                        <eventid><name>set aspect</name></eventid>
                    </group>
                </group>
            </segment></cdi>"#,
        )
        .expect("CDI parse");
        let mut tree = build_node_config_tree("05.01.01.01.01.00", &cdi);
        let link = [5, 1, 1, 1, 1, 0, 3, 0];
        set_events(&mut tree.segments[0].children, &mut [link, STOP, APPROACH, CLEAR].into_iter());
        tree
    }

    /// Automatic Block Signals on two blocks: `sig` on mast 1 of the board,
    /// followed by a second signal, so it has an Approach.
    fn block_signals() -> Facility {
        let block = |n: u32| SelectedBlock {
            block_id: format!("blk-{n}"),
            name: format!("Block {n}"),
            joined_to_previous: false,
            turnouts: vec![],
        };
        let signal = |n: u32, channel_id: &str| SignalRecord {
            signal_id: format!("s{n}"),
            name: format!("Signal {n}"),
            run: SignalRun::WithList,
            protected_block: format!("blk-{n}"),
            channel_id: channel_id.into(),
            resources: SignalResources {
                node_key: BOARD.into(),
                mast: n,
                track_circuits: vec![],
            },
        };
        Facility {
            facility_id: "abs".into(),
            template_id: "automatic-block-signals".into(),
            name: "ABS".into(),
            slot_bindings: Default::default(),
            block_signals: Some(BlockSignalsRecord {
                direction: Default::default(),
                movements: Default::default(),
                entrance_end: Default::default(),
                exit_end: Default::default(),
                blocks: vec![block(1), block(2)],
                settings: FacilitySignalSettings {
                    aspects: 3,
                    turnout_not_lined: Default::default(),
                    approach_lighting: Default::default(),
                    signal_type: Default::default(),
                },
                signals: vec![signal(1, "sig"), signal(2, "sig-2")],
            }),
            panel: None,
        }
    }

    /// A layout with one signal channel, its board's tree and `facilities`. The
    /// channel names another board: the facility record says where the signal is.
    fn signal_layout(facilities: Vec<Facility>) -> LayoutState {
        let channel = InformationChannel {
            id: "sig".into(),
            name: "signal".into(),
            role: ChannelRole::SignalIndication,
            style: "signal".into(),
            ownership: ChannelOwnership::HardwareOwned,
            binding: ChannelBinding::SignalLccOutputs { node_key: "050101010101".into() },
        };
        let mut layout = loaded_layout(vec![channel], facilities);
        layout.set_config_tree(NodeKey::parse(BOARD).unwrap(), signal_tree());
        layout
    }

    #[tokio::test]
    async fn a_saved_signals_aspect_events_are_asked_and_its_aspect_published() {
        use ReadingState::{Approach, Clear, Stop};
        let state = AppState::new();
        *state.layout_write().await = Some(signal_layout(vec![]));
        let (bus, mut sent, transport) = fake_bus(64);
        let _service = ReadingsService::start(transport, OUR_ALIAS, &state);
        let now = || lamp_states(&state.readings.current());
        bus.send(frame(MTI::VerifiedNode, ALIAS, &BOARD_ID)).unwrap();
        settle().await;
        assert!(sent.try_recv().is_err());

        // The facility is added while connected.
        *state.layout_write().await = Some(signal_layout(vec![block_signals()]));
        let mut queried = Vec::new();
        for _ in 0..3 {
            queried.push(asked(&mut sent).await);
        }
        queried.sort();
        assert_eq!(queried, [STOP, APPROACH, CLEAR]);

        bus.send(frame(MTI::ProducerIdentifiedValid, ALIAS, &STOP)).unwrap();
        settle().await;
        assert_eq!(now(), vec![ReadingValue::State(Stop)]);
        assert!(state.readings.current().readings[0].appearance_current);
        for (event, aspect) in [(APPROACH, Approach), (CLEAR, Clear), (STOP, Stop)] {
            bus.send(report(event)).unwrap();
            settle().await;
            assert_eq!(now(), vec![ReadingValue::State(aspect)]);
        }
    }

    /// The events of the Identify Producers sent since the first `skip` frames.
    fn queried(transport: &MockTransport, skip: usize) -> Vec<[u8; 8]> {
        transport.get_sent_frames()[skip..]
            .iter()
            .map(|text| {
                let frame = GridConnectFrame::parse(text).unwrap();
                assert_eq!(frame.get_mti().unwrap(), (MTI::IdentifyProducers, OUR_ALIAS));
                frame.data.try_into().unwrap()
            })
            .collect()
    }

    /// Keep the service busy reloading targets while `arrives` reaches the
    /// transport, then overrun the broadcast so the service never receives it.
    async fn lose_frames(state: &AppState, handle: &TransportHandle, arrives: impl FnOnce()) {
        // Announce a change, then take the lock before the service reloads.
        *state.layout_write().await = Some(layout());
        let guard = state.layout_write().await;
        settle().await;
        arrives();
        settle().await;
        for _ in 0..3000 {
            let filler = frame(MTI::ProducerConsumerEventReport, OUR_ALIAS, &LIT);
            let _ = handle.all_tx_clone().send(filler);
        }
        drop(guard);
        settle().await;
    }

    #[tokio::test]
    async fn lost_frames_empty_the_readings_and_every_known_board_is_asked_again() {
        let mut transport = MockTransport::new();
        let mut actor = lcc_rs::TransportActor::new(Box::new(transport.clone()));
        let handle = actor.handle();
        let state = AppState::new();
        *state.layout_write().await = Some(layout());
        let recorder = Arc::new(Recorder::default());
        state.readings.set_emitter(recorder.clone());
        let _service = ReadingsService::start(handle.clone(), OUR_ALIAS, &state);
        settle().await;

        // The board's only identity frame is lost in the gap.
        let identity = frame(MTI::AliasMapDefinition, ALIAS, &BOARD_ID).frame.to_string();
        lose_frames(&state, &handle, || transport.add_receive_frame(identity)).await;
        assert_eq!(queried(&transport, 0), vec![LIT, UNLIT]);

        transport.add_receive_frame(report(LIT).frame.to_string());
        settle().await;
        let lit = ReadingValue::State(ReadingState::Lit);
        assert_eq!(lamp_states(&state.readings.current()), vec![lit]);

        // Losing frames drops what was heard and asks once more.
        let published = recorder.seen().len();
        lose_frames(&state, &handle, || {}).await;
        assert!(recorder.seen()[published].readings.is_empty());
        assert_eq!(queried(&transport, 2), vec![LIT, UNLIT]);

        actor.shutdown().await;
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
