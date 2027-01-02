//! A small, target-independent boolean automaton with on-delay timers.

mod model;
pub mod tower;

pub use model::{Automaton, AutomatonError, AutomatonRun, Expr, Step, StepKind};
