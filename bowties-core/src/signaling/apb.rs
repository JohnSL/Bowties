//! Absolute Permissive Block for a section of single track, as an automaton.
//!
//! The first train in picks the direction; the opposing direction stays held
//! until every block has been clear for the release delay.

use std::time::Duration;

use crate::automaton::{Automaton, AutomatonError, Expr, Step, StepKind};
use crate::signaling::TravelDirection;

/// How long every block must stay clear before the section is released.
const RELEASE_DELAY: Duration = Duration::from_secs(5);

const RELEASE: &str = "release";
const EASTWARD: &str = "eastward";
const WESTWARD: &str = "westward";
const FREE: &str = "free";

/// A single-track section between two places where trains can pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// Block IDs, west to east.
    pub block_ids: Vec<String>,
    pub release_delay: Duration,
}

impl Section {
    pub fn new(block_ids: Vec<String>) -> Self {
        Self {
            block_ids,
            release_delay: RELEASE_DELAY,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ApbError {
    #[error("a section needs at least two blocks")]
    TooFewBlocks,
    #[error(transparent)]
    Automaton(#[from] AutomatonError),
}

/// The input that is true when the block is known to be clear.
pub fn clear_input(block_id: &str) -> String {
    format!("clear {block_id}")
}

/// The output that is false while that direction is held.
pub fn permitted_output(direction: &TravelDirection) -> &'static str {
    match direction {
        TravelDirection::Eastward => "eastward permitted",
        TravelDirection::Westward => "westward permitted",
    }
}

pub fn apb_automaton(section: &Section) -> Result<Automaton, ApbError> {
    let [west, .., east] = section.block_ids.as_slice() else {
        return Err(ApbError::TooFewBlocks);
    };
    let inputs: Vec<String> = section.block_ids.iter().map(|id| clear_input(id)).collect();

    let signal = |name: &str| Expr::Signal(name.to_string());
    let not = |name: &str| Expr::Not(name.to_string());
    let step = |name: &str, kind, expr| Step {
        name: name.to_string(),
        kind,
        expr,
    };

    // Every block clear except `end`, which is occupied.
    let only_occupied = |end: &str| {
        let end = clear_input(end);
        inputs
            .iter()
            .map(|input| if *input == end { not(input) } else { signal(input) })
            .collect::<Vec<_>>()
    };
    // Taken by a train entering a free section, kept until release.
    let direction = |name: &str, entry: &str| {
        let mut entering = vec![signal(FREE)];
        entering.extend(only_occupied(entry));
        step(
            name,
            StepKind::State,
            Expr::All(vec![
                Expr::Any(vec![signal(name), Expr::All(entering)]),
                not(RELEASE),
            ]),
        )
    };

    let eastward_permitted = permitted_output(&TravelDirection::Eastward);
    let westward_permitted = permitted_output(&TravelDirection::Westward);

    let steps = vec![
        step(
            RELEASE,
            StepKind::OnDelay(section.release_delay),
            Expr::All(inputs.iter().map(|input| signal(input)).collect()),
        ),
        direction(EASTWARD, west),
        direction(WESTWARD, east),
        step(FREE, StepKind::State, signal(RELEASE)),
        step(
            eastward_permitted,
            StepKind::Output,
            Expr::Any(vec![signal(FREE), signal(EASTWARD)]),
        ),
        step(
            westward_permitted,
            StepKind::Output,
            Expr::Any(vec![signal(FREE), signal(WESTWARD)]),
        ),
    ];

    let outputs = vec![eastward_permitted.to_string(), westward_permitted.to_string()];
    Ok(Automaton::new(inputs, outputs, steps)?)
}
