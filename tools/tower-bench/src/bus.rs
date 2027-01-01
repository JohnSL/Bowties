//! The Tower as seen over lcc-rs.

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bowties_core::layout::types::{AdapterType, ConnectionConfig, FlowControl};
use lcc_rs::transport::TcpTransport;
use lcc_rs::{
    EventID, FrameEncoding, GridConnectAsyncTransport, GridConnectFrame, LccConnection,
    LccTransport, MemoryConfigCmd, NodeID, PeerSessionHandle, PeerSessionRegistry,
    ReceivedMessage, SerialFlowControl, SlcanSerialTransport, TransportHandle, MTI,
};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio::time::{timeout_at, Instant};

use crate::layout::{BlockEvents, EventPair, Field};
use crate::record::Recorder;

/// The bench's own node ID, not the one the Bowties app uses, so both can be on
/// the bus.
const OUR_NODE_ID: NodeID = NodeID([0x05, 0x01, 0x01, 0x01, 0xA2, 0xFE]);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct BusError(pub(crate) String);

/// The events a run is recorded from.
#[derive(Debug, Clone)]
pub struct Watch {
    /// Each block's events, faked or a detector's.
    pub blocks: Vec<BlockEvents>,
    /// Events a detector can be asked about, by block. Empty when faking.
    pub detectors: Vec<BlockEvents>,
    pub eastward: EventPair,
    pub westward: EventPair,
}

/// An adapter needs a moment after its port opens before it takes frames.
const SETTLE: Duration = Duration::from_millis(200);
const ECHO: Duration = Duration::from_secs(2);
const ANSWER: Duration = Duration::from_secs(2);
const REBOOT: Duration = Duration::from_secs(10);
const UPDATE_SETTLE: Duration = Duration::from_secs(1);
/// For the Tower's session to hear of its new alias before it is used.
const ALIAS_SETTLE: Duration = Duration::from_millis(100);
const MEMORY_TIMEOUT_MS: u64 = 3000;
const CHUNK: u32 = 64;
const DEFAULT_TCP_PORT: u16 = 12021;
const DEFAULT_GRIDCONNECT_BAUD: u32 = 57600;
const DEFAULT_SLCAN_BAUD: u32 = 115_200;
/// Initialization Complete from a node with the simple protocol subset.
const SIMPLE_INITIALIZATION_COMPLETE: u32 = 0x19101;

/// A connection to the bus and the Tower on it.
pub struct TowerBus {
    connection: Arc<tokio::sync::Mutex<LccConnection>>,
    handle: TransportHandle,
    registry: Arc<PeerSessionRegistry>,
    our_alias: u16,
    tower: NodeID,
    /// The Tower takes a new alias whenever it restarts.
    tower_alias: Arc<AtomicU16>,
    tracker: JoinHandle<()>,
}

impl TowerBus {
    /// Opens the layout's connection and finds the Tower.
    pub async fn connect(config: &ConnectionConfig, tower: NodeID) -> Result<Self, BusError> {
        Self::over(open(config).await?, tower).await
    }

    /// Finds the Tower over a transport already open.
    pub async fn over(transport: Box<dyn LccTransport>, tower: NodeID) -> Result<Self, BusError> {
        let connection =
            LccConnection::connect_with_dispatcher_and_transport(transport, OUR_NODE_ID)
                .await
                .map_err(failed("cannot join the bus"))?;
        let (handle, our_alias) = {
            let mut joined = connection.lock().await;
            joined.start_responding_to_queries().map_err(failed("cannot join the bus"))?;
            let handle = joined.transport_handle().cloned();
            let handle = handle.ok_or_else(|| BusError("the connection has closed".into()))?;
            (handle, joined.our_alias().value())
        };
        let registry = PeerSessionRegistry::new(handle.clone(), our_alias);
        let tower_alias = Arc::new(AtomicU16::new(0));
        let tracker = tokio::spawn(track(handle.subscribe_all(), tower, tower_alias.clone()));
        let bus = TowerBus { connection, handle, registry, our_alias, tower, tower_alias, tracker };
        match bus.find().await {
            Ok(()) => Ok(bus),
            Err(error) => {
                bus.close().await;
                Err(error)
            }
        }
    }

    async fn find(&self) -> Result<(), BusError> {
        let mut frames = self.handle.subscribe_all();
        let verify = self.frame(MTI::VerifyNodeGlobal, self.tower.as_bytes())?;
        self.send(&[verify]).await?;
        let deadline = Instant::now() + ANSWER;
        loop {
            let Some(frame) = next_by(&mut frames, deadline).await? else {
                return Err(BusError(format!("the Tower {} did not answer", self.tower)));
            };
            if mti(&frame) == MTI::VerifiedNode.value() && frame.data == self.tower.as_bytes() {
                self.tower_alias.store(frame.source_alias(), Ordering::SeqCst);
                break;
            }
        }
        self.session().await.map(|_| ())
    }

    async fn session(&self) -> Result<PeerSessionHandle, BusError> {
        // The registry makes it from the same reply, on its own task.
        for _ in 0..50 {
            if let Some(session) = self.registry.get(self.tower).await {
                return Ok(session);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Err(BusError(format!("no session for the Tower {}", self.tower)))
    }

    pub(crate) fn tower(&self) -> NodeID {
        self.tower
    }

    /// The whole of a field.
    pub async fn read(&self, field: Field) -> Result<Vec<u8>, BusError> {
        let session = self.session().await?;
        let mut bytes = Vec::new();
        for start in (0..field.size).step_by(CHUNK as usize) {
            let address = field.offset + start;
            let count = (field.size - start).min(CHUNK) as u8;
            let what = format!("cannot read {count} bytes at {address:#X}");
            let (data, _) = session
                .read_memory(field.space, address, count, MEMORY_TIMEOUT_MS)
                .await
                .map_err(failed(&what))?;
            if data.len() != usize::from(count) {
                return Err(BusError(format!("{what}: the Tower sent {}", data.len())));
            }
            bytes.extend(data);
        }
        Ok(bytes)
    }

    /// Writes `bytes` at the start of a field.
    pub async fn write(&self, field: Field, bytes: &[u8]) -> Result<(), BusError> {
        let what = format!("cannot write at {:#X}", field.offset);
        if bytes.len() > field.size as usize {
            return Err(BusError(format!("{what}: {} bytes do not fit", bytes.len())));
        }
        self.session()
            .await?
            .write_memory(field.space, field.offset, bytes.to_vec(), MEMORY_TIMEOUT_MS)
            .await
            .map_err(failed(&what))
    }

    /// Reboots the Tower, which keeps its configuration, and waits for it to
    /// come back. Gives the frames that follow.
    pub async fn reboot(&self) -> Result<Frames, BusError> {
        // A Tower still restarting would not hear the command, and its own
        // announcement would pass for the answer to it.
        let deadline = Instant::now() + REBOOT;
        while self.find().await.is_err() {
            if Instant::now() >= deadline {
                return Err(BusError(
                    "the Tower did not come back: it is not answering before the reboot".into(),
                ));
            }
        }
        let mut frames = self.handle.subscribe_all();
        let alias = self.tower_alias.load(Ordering::SeqCst);
        let command = MemoryConfigCmd::build_reboot(self.our_alias, alias)
            .map_err(failed("cannot build the reboot"))?;
        self.send(&command).await?;
        let deadline = Instant::now() + REBOOT;
        loop {
            let Some(frame) = next_by(&mut frames, deadline).await? else {
                return Err(BusError("the Tower did not come back from its reboot".into()));
            };
            if initialized(&frame) && frame.data == self.tower.as_bytes() {
                self.tower_alias.store(frame.source_alias(), Ordering::SeqCst);
                break;
            }
        }
        tokio::time::sleep(ALIAS_SETTLE).await;
        Ok(Frames(frames))
    }

    pub async fn send_event(&self, event: EventID) -> Result<(), BusError> {
        let report = self.frame(MTI::ProducerConsumerEventReport, &event.0)?;
        self.send(&[report]).await
    }

    /// Asks the Tower for its outputs. The answers reach the recorder.
    pub async fn ask_outputs(&self, watch: &Watch) -> Result<(), BusError> {
        for pair in [watch.eastward, watch.westward] {
            for field in [pair.on_true, pair.on_false] {
                let ask = self.frame(MTI::IdentifyProducers, &field.event.0)?;
                self.send(&[ask]).await?;
            }
        }
        Ok(())
    }

    /// Asks each block's detector what it sees. The answers reach the recorder.
    pub async fn ask_detectors(&self, watch: &Watch) -> Result<(), BusError> {
        for block in &watch.detectors {
            for event in [block.clear, block.occupied] {
                let ask = self.frame(MTI::IdentifyProducers, &event.0)?;
                self.send(&[ask]).await?;
            }
        }
        Ok(())
    }

    /// Tells the Tower its configuration has been written, as Bowties and JMRI
    /// do. A board may restart itself on hearing it.
    pub(crate) async fn update_complete(&self) -> Result<(), BusError> {
        let alias = self.tower_alias.load(Ordering::SeqCst);
        let command = MemoryConfigCmd::build_update_complete(self.our_alias, alias)
            .map_err(failed("cannot build the update"))?;
        self.send(&command).await?;
        tokio::time::sleep(UPDATE_SETTLE).await;
        Ok(())
    }

    pub fn record(&self, watch: Watch) -> Recorder {
        let alias = self.tower_alias.load(Ordering::SeqCst);
        Recorder::start(&self.handle, watch, self.tower, alias)
    }

    /// Leaves the bus and releases the port.
    pub async fn close(self) {
        self.tracker.abort();
        let _ = self.tracker.await;
        self.registry.shutdown().await;
        let mut connection = self.connection.lock().await;
        connection.shutdown_responders().await;
        let _ = connection.close().await;
    }

    fn frame(&self, mti: MTI, data: &[u8]) -> Result<GridConnectFrame, BusError> {
        GridConnectFrame::from_mti(mti, self.our_alias, data.to_vec())
            .map_err(failed("cannot build a frame"))
    }

    /// Sends frames, and returns once each has been written.
    async fn send(&self, frames: &[GridConnectFrame]) -> Result<(), BusError> {
        for frame in frames {
            let mut written = self.handle.subscribe_all();
            self.handle.send(frame).await.map_err(failed("cannot send"))?;
            let deadline = Instant::now() + ECHO;
            loop {
                match next_by(&mut written, deadline).await? {
                    Some(seen) if seen == *frame => break,
                    Some(_) => {}
                    None => return Err(BusError("a frame was not sent".into())),
                }
            }
        }
        Ok(())
    }
}

async fn open(config: &ConnectionConfig) -> Result<Box<dyn LccTransport>, BusError> {
    let serial_port = || {
        config
            .serial_port
            .as_deref()
            .ok_or_else(|| BusError(format!("connection '{}' has no serial port", config.name)))
    };
    let flow = match config.flow_control {
        FlowControl::None => SerialFlowControl::None,
        FlowControl::RtsCts => SerialFlowControl::Hardware,
        FlowControl::XonXoff => SerialFlowControl::Software,
    };
    let cannot = failed("cannot open the connection");
    let transport: Box<dyn LccTransport> = match config.adapter_type {
        AdapterType::Tcp => {
            let host = config.host.as_deref().unwrap_or("localhost");
            let port = config.port.unwrap_or(DEFAULT_TCP_PORT);
            return Ok(Box::new(TcpTransport::connect(host, port).await.map_err(cannot)?));
        }
        AdapterType::GridConnectSerial | AdapterType::MergGridConnectSerial => {
            let encoding = if config.adapter_type == AdapterType::GridConnectSerial {
                FrameEncoding::Standard
            } else {
                FrameEncoding::MergCanRs
            };
            let baud = config.baud_rate.unwrap_or(DEFAULT_GRIDCONNECT_BAUD);
            let port = serial_port()?;
            Box::new(
                GridConnectAsyncTransport::open(port, baud, flow, encoding)
                    .await
                    .map_err(cannot)?,
            )
        }
        AdapterType::SlcanSerial => {
            let baud = config.baud_rate.unwrap_or(DEFAULT_SLCAN_BAUD);
            Box::new(SlcanSerialTransport::open(serial_port()?, baud).await.map_err(cannot)?)
        }
    };
    tokio::time::sleep(SETTLE).await;
    Ok(transport)
}

fn failed<E: std::fmt::Display>(what: &str) -> impl FnOnce(E) -> BusError + '_ {
    move |error| BusError(format!("{what}: {error}"))
}

pub(crate) fn mti(frame: &GridConnectFrame) -> u32 {
    (frame.header >> 12) & 0x1FFFF
}

pub(crate) fn initialized(frame: &GridConnectFrame) -> bool {
    [MTI::InitializationComplete.value(), SIMPLE_INITIALIZATION_COMPLETE].contains(&mti(frame))
}

/// The alias `frame` gives for `node`, if it announces one.
pub(crate) fn announced_alias(frame: &GridConnectFrame, node: NodeID) -> Option<u16> {
    let announces = initialized(frame)
        || mti(frame) == MTI::VerifiedNode.value()
        || mti(frame) == MTI::AliasMapDefinition.value();
    (announces && frame.data == node.as_bytes()).then(|| frame.source_alias())
}

async fn track(
    mut frames: broadcast::Receiver<ReceivedMessage>,
    tower: NodeID,
    alias: Arc<AtomicU16>,
) {
    loop {
        match frames.recv().await {
            Ok(message) => {
                if let Some(new) = announced_alias(&message.frame, tower) {
                    alias.store(new, Ordering::SeqCst);
                }
            }
            Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => break,
        }
    }
}

/// The next frame before `deadline`, or `None`.
async fn next_by(
    frames: &mut broadcast::Receiver<ReceivedMessage>,
    deadline: Instant,
) -> Result<Option<GridConnectFrame>, BusError> {
    match timeout_at(deadline, frames.recv()).await {
        Ok(Ok(message)) => Ok(Some(message.frame)),
        Ok(Err(error)) => Err(missed(error)),
        Err(_) => Ok(None),
    }
}

pub(crate) fn missed(error: broadcast::error::RecvError) -> BusError {
    match error {
        broadcast::error::RecvError::Lagged(frames) => {
            BusError(format!("{frames} frames were missed"))
        }
        broadcast::error::RecvError::Closed => BusError("the connection has closed".into()),
    }
}

/// Frames that arrived after some moment.
pub struct Frames(broadcast::Receiver<ReceivedMessage>);

impl Frames {
    /// The first of `events` reported, or `None` if none is in time.
    pub async fn wait_for_event(
        &mut self,
        events: &[EventID],
        within: Duration,
    ) -> Result<Option<EventID>, BusError> {
        let deadline = Instant::now() + within;
        while let Some(frame) = next_by(&mut self.0, deadline).await? {
            if mti(&frame) != MTI::ProducerConsumerEventReport.value() {
                continue;
            }
            if let Some(event) = events.iter().find(|event| frame.data == event.0) {
                return Ok(Some(*event));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bench_does_not_use_the_apps_node_id() {
        // `OUR_NODE_ID` in app/src-tauri/src/lib.rs.
        assert_ne!(OUR_NODE_ID, NodeID([0x05, 0x01, 0x01, 0x01, 0xA2, 0xFF]));
    }
}
