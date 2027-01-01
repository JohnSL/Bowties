//! A Tower LCC+Q in memory, on a transport: its configuration memory, its
//! events and the simulator running the program it holds.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use bowties_core::automaton::tower::generator::{generate_within, TowerProgram};
use bowties_core::automaton::tower::simulator::TowerSim;
use bowties_core::automaton::tower::SCAN_PERIOD;
use bowties_core::signaling::apb::{apb_automaton, Section};
use lcc_rs::protocol::datagram::build_datagram_rejected_frame;
use lcc_rs::transport::{TransportReader, TransportWriter};
use lcc_rs::{
    AddressSpace, DatagramAssembler, Error, EventID, GridConnectFrame, LccTransport,
    MemoryConfigCmd, NodeID, MTI,
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;
use tower_bench::layout::{BlockEvents, EventField, EventPair, Field, TowerFields};

pub const TOWER: NodeID = NodeID([0x02, 0, 0, 0, 0, 0x01]);
/// Inputs and outputs the simulated board has events for.
const BITS: usize = 8;
const BOOT_TIME: Duration = Duration::from_millis(500);
const STALE_FOR: Duration = Duration::from_millis(400);
const TIMER: Duration = Duration::from_secs(5);

fn at(offset: u32, size: u32) -> Field {
    Field { space: 253, offset, size }
}

fn event_field(kind: u8, number: usize, offset: u32) -> EventField {
    let event = EventID([kind, 0, 0, 0, 0, 0, 0, number as u8]);
    EventField { field: at(offset, 8), event }
}

/// The bench program for four blocks, in Logic groups of `group_bytes`.
pub fn program(group_bytes: usize) -> TowerProgram {
    let section = Section::new((1..=4).map(|n| n.to_string()).collect());
    generate_within(&apb_automaton(&section).unwrap(), group_bytes).unwrap()
}

/// Events unlike those the inputs hold, as a detector's are.
pub fn detectors() -> Vec<BlockEvents> {
    (0..4)
        .map(|n| BlockEvents {
            clear: EventID([0xE5, 0, 0, 0, 0, 0, n, 0]),
            occupied: EventID([0xE5, 0, 0, 0, 0, 0, n, 1]),
        })
        .collect()
}

pub async fn wait(seconds: f64) {
    tokio::time::sleep(Duration::from_secs_f64(seconds)).await;
}

/// Made-up fields: `E1` inputs, `E2` outputs and `E3` syntax events.
pub fn fields() -> TowerFields {
    let pairs = |letter: char, kind: u8, base: u32| {
        (0..BITS)
            .map(|bit| {
                let offset = base + bit as u32 * 16;
                let pair = EventPair {
                    on_true: event_field(kind, bit * 2, offset),
                    on_false: event_field(kind, bit * 2 + 1, offset + 8),
                };
                (format!("{letter}0.{bit}"), pair)
            })
            .collect()
    };
    TowerFields {
        inputs: pairs('I', 0xE1, 0x1000),
        outputs: pairs('Q', 0xE2, 0x3000),
        logic_groups: (0..16).map(|group| at(0x5000 + group * 256, 256)).collect(),
        build_successful: event_field(0xE3, 0, 0x6000),
        syntax_error: event_field(0xE3, 1, 0x6008),
        syntax_messages: (1..=3).map(|n| at(0x6000 + n * 64, 64)).collect(),
    }
}

/// The events captured from the first `blocks` inputs.
pub fn faked(blocks: usize) -> Vec<BlockEvents> {
    let fields = fields();
    (0..blocks)
        .map(|bit| {
            let pair = fields.inputs[&format!("I0.{bit}")];
            BlockEvents { clear: pair.on_true.event, occupied: pair.on_false.event }
        })
        .collect()
}

/// What can be made to go wrong.
#[derive(Debug, Clone)]
pub struct Faults {
    /// Inputs, such as `I0.1`, whose events are not taken.
    pub ignore_inputs: Vec<String>,
    /// How long after the section clears the board releases it.
    pub release: Duration,
    /// Sends nothing at all.
    pub silent: bool,
    /// Accepts this many more writes, then refuses one.
    pub refuse_write_after: Option<usize>,
    /// Announces the saved outputs after a reboot before correcting them.
    pub stale_announcement: bool,
    /// Reports no syntax event after a reboot.
    pub no_syntax_event: bool,
    /// Restarts by itself on Update Complete, taking this long.
    pub restart_on_update: Option<Duration>,
}

impl Default for Faults {
    fn default() -> Self {
        Faults {
            ignore_inputs: Vec::new(),
            release: TIMER,
            silent: false,
            refuse_write_after: None,
            stale_announcement: false,
            no_syntax_event: false,
            restart_on_update: None,
        }
    }
}

type Incoming = Result<GridConnectFrame, String>;

pub struct Board {
    fields: TowerFields,
    /// Configuration memory, space 253.
    pub memory: BTreeMap<u32, u8>,
    pub faults: Faults,
    /// Address and length of each write accepted.
    pub writes: Vec<(u32, usize)>,
    /// Every memory configuration command received.
    pub commands: Vec<Vec<u8>>,
    /// Restarts completed.
    pub boots: usize,
    /// Detectors wired to the Tower, by block, with whether each sees a train.
    detectors: Vec<(BlockEvents, bool)>,
    /// Without power.
    off: bool,
    alias: u16,
    out: UnboundedSender<Incoming>,
    assembler: DatagramAssembler,
    /// Kept through a reboot, as the board saves them.
    inputs: [bool; BITS],
    /// The outputs as the bus last heard them.
    said: [bool; BITS],
    sim: Option<TowerSim>,
    /// Inputs the loaded program reads.
    used: BTreeSet<usize>,
    /// How much longer a clear section is held back from the timer.
    hold: Duration,
    all_clear: bool,
    booting: Option<Instant>,
    correct_at: Option<Instant>,
}

/// The test's side of the simulated Tower.
#[derive(Clone)]
pub struct SimTower {
    board: Arc<Mutex<Board>>,
    incoming: Arc<Mutex<Option<UnboundedReceiver<Incoming>>>>,
}

impl SimTower {
    /// A running Tower holding `groups`, with every input off.
    pub fn new(groups: &[&str]) -> Self {
        let fields = fields();
        let (out, incoming) = unbounded_channel();
        let mut memory = BTreeMap::new();
        let mut put = |field: Field, bytes: &[u8]| {
            for i in 0..field.size {
                let byte = bytes.get(i as usize).copied().unwrap_or(0);
                memory.insert(field.offset + i, byte);
            }
        };
        for pair in fields.inputs.values().chain(fields.outputs.values()) {
            put(pair.on_true.field, &pair.on_true.event.0);
            put(pair.on_false.field, &pair.on_false.event.0);
        }
        for event in [fields.build_successful, fields.syntax_error] {
            put(event.field, &event.event.0);
        }
        for (index, field) in fields.logic_groups.iter().enumerate() {
            put(*field, groups.get(index).map_or(&[][..], |text| text.as_bytes()));
        }
        for field in &fields.syntax_messages {
            put(*field, &[]);
        }
        let mut board = Board {
            fields,
            memory,
            faults: Faults::default(),
            writes: Vec::new(),
            commands: Vec::new(),
            boots: 0,
            detectors: Vec::new(),
            off: false,
            alias: 0x5A0,
            out,
            assembler: DatagramAssembler::new(),
            inputs: [false; BITS],
            said: [false; BITS],
            sim: None,
            used: BTreeSet::new(),
            hold: Duration::ZERO,
            all_clear: false,
            booting: None,
            correct_at: None,
        };
        let _ = board.load_program();
        SimTower {
            board: Arc::new(Mutex::new(board)),
            incoming: Arc::new(Mutex::new(Some(incoming))),
        }
    }

    /// A Producer Identified Valid for `event`, as a detector answers.
    pub fn send_identified(&self, event: EventID) {
        self.board().send_message(MTI::ProducerIdentifiedValid, &event.0);
    }

    pub fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap()
    }

    /// The bus, with this Tower on it. May be taken once.
    pub fn transport(&self) -> Box<dyn LccTransport> {
        let board = self.board.clone();
        tokio::spawn(async move {
            let mut scans = tokio::time::interval(SCAN_PERIOD);
            loop {
                scans.tick().await;
                board.lock().unwrap().scan();
            }
        });
        let incoming = self.incoming.lock().unwrap().take().expect("one transport");
        Box::new(SimTransport { board: self.board.clone(), incoming })
    }
}

impl Board {
    /// Reboots without being told to, as when power returns.
    pub fn reboot(&mut self) {
        self.sim = None;
        self.correct_at = None;
        self.booting = Some(Instant::now() + BOOT_TIME);
    }

    /// Sends `event` as a detector wired to the Tower would.
    pub fn detector(&mut self, event: EventID) {
        self.send_event(event);
        self.take_event(event);
    }

    /// Wires a detector for each block, all seeing empty track.
    pub fn wire_detectors(&mut self, blocks: &[BlockEvents]) {
        self.detectors = blocks.iter().map(|block| (*block, false)).collect();
    }

    /// A train enters or leaves a block. Its detector says so if it has power.
    pub fn set_block(&mut self, index: usize, occupied: bool) {
        self.detectors[index].1 = occupied;
        if !self.off {
            self.detector(self.detector_state(index));
        }
    }

    pub fn occupied(&self, index: usize) -> bool {
        self.detectors[index].1
    }

    /// The event for what a detector sees now.
    fn detector_state(&self, index: usize) -> EventID {
        let (block, occupied) = self.detectors[index];
        if occupied { block.occupied } else { block.clear }
    }

    pub fn power_off(&mut self) {
        self.off = true;
        self.sim = None;
    }

    pub fn power_on(&mut self) {
        self.off = false;
        self.reboot();
    }

    /// The connection fails.
    pub fn unplug(&mut self) {
        let _ = self.out.send(Err("unplugged".into()));
    }

    /// The text of a field up to its NUL.
    pub fn text(&self, field: Field) -> String {
        let bytes: Vec<u8> = self.bytes(field).into_iter().take_while(|b| *b != 0).collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    pub fn bytes(&self, field: Field) -> Vec<u8> {
        (field.offset..field.offset + field.size)
            .map(|address| self.memory.get(&address).copied().unwrap_or(0))
            .collect()
    }

    fn event_at(&self, field: EventField) -> EventID {
        EventID(self.bytes(field.field).try_into().expect("8 bytes"))
    }

    fn load_program(&mut self) -> Result<(), String> {
        let groups: Vec<String> =
            self.fields.logic_groups.iter().map(|field| self.text(*field)).collect();
        let texts: Vec<&str> = groups.iter().map(String::as_str).collect();
        self.used = (0..BITS)
            .filter(|bit| texts.iter().any(|text| text.contains(&format!("I0.{bit}"))))
            .collect();
        self.all_clear = false;
        self.hold = Duration::ZERO;
        let mut sim = TowerSim::load(&texts).map_err(|e| format!("ERROR {e:?}"))?;
        for (bit, value) in self.inputs.iter().enumerate() {
            sim.set_input(&format!("I0.{bit}"), *value);
        }
        self.sim = Some(sim);
        Ok(())
    }

    fn send(&self, frame: GridConnectFrame) {
        if !self.faults.silent {
            let _ = self.out.send(Ok(frame));
        }
    }

    fn send_message(&self, mti: MTI, data: &[u8]) {
        self.send(GridConnectFrame::from_mti(mti, self.alias, data.to_vec()).unwrap());
    }

    fn send_event(&self, event: EventID) {
        self.send_message(MTI::ProducerConsumerEventReport, &event.0);
    }

    fn output_pair(&self, bit: usize) -> (EventID, EventID) {
        let pair = self.fields.outputs[&format!("Q0.{bit}")];
        (self.event_at(pair.on_true), self.event_at(pair.on_false))
    }

    fn output(&self, bit: usize) -> bool {
        self.sim.as_ref().is_some_and(|sim| sim.output(&format!("Q0.{bit}")))
    }

    fn finish_boot(&mut self) {
        self.boots += 1;
        self.alias += 1;
        self.send_message(MTI::AliasMapDefinition, &TOWER.0);
        self.send_message(MTI::InitializationComplete, &TOWER.0);
        let saved = std::mem::replace(&mut self.said, [false; BITS]);
        if self.faults.stale_announcement {
            for bit in (0..BITS).filter(|bit| saved[*bit]) {
                self.send_event(self.output_pair(bit).0);
                self.said[bit] = true;
            }
            self.correct_at = Some(Instant::now() + STALE_FOR);
        }
        let result = self.load_program();
        let messages = self.fields.syntax_messages.clone();
        for field in &messages {
            self.memory.insert(field.offset, 0);
        }
        for bit in self.used.clone() {
            let pair = self.fields.inputs[&format!("I0.{bit}")];
            for field in [pair.on_true, pair.on_false] {
                self.send_message(MTI::IdentifyProducers, &self.event_at(field).0);
            }
        }
        let event = match result {
            Ok(()) => self.fields.build_successful,
            Err(message) => {
                let field = messages[0];
                let text = message.bytes().take(field.size as usize - 1).chain([0]);
                for (i, byte) in text.enumerate() {
                    self.memory.insert(field.offset + i as u32, byte);
                }
                self.fields.syntax_error
            }
        };
        if !self.faults.no_syntax_event {
            self.send_event(self.event_at(event));
        }
        // The detectors answer the board's questions about its inputs.
        for index in 0..self.detectors.len() {
            let state = self.detector_state(index);
            self.send_message(MTI::ProducerIdentifiedValid, &state.0);
            self.take_event(state);
        }
    }

    fn scan(&mut self) {
        if self.off {
            return;
        }
        if let Some(until) = self.booting {
            if Instant::now() < until {
                return;
            }
            self.booting = None;
            self.finish_boot();
        }
        let all_clear = !self.used.is_empty() && self.used.iter().all(|bit| self.inputs[*bit]);
        let cleared = all_clear && !self.all_clear;
        self.all_clear = all_clear;
        if cleared {
            self.hold = self.faults.release.saturating_sub(TIMER);
        }
        let Some(sim) = &mut self.sim else { return };
        if cleared {
            sim.advance(TIMER.saturating_sub(self.faults.release));
        }
        if all_clear && !self.hold.is_zero() {
            self.hold = self.hold.saturating_sub(SCAN_PERIOD);
        } else {
            sim.advance(SCAN_PERIOD);
        }
        // While a stale announcement stands, the bus is not told otherwise.
        let waiting = self.correct_at.is_some_and(|at| Instant::now() < at);
        if waiting {
            return;
        }
        self.correct_at = None;
        for bit in 0..BITS {
            let value = self.output(bit);
            if value != self.said[bit] {
                self.said[bit] = value;
                let (on_true, on_false) = self.output_pair(bit);
                self.send_event(if value { on_true } else { on_false });
            }
        }
    }

    fn take_event(&mut self, event: EventID) {
        for bit in 0..BITS {
            let address = format!("I0.{bit}");
            let pair = self.fields.inputs[&address];
            let value = if event == self.event_at(pair.on_true) {
                true
            } else if event == self.event_at(pair.on_false) {
                false
            } else {
                continue;
            };
            if !self.faults.ignore_inputs.contains(&address) {
                self.inputs[bit] = value;
                if let Some(sim) = &mut self.sim {
                    sim.set_input(&address, value);
                }
            }
        }
    }

    fn receive(&mut self, frame: &GridConnectFrame) {
        if self.booting.is_some() || self.off {
            return;
        }
        if (0x1A..=0x1D).contains(&(frame.header >> 24)) {
            self.receive_datagram(frame);
            return;
        }
        let Ok((mti, _)) = frame.get_mti() else { return };
        match mti {
            MTI::VerifyNodeGlobal if frame.data.is_empty() || frame.data == TOWER.0 => {
                self.send_message(MTI::VerifiedNode, &TOWER.0);
            }
            MTI::ProducerConsumerEventReport => {
                if let Ok(event) = EventID::from_slice(&frame.data) {
                    self.take_event(event);
                }
            }
            MTI::IdentifyProducers => {
                for index in 0..self.detectors.len() {
                    let (block, _) = self.detectors[index];
                    if frame.data == block.clear.0 || frame.data == block.occupied.0 {
                        let valid = frame.data == self.detector_state(index).0;
                        let reply = if valid {
                            MTI::ProducerIdentifiedValid
                        } else {
                            MTI::ProducerIdentifiedInvalid
                        };
                        self.send_message(reply, &frame.data);
                    }
                }
                for bit in 0..BITS {
                    let (on_true, on_false) = self.output_pair(bit);
                    let value = self.output(bit);
                    let valid = if frame.data == on_true.0 {
                        value
                    } else if frame.data == on_false.0 {
                        !value
                    } else {
                        continue;
                    };
                    let reply = if valid {
                        MTI::ProducerIdentifiedValid
                    } else {
                        MTI::ProducerIdentifiedInvalid
                    };
                    self.send_message(reply, &frame.data);
                }
            }
            _ => {}
        }
    }

    fn receive_datagram(&mut self, frame: &GridConnectFrame) {
        let (_, source, destination) = MTI::from_datagram_header(frame.header).unwrap();
        if destination != self.alias {
            return;
        }
        let Ok(Some(command)) = self.assembler.handle_frame(frame) else { return };
        self.commands.push(command.clone());
        let is_write = command.len() > 6 && command[..2] == [0x20, 0x01];
        if is_write {
            if self.faults.refuse_write_after == Some(0) {
                self.faults.refuse_write_after = None;
                self.send(build_datagram_rejected_frame(self.alias, source, 0x1000));
                return;
            }
            self.faults.refuse_write_after =
                self.faults.refuse_write_after.map(|left| left - 1);
        }
        self.send(DatagramAssembler::send_acknowledgment(self.alias, source).unwrap());
        let address = |command: &[u8]| u32::from_be_bytes(command[2..6].try_into().unwrap());
        if is_write {
            let start = address(&command);
            for (i, byte) in command[6..].iter().enumerate() {
                self.memory.insert(start + i as u32, *byte);
            }
            self.writes.push((start, command.len() - 6));
        } else if command.len() == 7 && command[..2] == [0x20, 0x41] {
            let start = address(&command);
            let data = self.bytes(at(start, u32::from(command[6])));
            let reply = MemoryConfigCmd::build_read_reply_success(
                AddressSpace::Configuration,
                start,
                &data,
            );
            for frame in
                GridConnectFrame::create_datagram_frames(self.alias, source, reply).unwrap()
            {
                self.send(frame);
            }
        } else if command == [0x20, 0xA9] {
            self.reboot();
        } else if command == [0x20, 0xA8] {
            if let Some(boot) = self.faults.restart_on_update {
                self.reboot();
                self.booting = Some(Instant::now() + boot);
            }
        }
    }
}

struct SimTransport {
    board: Arc<Mutex<Board>>,
    incoming: UnboundedReceiver<Incoming>,
}

fn arrived(incoming: Option<Incoming>) -> Result<GridConnectFrame, Error> {
    match incoming {
        Some(Ok(frame)) => Ok(frame),
        Some(Err(reason)) => Err(Error::Io(std::io::Error::other(reason))),
        None => Err(Error::ConnectionClosed),
    }
}

#[async_trait]
impl LccTransport for SimTransport {
    async fn send(&mut self, frame: &GridConnectFrame) -> Result<(), Error> {
        self.board.lock().unwrap().receive(frame);
        Ok(())
    }

    async fn receive(&mut self, timeout_ms: u64) -> Result<Option<GridConnectFrame>, Error> {
        // Alias allocation ends its wait with `receive(0)`, which must still let
        // a paused clock move on.
        let wait = Duration::from_millis(timeout_ms.max(1));
        match tokio::time::timeout(wait, self.incoming.recv()).await {
            Ok(incoming) => arrived(incoming).map(Some),
            Err(_) => Ok(None),
        }
    }

    async fn close(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn into_halves(self: Box<Self>) -> (Box<dyn TransportReader>, Box<dyn TransportWriter>) {
        (Box::new(SimReader(self.incoming)), Box::new(SimWriter(self.board)))
    }
}

struct SimReader(UnboundedReceiver<Incoming>);
struct SimWriter(Arc<Mutex<Board>>);

#[async_trait]
impl TransportReader for SimReader {
    async fn receive(&mut self) -> Result<GridConnectFrame, Error> {
        arrived(self.0.recv().await)
    }
}

#[async_trait]
impl TransportWriter for SimWriter {
    async fn send(&mut self, frame: &GridConnectFrame) -> Result<(), Error> {
        self.0.lock().unwrap().receive(frame);
        Ok(())
    }

    async fn close(&mut self) -> Result<(), Error> {
        Ok(())
    }
}
