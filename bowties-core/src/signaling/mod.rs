//! Pure, preview-only Automatic Block Signals policy.
//!
//! A request lists detected blocks in travel order, with hand-thrown turnouts
//! in the blocks that contain them. [`chain`] derives one entrance signal per
//! signal block and signaled direction, with the rules that decide its
//! indication. S2 adds a read-only role/style/binding projection for the
//! supported two-driver Signal-LCC display. Everything here is transient:
//! this module creates no channel, claim, draft, patch, persistence record, or
//! bus operation.

mod chain;
pub(crate) use chain::signal_blocks;
pub mod compiler;
pub mod detection;
pub mod emit;
pub mod facts;
pub mod lamp_set;
pub mod logic_placement;
pub mod outputs;
pub mod signal_lamps;
pub mod slots;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use crate::layout::channels::{ChannelBinding, ChannelRole};
use crate::layout::facilities::canonical_node_key;

/// A detected block in the facility's list, in travel order.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SelectedBlock {
    pub block_id: String,
    pub name: String,
    /// True when there are no signals between this block and the one before
    /// it, so both share one signal block. Ignored on the first block.
    #[serde(default)]
    pub joined_to_previous: bool,
    /// Hand-thrown turnouts whose points are in this block.
    #[serde(default)]
    pub turnouts: Vec<PlaceholderTurnout>,
}

/// A hand-thrown turnout entered by name. Its position source is not chosen
/// yet, so its position is always unknown.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlaceholderTurnout {
    pub turnout_id: String,
    pub name: String,
}

/// A geographic direction of travel.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TravelDirection {
    #[default]
    Eastward,
    Westward,
}

/// Which movements the facility's signals govern.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Movements {
    #[default]
    OneDirection,
    BothDirections,
}

/// What lies before the first block in the list.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EntranceEnd {
    #[default]
    NoPlant,
    Plant { plant_id: String },
}

/// What lies beyond the last block in the list.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ExitEnd {
    /// The last signal shows Stop / Clear.
    #[default]
    NothingBeyond,
    /// For staging or the end of signaled track: the last signal shows
    /// Approach at best.
    TreatAsStop,
    /// The last signal reads the Interlocking Plant's entrance signal.
    Plant { plant_id: String },
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TurnoutNotLined {
    #[default]
    Stop,
    Restricting,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ApproachLighting {
    AlwaysLit,
    WhenApproached,
}

/// Settings that apply to every signal without an override.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FacilitySignalSettings {
    #[serde(default = "default_aspects")]
    pub aspects: u8,
    #[serde(default)]
    pub turnout_not_lined: TurnoutNotLined,
    #[serde(default)]
    pub approach_lighting: ApproachLighting,
    #[serde(default)]
    pub signal_type: lamp_set::SignalType,
}

impl Default for FacilitySignalSettings {
    fn default() -> Self {
        Self {
            aspects: default_aspects(),
            turnout_not_lined: TurnoutNotLined::default(),
            approach_lighting: ApproachLighting::default(),
            signal_type: lamp_set::SignalType::default(),
        }
    }
}

fn default_aspects() -> u8 {
    3
}

/// The settings one signal uses, from the facility or its own override.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalSettings {
    pub aspects: u8,
    pub approach_lighting: ApproachLighting,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalOverride {
    pub signal_id: String,
    pub aspects: u8,
    pub approach_lighting: ApproachLighting,
}

/// A named release of an untracked owner on one node. Never implied: an owner
/// is released only when the request lists it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseRequest {
    pub node_key: String,
    /// Serialized as "Mast N" / "Direct lamp N".
    pub owner: SignalOutputOwner,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockSignalsRequest {
    pub facility_id: String,
    #[serde(default)]
    pub facility_name: String,
    /// The direction the block list is written in.
    #[serde(default)]
    pub direction: TravelDirection,
    #[serde(default)]
    pub movements: Movements,
    pub blocks: Vec<SelectedBlock>,
    #[serde(default)]
    pub entrance_end: EntranceEnd,
    #[serde(default)]
    pub exit_end: ExitEnd,
    #[serde(default)]
    pub settings: FacilitySignalSettings,
    /// Overrides for individual signals; unknown signal IDs are ignored.
    #[serde(default)]
    pub signal_overrides: Vec<SignalOverride>,
    /// Signal names by signal ID; signals without one get a default name.
    #[serde(default)]
    pub signal_names: BTreeMap<String, String>,
    /// Untracked owners (a mast or Direct Lamp row no facility claims) the
    /// modeler chose to release, so their pins read as free. Applied to the
    /// effective configuration before any fact is derived.
    #[serde(default)]
    pub release: Vec<ReleaseRequest>,
    /// Ephemeral user selections. These reuse the existing Information
    /// Channel role/style/binding vocabulary, but are never persisted as
    /// channels in S2.
    #[serde(default)]
    pub bindings: Vec<SignalBindingSelection>,
}

/// What the layout knows that signal derivation reads. It is gathered from the
/// effective layout ([`crate::facility_check::layout_signal_facts`]), never
/// sent by a caller. A caller with no layout passes the empty value.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutSignalFacts {
    /// Signals already saved for this facility. A derived signal that matches
    /// one by run and block keeps its saved signal ID, so names and channels
    /// stay attached across edits.
    #[serde(default)]
    pub saved_signals: Vec<SavedSignalIdentity>,
    /// The saved signals' masts and lamp pins as the board holds them. The
    /// check reads a mixed lamp from here, and the preview's own-mast rule (a
    /// pin held only by the facility's own masts is free to it) uses the masts.
    #[serde(default)]
    pub signal_boards: Vec<SavedSignalBoard>,
    /// The current name of each detected block, by block ID.
    #[serde(default)]
    pub block_names: BTreeMap<String, String>,
    /// Signal names other parts of the layout hold: other facilities' saved
    /// signals and signal channels. A default name never repeats one.
    #[serde(default)]
    pub signal_names_in_use: BTreeSet<String>,
}

/// One saved signal's mast and its lamps' pins on the board.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedSignalBoard {
    pub signal_id: String,
    pub node_key: String,
    pub mast: u32,
    pub lamps: Vec<SignalLampRecord>,
}

/// One lamp of a signal's mast: the pins its rules select on the
/// board (one = settled, several = mixed, none = unset). Read by [`signal_lamps`].
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalLampRecord {
    pub lamp: lamp_set::SignalLamp,
    pub pins: Vec<outputs::LampPin>,
}

impl SignalLampRecord {
    /// The lamp's pin when the board settles it on exactly one.
    pub fn settled_pin(&self) -> Option<u32> {
        match self.pins.as_slice() {
            [only] => Some(only.pin),
            _ => None,
        }
    }
}

/// The identity of one saved signal: its ID, its run and its blocks.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedSignalIdentity {
    pub signal_id: String,
    pub protected_block: String,
    #[serde(default)]
    pub run: SignalRun,
    /// The blocks of its signal block as saved, the protected block among
    /// them. Lets the signal stay on the rest when its protected block is
    /// removed.
    #[serde(default)]
    pub signal_block: Vec<String>,
    /// Its saved name, kept when the request sends none. Empty = none saved.
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Observation {
    Unavailable,
}

/// Whether a signal governs movement in list order or against it.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SignalRun {
    #[default]
    WithList,
    AgainstList,
}

/// What a signal reads to choose between its permissive indications.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum NextSignal {
    /// Two aspects: the signal looks only at its own signal block.
    NotUsed,
    /// The last signal, with nothing beyond: Stop / Clear.
    NothingBeyond,
    /// The last signal, with nothing beyond treated as Stop.
    TreatedAsStop,
    Signal { signal_id: String },
    PlantEntrance { plant_id: String },
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum RuleCondition {
    BlockOccupied,
    /// Not lined for the main, or its position is unknown.
    TurnoutNotLined { turnout_id: String },
    BlockClear,
    ClearNothingBeyondTreatedAsStop,
    ClearNextAtStop,
    ClearNextAtApproach,
    ClearNextPermissive,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalAspectRule {
    pub condition: RuleCondition,
    pub indication: SignalIndication,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalPreview {
    pub signal_id: String,
    pub name: String,
    /// The geographic direction of the movements this signal governs.
    pub governs: TravelDirection,
    pub run: SignalRun,
    pub entrance_block_id: String,
    /// The blocks in this signal's signal block, in its direction of travel.
    pub protected_block_ids: Vec<String>,
    pub turnout_ids: Vec<String>,
    pub settings: SignalSettings,
    pub overridden: bool,
    pub next: NextSignal,
    /// Conditions and resulting indications, most restrictive first.
    pub rules: Vec<SignalAspectRule>,
    /// No live observation is read; absence is intentional and explicit.
    pub observation: Observation,
    /// Display semantics are present only when authoritative hardware facts
    /// support the selected style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<SignalDisplay>,
    /// Each lamp's board pins, for a saved signal; empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lamps: Vec<SignalLampRecord>,
}

/// One transient selection of the existing role/binding mechanism. The channel
/// style is not part of it: the facility's signal type gives it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalBindingSelection {
    pub signal_id: String,
    pub role: ChannelRole,
    pub binding: ChannelBinding,
    /// The output pins this selection picks for the signal's lamps. They are
    /// the pick, not part of the stored binding: the board owns the pins once
    /// written. A lamp with no pick yet has no entry.
    #[serde(default)]
    pub pins: lamp_set::LampPins,
}

/// The facility's fixed indication vocabulary. Keeping it typed prevents a
/// profile/adapter consumer from manufacturing another lamp-like meaning.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SignalIndication {
    Stop,
    Restricting,
    Approach,
    AdvanceApproach,
    Clear,
}

/// Explicit provenance state for a host's current output configuration.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SignalHardwareEvidence {
    Complete,
    Unavailable,
    Invalid,
}

/// One physical output, including its current authoritative owner when known.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalOutput {
    pub ordinal: u32,
    pub label: String,
    pub owner: Option<SignalOutputOwner>,
    /// The Bowties facility that owns this output's mast, when one does.
    /// Absent for direct lamps and for masts configured outside Bowties.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facility: Option<OutputFacility>,
    /// The other owners selecting this output when more than one does (a pin
    /// clash). `owner`/`facility` stay the first claimant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contested_by: Vec<OutputClaim>,
    /// Everyone selecting this output, as the structured record the editors
    /// name (first = current owner; empty = free). Filled by
    /// [`outputs::attribute_output_facilities`].
    #[serde(default, rename = "claimants", skip_serializing_if = "Vec::is_empty")]
    pub pin_claimants: Vec<PinClaimant>,
}

/// One pin as the pin-map editors read it (`PinFact` on the IPC boundary).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PinFact {
    pub output: u32,
    pub label: String,
    /// The head group of the label ("H1").
    pub group: String,
    /// First = current owner, then the other claimants; empty = free.
    pub claimants: Vec<PinClaimant>,
}

impl From<&SignalOutput> for PinFact {
    fn from(output: &SignalOutput) -> Self {
        Self {
            output: output.ordinal,
            label: output.label.clone(),
            group: output.label.split([' ', '-']).nth(1).unwrap_or_default().to_string(),
            claimants: output.pin_claimants.clone(),
        }
    }
}

/// One user of a physical output, with the Bowties part that holds it when
/// Bowties owns it. The structured record behind every "who uses this pin" line.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PinClaimant {
    /// A Rule-to-Aspect mast.
    Mast {
        mast: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        facility: Option<OutputFacility>,
        /// The signal ID of the facility's signal on this mast.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part_id: Option<String>,
        /// Which lamp of that signal this pin is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lamp: Option<lamp_set::SignalLamp>,
    },
    /// A Direct Lamp Control row.
    DirectLamp {
        row: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        facility: Option<OutputFacility>,
        /// The panel entry ID bound to this row.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part_id: Option<String>,
        /// The row's Lamp Description when configured outside Bowties.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
}

impl PinClaimant {
    /// The Bowties facility holding this claim, when there is one.
    pub fn facility(&self) -> Option<&OutputFacility> {
        match self {
            Self::Mast { facility, .. } | Self::DirectLamp { facility, .. } => facility.as_ref(),
        }
    }

    /// The owner as the string-serialized [`SignalOutputOwner`] (release requests, diagnostics).
    pub fn owner(&self) -> SignalOutputOwner {
        match self {
            Self::Mast { mast, .. } => SignalOutputOwner::Mast(*mast),
            Self::DirectLamp { row, .. } => SignalOutputOwner::DirectLamp(*row),
        }
    }
}

impl SignalOutput {
    /// Every owner selecting this output: the first claimant, then the
    /// contesting ones. The one way to read all claimants.
    pub fn claimants(&self) -> Vec<OutputClaim> {
        self.owner
            .map(|owner| OutputClaim { owner, facility: self.facility.clone() })
            .into_iter()
            .chain(self.contested_by.iter().cloned())
            .collect()
    }
}

/// One owner of a contested output, with its Bowties facility when attributed.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OutputClaim {
    pub owner: SignalOutputOwner,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facility: Option<OutputFacility>,
}

/// A Bowties facility that owns a physical output through a claimed mast.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OutputFacility {
    pub facility_id: String,
    pub name: String,
}

/// Who currently drives a physical output. Serialized as its display label
/// ("Mast 2", "Direct lamp 1") so the frontend can show "Taken by ...".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalOutputOwner {
    /// A Rule-to-Aspect mast (1-based).
    Mast(u32),
    /// A Direct Lamp Control row (1-based).
    DirectLamp(u32),
}

impl std::fmt::Display for SignalOutputOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Mast(n) => write!(f, "Mast {n}"),
            Self::DirectLamp(n) => write!(f, "Direct lamp {n}"),
        }
    }
}

impl Serialize for SignalOutputOwner {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for SignalOutputOwner {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let label = String::deserialize(deserializer)?;
        let number = |prefix: &str| label.strip_prefix(prefix)?.parse::<u32>().ok();
        number("Mast ")
            .map(Self::Mast)
            .or_else(|| number("Direct lamp ").map(Self::DirectLamp))
            .ok_or_else(|| serde::de::Error::custom(format!("unknown output owner '{label}'")))
    }
}

/// Read-only, profile-supported output host facts. The backend gathers these
/// from the effective configuration and profile evidence; core only projects
/// and validates them.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalHardwareHost {
    pub node_key: String,
    pub node_name: String,
    /// The profile-declared signal styles the host's outputs can drive.
    pub styles: Vec<String>,
    pub evidence: SignalHardwareEvidence,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_detail: Option<String>,
    pub outputs: Vec<SignalOutput>,
}

/// Complete input for the pure hardware projection.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalHardwareFacts {
    #[serde(default)]
    pub hosts: Vec<SignalHardwareHost>,
}

/// The display portion of an otherwise preview-only signal.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignalDisplay {
    pub role: ChannelRole,
    pub style: String,
    pub binding: Option<ChannelBinding>,
}

/// A fact that prevents an otherwise normalized preview from becoming a
/// complete hardware proposal.  S1 deliberately exposes the absence rather
/// than manufacturing a binding or an observation.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ProposalIssue {
    /// The same detected block appears more than once in the list.
    DuplicateBlock {
        block_id: String,
    },
    /// Aspects must be 2, 3 or 4; the preview uses 3 instead. `signal_id`
    /// is set when the value came from that signal's override.
    UnsupportedAspectCount {
        signal_id: Option<String>,
        aspects: u8,
    },
    /// The turnout has no position source yet, so its signals treat it as
    /// not lined for the main.
    TurnoutPositionUnavailable {
        turnout_id: String,
    },
    MissingDetectionFacts {
        block_id: String,
        missing_states: Vec<String>,
    },
    /// S1 can describe signal behavior but has no output binding to make that
    /// behavior real. The stable requirement lets callers explain the next
    /// required step without inventing a binding shape from later slices.
    MissingHardwareBindings {
        required_bindings: Vec<String>,
    },
    InvalidSignalBinding {
        signal_id: String,
        reason: String,
    },
    DuplicateSignalOutputs {
        signal_id: String,
        node_key: String,
        output: u32,
        /// The two lamps picked on that output, in lamp order.
        lamps: [lamp_set::SignalLamp; 2],
    },
    /// The lamp has no picked pin and the board shows it on several pins; the
    /// user picks one, which is written to every rule.
    SignalLampMixed {
        signal_id: String,
        lamp: lamp_set::SignalLamp,
        pins: Vec<outputs::LampPin>,
    },
    SignalOutputConflict {
        signal_id: String,
        node_key: String,
        output: u32,
        owner: String,
    },
    /// Another signal in the same edit already drives this output of the board.
    SignalOutputHeldBySignal {
        signal_id: String,
        node_key: String,
        output: u32,
        holder_signal_id: String,
        holder_name: String,
    },
    InsufficientSignalOutputCapacity {
        signal_id: String,
        node_key: String,
        required: usize,
        available: usize,
    },
    UnsupportedSignalStyle {
        signal_id: String,
        style: String,
        node_key: String,
    },
    UnavailableSignalHardware {
        signal_id: String,
        reason: String,
    },
}

/// What actions the proposal currently permits.
///
/// S1 only exposes an incomplete preview: it intentionally cannot enter the
/// staging, save, or apply lifecycles until a later slice supplies hardware
/// bindings.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProposalCapability {
    IncompletePreview {
        stage: ProposalActionAvailability,
        save: ProposalActionAvailability,
        apply: ProposalActionAvailability,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProposalActionAvailability {
    Unavailable,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockSignalsPreview {
    pub facility_name: String,
    pub direction: TravelDirection,
    pub movements: Movements,
    pub blocks: Vec<SelectedBlock>,
    pub entrance_end: EntranceEnd,
    pub exit_end: ExitEnd,
    pub signals: Vec<SignalPreview>,
    pub capability: ProposalCapability,
    #[serde(default)]
    pub output_hosts: Vec<SignalHardwareHost>,
    /// The lamps, aspects and channel style of every signal type, so the
    /// editor can show the chosen one before anything is wired.
    pub lamp_sets: BTreeMap<lamp_set::SignalType, lamp_set::PreviewLampSet>,
    /// Every mast outside Bowties that drives a pin on an output host, with
    /// the Logic that sets its aspects (`matchedLogic`) and the part of that
    /// kept when it also sends other events (`keptLogic`). Filled by the
    /// backend from the effective configuration; empty from the pure policy.
    #[serde(default)]
    pub outside_owners: Vec<compiler::UntrackedOwnerRelease>,
    #[serde(default)]
    pub issues: Vec<ProposalIssue>,
}

/// Derive a preview without hardware facts.
///
/// The backend uses [`preview_block_signals_with_hardware`] so guided and headless
/// callers share the one hardware interpretation. This wrapper keeps the
/// earlier pure policy API useful for callers that intentionally have no
/// hardware evidence.
pub fn preview_block_signals(request: BlockSignalsRequest) -> BlockSignalsPreview {
    preview_block_signals_with_hardware(request, &LayoutSignalFacts::default(), SignalHardwareFacts::default())
}

/// The signals a Line derives, in chain order, with no hardware facts or
/// proposal issues. The saved-facility compile reads each signal's protected
/// blocks and successor from it.
pub fn derive_line_signals(request: &BlockSignalsRequest, layout: &LayoutSignalFacts) -> Vec<SignalPreview> {
    chain::derive_signals(request, layout, &mut Vec::new())
}

/// Derive a preview from supplied, read-only hardware facts without allocating
/// a resource, mutating configuration, or changing state.
pub fn preview_block_signals_with_hardware(
    request: BlockSignalsRequest,
    layout: &LayoutSignalFacts,
    hardware: SignalHardwareFacts,
) -> BlockSignalsPreview {
    let mut issues = Vec::new();
    let mut signals = chain::derive_signals(&request, layout, &mut issues);

    let mut unbound = false;
    for signal in &mut signals {
        signal.lamps = layout
            .signal_boards
            .iter()
            .find(|board| board.signal_id == signal.signal_id)
            .map(|board| board.lamps.clone())
            .unwrap_or_default();
        let binding = request
            .bindings
            .iter()
            .find(|candidate| candidate.signal_id == signal.signal_id);
        match binding {
            Some(binding) => {
                // The facility's own saved masts on the chosen board never
                // contest its pins, exactly as the compose treats them.
                let own_masts: Vec<u32> = match &binding.binding {
                    ChannelBinding::SignalLccOutputs { node_key } => layout
                        .signal_boards
                        .iter()
                        .filter(|board| canonical_node_key(&board.node_key) == canonical_node_key(node_key))
                        .map(|board| board.mast)
                        .collect(),
                    _ => Vec::new(),
                };
                let lamps = request.settings.signal_type.lamp_set();
                project_signal_binding(signal, binding, &hardware, &own_masts, lamps, &mut issues)
            }
            None => unbound = true,
        }
    }
    if unbound || signals.is_empty() {
        issues.push(missing_hardware_bindings_issue());
    }

    BlockSignalsPreview {
        facility_name: request.facility_name,
        direction: request.direction,
        movements: request.movements,
        blocks: request.blocks,
        entrance_end: request.entrance_end,
        exit_end: request.exit_end,
        signals,
        capability: incomplete_preview_capability(),
        output_hosts: hardware.hosts,
        lamp_sets: lamp_set::preview_lamp_sets(),
        outside_owners: Vec::new(),
        issues,
    }
}

fn project_signal_binding(
    signal: &mut SignalPreview,
    selection: &SignalBindingSelection,
    hardware: &SignalHardwareFacts,
    own_masts: &[u32],
    lamps: lamp_set::LampSet,
    issues: &mut Vec<ProposalIssue>,
) {
    // Pins held only by the facility's own masts are free to it; a pin
    // contested by any other claimant is taken.
    let other_claimant = |output: &SignalOutput| {
        output.claimants().into_iter().map(|claim| claim.owner).find(|owner| match owner {
            SignalOutputOwner::Mast(n) => !own_masts.contains(n),
            SignalOutputOwner::DirectLamp(_) => true,
        })
    };
    let held_by_other = |output: &SignalOutput| other_claimant(output).is_some();
    if selection.role != ChannelRole::SignalIndication {
        issues.push(ProposalIssue::InvalidSignalBinding {
            signal_id: signal.signal_id.clone(),
            reason: "An Automatic Block Signals binding must use the signal-indication role.".to_string(),
        });
        return;
    }

    let ChannelBinding::SignalLccOutputs { node_key } = &selection.binding else {
        issues.push(ProposalIssue::InvalidSignalBinding {
            signal_id: signal.signal_id.clone(),
            reason: "The selected signal style requires its outputs on one Signal LCC."
                .to_string(),
        });
        return;
    };

    let Some(host) = hardware.hosts.iter().find(|host| host.node_key == *node_key) else {
        issues.push(ProposalIssue::UnavailableSignalHardware {
            signal_id: signal.signal_id.clone(),
            reason: format!("The selected board '{}' has no authoritative Signal-LCC evidence.", node_key),
        });
        return;
    };
    if host.evidence != SignalHardwareEvidence::Complete {
        issues.push(ProposalIssue::UnavailableSignalHardware {
            signal_id: signal.signal_id.clone(),
            reason: host
                .evidence_detail
                .clone()
                .unwrap_or_else(|| format!("{} has incomplete or invalid output configuration evidence.", host.node_name)),
        });
        return;
    }
    let style = lamps.style_id().to_string();
    if !host.styles.contains(&style) {
        issues.push(ProposalIssue::UnsupportedSignalStyle {
            signal_id: signal.signal_id.clone(),
            style,
            node_key: node_key.clone(),
        });
        return;
    }

    signal.display = Some(SignalDisplay {
        role: selection.role.clone(),
        style,
        binding: Some(selection.binding.clone()),
    });

    // A lamp with no pick that the board shows on several pins is mixed: the
    // user picks one, and nothing else is checked until every lamp has a pin.
    // Outputs are taken last lamp first, the order in which conflicts are reported.
    let lamps = lamps.lamps();
    let Some(outputs) = lamps.iter().rev().map(|lamp| selection.pins.get(lamp).copied()).collect::<Option<Vec<u32>>>()
    else {
        for record in signal.lamps.iter().filter(|record| record.pins.len() > 1) {
            if !selection.pins.contains_key(&record.lamp) {
                issues.push(ProposalIssue::SignalLampMixed {
                    signal_id: signal.signal_id.clone(),
                    lamp: record.lamp,
                    pins: record.pins.clone(),
                });
            }
        }
        return;
    };
    let duplicate = outputs.iter().enumerate().find(|(index, output)| outputs[..*index].contains(output));
    if let Some((index, output)) = duplicate {
        // `outputs` runs last lamp first, so the later index is the earlier lamp.
        let other = outputs.iter().position(|o| o == output).expect("duplicate output has a first use");
        let lamp_at = |i: usize| lamps[lamps.len() - 1 - i];
        issues.push(ProposalIssue::DuplicateSignalOutputs {
            signal_id: signal.signal_id.clone(),
            node_key: node_key.clone(),
            output: *output,
            lamps: [lamp_at(index), lamp_at(other)],
        });
        return;
    }

    for &output_ordinal in &outputs {
        if host
            .outputs
            .iter()
            .all(|output| output.ordinal != output_ordinal)
        {
            issues.push(ProposalIssue::InvalidSignalBinding {
                signal_id: signal.signal_id.clone(),
                reason: format!(
                    "Output {} is not available on {}.",
                    output_ordinal, host.node_name
                ),
            });
            return;
        }
    }

    let available = host
        .outputs
        .iter()
        .filter(|output| !held_by_other(output))
        .count();
    if available < outputs.len() {
        issues.push(ProposalIssue::InsufficientSignalOutputCapacity {
            signal_id: signal.signal_id.clone(),
            node_key: node_key.clone(),
            required: outputs.len(),
            available,
        });
        return;
    }

    for &output_ordinal in &outputs {
        let output = host
            .outputs
            .iter()
            .find(|output| output.ordinal == output_ordinal)
            .expect("validated output remains present");
        if let Some(owner) = other_claimant(output) {
            issues.push(ProposalIssue::SignalOutputConflict {
                signal_id: signal.signal_id.clone(),
                node_key: node_key.clone(),
                output: output_ordinal,
                owner: owner.to_string(),
            });
        }
    }
}

fn incomplete_preview_capability() -> ProposalCapability {
    ProposalCapability::IncompletePreview {
        stage: ProposalActionAvailability::Unavailable,
        save: ProposalActionAvailability::Unavailable,
        apply: ProposalActionAvailability::Unavailable,
    }
}

fn missing_hardware_bindings_issue() -> ProposalIssue {
    ProposalIssue::MissingHardwareBindings {
        required_bindings: vec!["signal-head-output".to_string()],
    }
}
