//! Pure compiler for a panel facility: turns its entries, lamp requests,
//! block occupancy events and board facts into Direct Lamp Control edits
//! (Spec 021). No I/O and no CDI addresses; edits are addressed by CDI path
//! like the Automatic Block Signals compiler's.

use serde::{Deserialize, Serialize};

use crate::layout::facilities::{canonical_node_key, LitWhen, PanelRecord};
use super::emit::{emit_panel, LampEmit, PanelEmitInput};
use crate::signaling::compiler::{BlockOccupancyEvents, NodeConfigEdit};
use crate::signaling::{OutputFacility, SignalOutput, SignalOutputOwner};

/// A lamp the panel wants lit for one entry: the board pin it drives.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PanelLampRequest {
    pub entry_id: String,
    pub node_key: String,
    /// 1-based physical output pin.
    pub output: u32,
    pub name: String,
}

/// What the compiler needs to know about one Signal LCC.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PanelBoardFacts {
    pub node_key: String,
    /// Outputs with owners attributed to facilities.
    pub outputs: Vec<SignalOutput>,
    /// 1-based Direct Lamp rows present on the node.
    pub direct_lamp_rows: Vec<u32>,
    /// Rows claimed by facilities other than this panel.
    #[serde(default)]
    pub claimed_rows: Vec<u32>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PanelCompileInput {
    pub facility_id: String,
    pub record: PanelRecord,
    pub lamps: Vec<PanelLampRequest>,
    /// Rows the panel holds in the saved layout, one per entry with a lamp.
    #[serde(default)]
    pub saved_rows: Vec<PanelRowAssignment>,
    pub occupancy: Vec<BlockOccupancyEvents>,
    pub boards: Vec<PanelBoardFacts>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PanelRowAssignment {
    pub entry_id: String,
    pub node_key: String,
    pub row: u32,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PanelIssueCode {
    PinOwnedElsewhere,
    PinOutsideNotReleased,
    DuplicatePin,
    BlockEventsUnresolved,
    BoardUnavailable,
    NoFreeLampRow,
    /// A row the edit drops cannot be reset: its board's configuration is not loaded.
    ClaimedSlotUnavailable,
    /// A release the request names cannot be honoured (the owner is claimed or absent).
    ReleaseInvalid,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PanelIssue {
    pub code: PanelIssueCode,
    pub entry_id: Option<String>,
    pub node_key: Option<String>,
    pub output: Option<u32>,
    pub detail: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PanelCompilation {
    pub edits: Vec<NodeConfigEdit>,
    pub assignments: Vec<PanelRowAssignment>,
    pub issues: Vec<PanelIssue>,
    /// Saved rows no lamp keeps; the caller releases them. Empty with any issue.
    #[serde(default)]
    pub released: Vec<PanelRowAssignment>,
}

/// Compile a panel's lamps. With any issue, `edits` and `assignments` are empty.
pub fn compile_panel(input: &PanelCompileInput) -> PanelCompilation {
    let mut out = PanelCompilation::default();
    let mut rows = RowAllocator::new(input);
    let mut assigned: Vec<Option<u32>> = vec![None; input.lamps.len()];
    let valid: Vec<bool> = (0..input.lamps.len()).map(|i| check_lamp(input, i, &mut out.issues)).collect();
    // Lamps that already hold a row keep it; only then do others pick one.
    for (i, lamp) in input.lamps.iter().enumerate().filter(|(i, _)| valid[*i]) {
        if let Some(row) = saved_row(input, lamp) {
            rows.reserve(&lamp.node_key, row);
            assigned[i] = Some(row);
        }
    }
    for (i, lamp) in input.lamps.iter().enumerate().filter(|(i, _)| valid[*i]) {
        if assigned[i].is_some() {
            continue;
        }
        match rows.allocate(&lamp.node_key, lamp.output) {
            Some(row) => assigned[i] = Some(row),
            None => out.issues.push(lamp_issue(
                PanelIssueCode::NoFreeLampRow,
                lamp,
                "The Signal LCC has no free Direct Lamp row for this lamp.",
            )),
        }
    }
    if !out.issues.is_empty() {
        return out;
    }
    let mut emit = PanelEmitInput::default();
    for (lamp, row) in input.lamps.iter().zip(assigned) {
        let Some(row) = row else { continue };
        let (on, off) = lamp_events(input, lamp).expect("validated lamp has events");
        emit.lamps.push(LampEmit { entry_id: lamp.entry_id.clone(), node_key: lamp.node_key.clone(), row, pin: Some(lamp.output), on, off, name: lamp.name.clone() });
        out.assignments.push(PanelRowAssignment { entry_id: lamp.entry_id.clone(), node_key: lamp.node_key.clone(), row });
    }
    out.edits = emit_panel(&emit).edits;
    out.released = input
        .saved_rows
        .iter()
        .filter(|saved| !input.lamps.iter().any(|lamp| saved_row(input, lamp).is_some() && lamp.entry_id == saved.entry_id))
        .cloned()
        .collect();
    out
}

/// The saved row `lamp` keeps: its entry's saved row, only while the lamp stays on that row's board.
fn saved_row(input: &PanelCompileInput, lamp: &PanelLampRequest) -> Option<u32> {
    let key = canonical_node_key(&lamp.node_key);
    input
        .saved_rows
        .iter()
        .find(|s| s.entry_id == lamp.entry_id && canonical_node_key(&s.node_key) == key)
        .map(|s| s.row)
}

fn lamp_issue(code: PanelIssueCode, lamp: &PanelLampRequest, detail: &str) -> PanelIssue {
    PanelIssue {
        code,
        entry_id: Some(lamp.entry_id.clone()),
        node_key: Some(lamp.node_key.clone()),
        output: Some(lamp.output),
        detail: detail.into(),
    }
}

/// The lamp's (On, Off) events: its block's occupied/clear events, swapped
/// when the entry's effective lit-when is Clear. `None` when either event of
/// the block, or the entry itself, is missing.
fn lamp_events(input: &PanelCompileInput, lamp: &PanelLampRequest) -> Option<([u8; 8], [u8; 8])> {
    let entry = input.record.entries.iter().find(|e| e.entry_id == lamp.entry_id)?;
    let events = input.occupancy.iter().find(|o| o.block_id == entry.block_id)?;
    let (occupied, clear) = (events.occupied?, events.clear?);
    Some(match entry.lit_when.unwrap_or(input.record.lit_when) {
        LitWhen::Occupied => (occupied, clear),
        LitWhen::Clear => (clear, occupied),
    })
}

/// Report every blocking problem of lamp `index`; true when it has none.
fn check_lamp(input: &PanelCompileInput, index: usize, issues: &mut Vec<PanelIssue>) -> bool {
    let lamp = &input.lamps[index];
    let before = issues.len();
    if lamp_events(input, lamp).is_none() {
        issues.push(lamp_issue(
            PanelIssueCode::BlockEventsUnresolved,
            lamp,
            "The block's occupied and clear events are not both known.",
        ));
    }
    let key = canonical_node_key(&lamp.node_key);
    let Some(board) = input.boards.iter().find(|b| canonical_node_key(&b.node_key) == key) else {
        issues.push(lamp_issue(PanelIssueCode::BoardUnavailable, lamp, "The Signal LCC is not available."));
        return false;
    };
    let repeats = input.lamps[..index]
        .iter()
        .any(|other| canonical_node_key(&other.node_key) == key && other.output == lamp.output);
    if repeats {
        issues.push(lamp_issue(PanelIssueCode::DuplicatePin, lamp, "Another lamp of this panel uses the same output."));
    }
    if let Some(output) = board.outputs.iter().find(|o| o.ordinal == lamp.output) {
        // A contested pin is taken by every claimant: report the first one
        // that is neither this lamp's own row nor another row of this panel.
        let blocking = output.claimants().into_iter().find_map(|claim| {
            match classify_pin_claim(claim.owner, claim.facility.as_ref(), saved_row(input, lamp), &input.facility_id) {
                PinClaim::Own | PinClaim::SamePanelOtherRow => None,
                blocked => Some(blocked),
            }
        });
        match blocking {
            None => {}
            Some(PinClaim::OutsideRow) => issues.push(lamp_issue(
                PanelIssueCode::PinOutsideNotReleased,
                lamp,
                "A Direct Lamp row configured outside Bowties uses this output; release it first.",
            )),
            Some(_) => issues.push(lamp_issue(PanelIssueCode::PinOwnedElsewhere, lamp, "Another facility or mast uses this output.")),
        }
    }
    issues.len() == before
}

/// Tracks which Direct Lamp rows are taken on each board while rows are chosen.
struct RowAllocator<'a> {
    boards: &'a [PanelBoardFacts],
    /// `(canonical node key, row)` taken by an owner, another facility or this compile.
    taken: Vec<(String, u32)>,
}

impl<'a> RowAllocator<'a> {
    fn new(input: &'a PanelCompileInput) -> Self {
        let mut taken = Vec::new();
        for board in &input.boards {
            let key = canonical_node_key(&board.node_key);
            let owned = board.outputs.iter().flat_map(|o| o.claimants()).filter_map(|claim| match claim.owner {
                SignalOutputOwner::DirectLamp(row) => Some(row),
                SignalOutputOwner::Mast(_) => None,
            });
            taken.extend(owned.chain(board.claimed_rows.iter().copied()).map(|row| (key.clone(), row)));
        }
        Self { boards: &input.boards, taken }
    }

    fn board(&self, node_key: &str) -> Option<&'a PanelBoardFacts> {
        let key = canonical_node_key(node_key);
        self.boards.iter().find(|b| canonical_node_key(&b.node_key) == key)
    }

    fn is_taken(&self, node_key: &str, row: u32) -> bool {
        let key = canonical_node_key(node_key);
        self.taken.iter().any(|(k, r)| *k == key && *r == row)
    }

    fn reserve(&mut self, node_key: &str, row: u32) {
        self.taken.push((canonical_node_key(node_key), row));
    }

    /// The row equal to `pin` when free, else the lowest free row.
    fn allocate(&mut self, node_key: &str, pin: u32) -> Option<u32> {
        let board = self.board(node_key)?;
        let free = |row: u32| !self.is_taken(node_key, row);
        let row = if board.direct_lamp_rows.contains(&pin) && free(pin) {
            Some(pin)
        } else {
            board.direct_lamp_rows.iter().copied().filter(|r| free(*r)).min()
        }?;
        self.reserve(node_key, row);
        Some(row)
    }
}

/// How another claimant of a lamp's pin relates to that lamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinClaim {
    /// The lamp's own Direct Lamp row.
    Own,
    /// Another row of the same panel.
    SamePanelOtherRow,
    /// A mast, or a row or mast of another facility.
    Elsewhere,
    /// A Direct Lamp row configured outside Bowties.
    OutsideRow,
}

/// The one rule for who may hold a panel lamp's pin: `owner` (with its
/// attributed `facility`) against the lamp's own row and panel. The proposal
/// compile and the saved-layout clash check both call it.
pub fn classify_pin_claim(
    owner: SignalOutputOwner,
    facility: Option<&OutputFacility>,
    own_row: Option<u32>,
    own_facility_id: &str,
) -> PinClaim {
    if matches!(owner, SignalOutputOwner::DirectLamp(row) if own_row == Some(row)) {
        return PinClaim::Own;
    }
    match (owner, facility) {
        (_, Some(f)) if f.facility_id == own_facility_id => PinClaim::SamePanelOtherRow,
        (SignalOutputOwner::DirectLamp(_), None) => PinClaim::OutsideRow,
        _ => PinClaim::Elsewhere,
    }
}
