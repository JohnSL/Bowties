//! The lamp table: which lamps a signal has, which of them each aspect lights
//! and the channel style the signal is saved as. The mast writer, the board
//! reader, the node-read list and the field roles all take their lamps from
//! here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::compiler::SignalAspect;
use super::SignalIndication;

/// Channel style of a two-LED signal.
pub const TWO_DRIVER_RG_STYLE: &str = "two-driver-rg-signal";

/// Channel style of a signal with three lamps.
pub const THREE_LAMP_STYLE: &str = "three-lamp-signal";

/// The kind of signal a facility builds. It gives the lamp set.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum SignalType {
    #[default]
    SearchlightTwoLed,
    SearchlightThreeLed,
    ColorLight,
    PositionLight,
    ColorPositionLight,
}

impl SignalType {
    /// Every signal type.
    pub const ALL: [SignalType; 5] = [
        SignalType::SearchlightTwoLed,
        SignalType::SearchlightThreeLed,
        SignalType::ColorLight,
        SignalType::PositionLight,
        SignalType::ColorPositionLight,
    ];

    /// The lamps a signal of this type has.
    pub fn lamp_set(self) -> LampSet {
        match self {
            SignalType::SearchlightTwoLed => LampSet::TwoLed,
            SignalType::SearchlightThreeLed
            | SignalType::ColorLight
            | SignalType::PositionLight
            | SignalType::ColorPositionLight => LampSet::ThreeLamp,
        }
    }
}

/// A lamp of a signal, named by the aspect it shows. `Unused` is an appearance
/// slot that lights nothing.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum SignalLamp {
    Stop,
    Approach,
    Clear,
    Unused,
}

impl SignalLamp {
    /// The color word messages use for the lamp.
    pub fn color(self) -> &'static str {
        match self {
            SignalLamp::Stop => "red",
            SignalLamp::Approach => "yellow",
            SignalLamp::Clear => "green",
            SignalLamp::Unused => "unused",
        }
    }
}

/// The output pin of each lamp of one signal; a lamp with no pin has no entry.
pub type LampPins = BTreeMap<SignalLamp, u32>;

/// The lamps of one kind of signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LampSet {
    /// A red and a green LED; both lit show Approach.
    TwoLed,
    /// One lamp for each of Stop, Approach and Clear.
    ThreeLamp,
}

impl LampSet {
    /// The channel style a signal with these lamps is saved as.
    pub fn style_id(self) -> &'static str {
        match self {
            LampSet::TwoLed => TWO_DRIVER_RG_STYLE,
            LampSet::ThreeLamp => THREE_LAMP_STYLE,
        }
    }

    /// The lamps, in display and wiring order. A pin several lamps use is named
    /// for the first of them.
    pub fn lamps(self) -> &'static [SignalLamp] {
        match self {
            LampSet::TwoLed => &[SignalLamp::Stop, SignalLamp::Clear],
            LampSet::ThreeLamp => &[SignalLamp::Stop, SignalLamp::Approach, SignalLamp::Clear],
        }
    }

    /// The lamps lit for `aspect`, in appearance-slot order.
    pub fn lit(self, aspect: SignalAspect) -> &'static [SignalLamp] {
        match (self, aspect) {
            (LampSet::TwoLed, SignalAspect::Stop) => &[SignalLamp::Stop],
            (LampSet::TwoLed, SignalAspect::Approach) => &[SignalLamp::Stop, SignalLamp::Clear],
            (LampSet::TwoLed, SignalAspect::Clear) => &[SignalLamp::Clear],
            (LampSet::ThreeLamp, SignalAspect::Stop) => &[SignalLamp::Stop],
            (LampSet::ThreeLamp, SignalAspect::Approach) => &[SignalLamp::Approach],
            (LampSet::ThreeLamp, SignalAspect::Clear) => &[SignalLamp::Clear],
        }
    }
}

/// What the editor shows for one signal type before any hardware is chosen.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewLampSet {
    /// The channel style a signal of this type is saved as.
    pub style: String,
    /// The lamps, in display and wiring order.
    pub lamps: Vec<SignalLamp>,
    pub appearances: Vec<LampAppearance>,
}

/// The lamps one indication lights.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LampAppearance {
    pub indication: SignalIndication,
    pub lit: Vec<SignalLamp>,
}

/// The lamp set of every signal type.
pub fn preview_lamp_sets() -> BTreeMap<SignalType, PreviewLampSet> {
    let aspects = [
        (SignalAspect::Stop, SignalIndication::Stop),
        (SignalAspect::Approach, SignalIndication::Approach),
        (SignalAspect::Clear, SignalIndication::Clear),
    ];
    SignalType::ALL
        .into_iter()
        .map(|signal_type| {
            let set = signal_type.lamp_set();
            let appearances = aspects
                .iter()
                .map(|(aspect, indication)| LampAppearance {
                    indication: indication.clone(),
                    lit: set.lit(*aspect).to_vec(),
                })
                .collect();
            let preview =
                PreviewLampSet { style: set.style_id().to_string(), lamps: set.lamps().to_vec(), appearances };
            (signal_type, preview)
        })
        .collect()
}
