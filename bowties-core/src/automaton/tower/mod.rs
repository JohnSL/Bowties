//! The Tower LCC+Q target: its board limits, the generator of its STL and a
//! simulator that runs it.

pub mod generator;
pub mod simulator;

use std::time::Duration;

/// The Tower runs its whole program once per scan.
pub const SCAN_PERIOD: Duration = Duration::from_millis(20);
/// Logic groups on the board.
pub const LOGIC_GROUPS: usize = 16;
/// Bytes of program text one Logic group holds, line breaks included.
pub const GROUP_BYTES: usize = 255;
/// Bits in each of the input, output and memory areas.
pub const BITS_PER_AREA: usize = 128;
/// Timers on the board.
pub const TIMERS: usize = 64;
/// Deepest allowed nesting of parentheses.
pub const MAX_NESTING: usize = 7;
