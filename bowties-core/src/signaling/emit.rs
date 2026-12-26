//! Emit stage of the Automatic Block Signals compiler.
//!
//! A pure function of resolved per-signal data: the plan stage in
//! [`super::compiler`] decides which mast, Track Circuit and Logic group each
//! signal gets (against board facts and policy); this stage only writes the
//! recipe for those choices. It holds no slot in-use or claimed flags, output
//! owners, other slots' Logic Functions or hardware evidence, so the same input
//! always produces the same edits however the board looked when it was planned.

use super::compiler::{appearance_lamp_role, internal_edits, mast_edits, terminal_edits, InternalRecipe, NodeConfigEdit, SignalWiring};
use super::lamp_set::{LampPins, LampSet};

/// Every signal of a Line, resolved, in chain order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockSignalsEmitInput {
    /// The lamps every signal of the facility has.
    pub lamps: LampSet,
    pub signals: Vec<SignalEmit>,
}

/// One signal's resolved board data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalEmit {
    /// The signal's id, carried onto every edit its recipe writes.
    pub signal_id: String,
    pub name: String,
    /// The board the signal's mast, Track Circuit and Logic are on.
    pub node_key: String,
    pub pins: LampPins,
    /// 1-based mast number.
    pub mast: u32,
    /// 1-based number of the first Logic of the signal's group.
    pub first_logic: u32,
    /// Occupied and clear events of each protected block, in protected order.
    pub occupancy: Vec<([u8; 8], [u8; 8])>,
    /// The mast's Stop and Clear set-aspect events.
    pub stop: [u8; 8],
    pub clear: [u8; 8],
    /// The signal after this one; `None` for the last signal.
    pub next: Option<NextSignalEmit>,
}

/// What a signal with a signal after it needs beyond its mast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextSignalEmit {
    pub name: String,
    /// 1-based Track Circuit on the signal's own board.
    pub circuit: u32,
    /// The next signal's mast `Link Address` event.
    pub link: [u8; 8],
    /// The mast's Approach set-aspect event.
    pub approach: [u8; 8],
}

/// Write the recipe for every resolved signal, signal by signal in the given order.
pub fn emit_block_signals(input: &BlockSignalsEmitInput) -> Vec<NodeConfigEdit> {
    let mut edits = Vec::new();
    for signal in &input.signals {
        let wiring = SignalWiring {
            signal_id: String::new(),
            node_key: signal.node_key.clone(),
            pins: signal.pins.clone(),
        };
        let mut writes = mast_edits(&signal.name, signal.mast, &wiring, input.lamps);
        match &signal.next {
            Some(next) => writes.extend(internal_edits(&InternalRecipe {
                name: &signal.name,
                next_name: &next.name,
                first_logic: signal.first_logic,
                circuit: next.circuit,
                link: next.link,
                occupancy: &signal.occupancy,
                stop: signal.stop,
                approach: next.approach,
                clear: signal.clear,
            })),
            None => writes.extend(terminal_edits(
                &signal.name,
                signal.first_logic,
                &signal.occupancy,
                signal.stop,
                signal.clear,
            )),
        }
        edits.extend(writes.into_iter().map(|(path, value)| NodeConfigEdit {
            node_key: signal.node_key.clone(),
            role: appearance_lamp_role(signal.mast, &path, input.lamps),
            path,
            value,
            part_id: Some(signal.signal_id.clone()),
        }));
    }
    edits
}
