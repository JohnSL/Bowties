//! The lamp table: which lamps a signal has, which of them each aspect lights
//! and the channel style the signal is saved as. The mast writer, the board
//! reader, the node-read list and the field roles all take their lamps from
//! here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::compiler::SignalAspect;

/// Channel style of a two-LED signal.
pub const TWO_DRIVER_RG_STYLE: &str = "two-driver-rg-signal";

/// A lamp of a signal, named by the aspect it shows. `Unused` is an appearance
/// slot that lights nothing.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum SignalLamp {
    Stop,
    Clear,
    Unused,
}

/// The output pin of each lamp of one signal; a lamp with no pin has no entry.
pub type LampPins = BTreeMap<SignalLamp, u32>;

/// The lamps of one kind of signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LampSet {
    /// A red and a green LED; both lit show Approach.
    TwoLed,
}

impl LampSet {
    /// The channel style a signal with these lamps is saved as.
    pub fn style_id(self) -> &'static str {
        match self {
            LampSet::TwoLed => TWO_DRIVER_RG_STYLE,
        }
    }

    /// The lamps, in display and wiring order. A pin several lamps use is named
    /// for the first of them.
    pub fn lamps(self) -> &'static [SignalLamp] {
        match self {
            LampSet::TwoLed => &[SignalLamp::Stop, SignalLamp::Clear],
        }
    }

    /// The lamps lit for `aspect`, in appearance-slot order.
    pub fn lit(self, aspect: SignalAspect) -> &'static [SignalLamp] {
        match (self, aspect) {
            (LampSet::TwoLed, SignalAspect::Stop) => &[SignalLamp::Stop],
            (LampSet::TwoLed, SignalAspect::Approach) => &[SignalLamp::Stop, SignalLamp::Clear],
            (LampSet::TwoLed, SignalAspect::Clear) => &[SignalLamp::Clear],
        }
    }
}
