//! The scripted bench scenarios, for a section of any length.

use std::time::Duration;

/// An occupancy to report. Blocks count from 0 at the west end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockChange {
    pub index: usize,
    pub clear: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Block changes, sent in order.
    Blocks(Vec<BlockChange>),
    /// Reboot the Tower.
    Reboot,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub action: Action,
    /// How long to watch before the next step.
    pub wait: Duration,
}

/// Starts and ends with every block clear and the section released.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scenario {
    /// Its number in the quickstart.
    pub number: u8,
    pub name: &'static str,
    pub steps: Vec<Step>,
}

/// Between ordinary steps.
const MOVE: Duration = Duration::from_secs(1);
/// A detection drop, well under the release delay.
const DROP: Duration = Duration::from_secs(2);
/// Long enough for a clear section to be released.
const RELEASE: Duration = Duration::from_secs(7);
/// The same after a reboot, and past the time when the judge is unsure whether
/// the board has released.
const RESTARTED: Duration = Duration::from_secs(8);

/// The numbers `run` takes: the scripted scenarios, and 10, which runs some of
/// them again with the program split over more Logic groups.
pub(crate) fn all_scenarios() -> Vec<u8> {
    let mut numbers: Vec<u8> = scripted(2).iter().map(|scenario| scenario.number).collect();
    numbers.push(SPLIT);
    numbers.sort_unstable();
    numbers
}

pub(crate) const SPLIT: u8 = 10;

/// The scenarios that need only faked occupancy, for a section of `blocks`
/// blocks.
///
/// Panics if `blocks` is less than 2.
pub fn scripted(blocks: usize) -> Vec<Scenario> {
    assert!(blocks >= 2, "a section needs at least two blocks");
    let east = blocks - 1;
    let eastbound: Vec<usize> = (0..blocks).collect();
    let westbound: Vec<usize> = (0..blocks).rev().collect();

    let following = {
        let mut steps = enter_and_run(&eastbound);
        steps.push(step(vec![occupied(0)], MOVE));
        steps.push(step(vec![clear(east)], MOVE));
        steps.extend(run(&eastbound));
        steps.push(step(vec![clear(east)], RELEASE));
        steps
    };

    let mut both_ends = vec![
        step(vec![occupied(0), occupied(east)], MOVE),
        step(vec![clear(0), clear(east)], RELEASE),
    ];
    if blocks > 2 {
        both_ends.push(step(vec![occupied(1)], MOVE));
        both_ends.push(step(vec![clear(1)], RELEASE));
    }

    vec![
        scenario(1, "Eastbound train", through(&eastbound)),
        scenario(2, "Westbound train", through(&westbound)),
        scenario(3, "Following train", following),
        scenario(
            4,
            "Backing out",
            vec![
                step(vec![occupied(0)], MOVE),
                step(vec![occupied(1)], MOVE),
                step(vec![clear(1)], MOVE),
                step(vec![clear(0)], RELEASE),
            ],
        ),
        scenario(
            5,
            "Reversing inside",
            vec![
                step(vec![occupied(0)], MOVE),
                step(vec![occupied(1), clear(0)], MOVE),
                step(vec![occupied(0), clear(1)], MOVE),
                step(vec![clear(0)], RELEASE),
            ],
        ),
        scenario(
            6,
            if blocks > 2 { "Both ends together; a middle block first" } else { "Both ends together" },
            both_ends,
        ),
        scenario(
            7,
            "Detection dropped for less than the release delay",
            vec![
                step(vec![occupied(0)], MOVE),
                step(vec![occupied(1), clear(0)], MOVE),
                step(vec![clear(1)], DROP),
                step(vec![occupied(1)], MOVE),
                step(vec![clear(1)], RELEASE),
            ],
        ),
        scenario(
            9,
            "Reboot with a train in the section",
            vec![
                step(vec![occupied(0)], MOVE),
                step(vec![occupied(1), clear(0)], MOVE),
                reboot(),
                step(vec![clear(1)], RELEASE),
            ],
        ),
        scenario(
            11,
            "Reboot using the remembered state of each block",
            vec![
                reboot(),
                step(vec![occupied(east)], MOVE),
                reboot(),
                step(vec![clear(east)], RELEASE),
            ],
        ),
    ]
}

fn scenario(number: u8, name: &'static str, steps: Vec<Step>) -> Scenario {
    Scenario { number, name, steps }
}

fn step(changes: Vec<BlockChange>, wait: Duration) -> Step {
    Step { action: Action::Blocks(changes), wait }
}

fn reboot() -> Step {
    Step { action: Action::Reboot, wait: RESTARTED }
}

fn occupied(index: usize) -> BlockChange {
    BlockChange { index, clear: false }
}

fn clear(index: usize) -> BlockChange {
    BlockChange { index, clear: true }
}

/// Moves a train along `path`, occupying each next block before leaving the
/// last.
fn run(path: &[usize]) -> Vec<Step> {
    path.windows(2)
        .map(|pair| step(vec![occupied(pair[1]), clear(pair[0])], MOVE))
        .collect()
}

fn enter_and_run(path: &[usize]) -> Vec<Step> {
    let mut steps = vec![step(vec![occupied(path[0])], MOVE)];
    steps.extend(run(path));
    steps
}

/// A train all the way through and out.
fn through(path: &[usize]) -> Vec<Step> {
    let mut steps = enter_and_run(path);
    steps.push(step(vec![clear(path[path.len() - 1])], RELEASE));
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use bowties_core::automaton::tower::generator::generate_within;
    use bowties_core::automaton::tower::simulator::TowerSim;
    use bowties_core::automaton::tower::GROUP_BYTES;
    use bowties_core::signaling::apb::{apb_automaton, Section};

    /// Eastward and westward permitted.
    const FREE: (bool, bool) = (true, true);
    const EAST: (bool, bool) = (true, false);
    const WEST: (bool, bool) = (false, true);
    const HELD: (bool, bool) = (false, false);

    /// The permissions after each step, from the simulated program.
    fn simulate(blocks: usize, scenario: &Scenario) -> Vec<(bool, bool)> {
        let section = Section::new((1..=blocks).map(|n| n.to_string()).collect());
        let program = generate_within(&apb_automaton(&section).unwrap(), GROUP_BYTES).unwrap();
        let groups: Vec<&str> = program.groups.iter().map(String::as_str).collect();
        let load = |clear: &[bool]| {
            let mut sim = TowerSim::load(&groups).unwrap();
            for ((_, address), clear) in program.inputs.iter().zip(clear) {
                sim.set_input(address, *clear);
            }
            sim
        };
        let permitted = |sim: &TowerSim| (sim.output("Q0.0"), sim.output("Q0.1"));

        let mut clear = vec![true; blocks];
        let mut sim = load(&clear);
        sim.advance(Duration::from_secs(6));
        assert_eq!(permitted(&sim), FREE);
        scenario
            .steps
            .iter()
            .map(|step| {
                match &step.action {
                    Action::Blocks(changes) => {
                        for change in changes {
                            clear[change.index] = change.clear;
                            sim.set_input(&program.inputs[change.index].1, change.clear);
                        }
                    }
                    Action::Reboot => sim = load(&clear),
                }
                sim.advance(step.wait);
                permitted(&sim)
            })
            .collect()
    }

    fn numbers(scenarios: &[Scenario]) -> Vec<u8> {
        scenarios.iter().map(|scenario| scenario.number).collect()
    }

    #[test]
    fn four_blocks_behave_as_the_state_table_says_after_every_step() {
        let expected: [(u8, Vec<(bool, bool)>); 9] = [
            // In at 1, on to 2, 3 and 4, out, released.
            (1, vec![EAST, EAST, EAST, EAST, FREE]),
            (2, vec![WEST, WEST, WEST, WEST, FREE]),
            // First to 4, second in at 1, first out, second on to 4 and out.
            (3, vec![EAST, EAST, EAST, EAST, EAST, EAST, EAST, EAST, EAST, FREE]),
            // 1, 1+2, 1, clear.
            (4, vec![EAST, EAST, EAST, FREE]),
            // 1, to 2, back to 1, clear.
            (5, vec![EAST, EAST, EAST, FREE]),
            // Both ends, clear; a middle block first, clear.
            (6, vec![HELD, FREE, HELD, FREE]),
            // In, on, dropped for 2 s, seen again, out.
            (7, vec![EAST, EAST, EAST, EAST, FREE]),
            // In, on, reboot, out.
            (9, vec![EAST, EAST, HELD, FREE]),
            // Reboot when clear; in at 4, reboot, out.
            (11, vec![FREE, WEST, HELD, FREE]),
        ];
        let scenarios = scripted(4);
        assert_eq!(numbers(&scenarios), [1, 2, 3, 4, 5, 6, 7, 9, 11]);
        for (scenario, (number, states)) in scenarios.iter().zip(expected) {
            assert_eq!(scenario.number, number);
            assert_eq!(simulate(4, scenario), states, "scenario {number}");
        }
    }

    /// A shorter section takes fewer steps to the same states.
    #[test]
    fn shorter_sections_go_through_the_same_states() {
        let expected: [(u8, Vec<(bool, bool)>); 9] = [
            (1, vec![EAST, FREE]),
            (2, vec![WEST, FREE]),
            (3, vec![EAST, FREE]),
            (4, vec![EAST, FREE]),
            (5, vec![EAST, FREE]),
            (6, vec![HELD, FREE, HELD, FREE]),
            (7, vec![EAST, FREE]),
            (9, vec![EAST, HELD, FREE]),
            (11, vec![FREE, WEST, HELD, FREE]),
        ];
        for blocks in [2, 3, 4] {
            let scenarios = scripted(blocks);
            assert_eq!(numbers(&scenarios), [1, 2, 3, 4, 5, 6, 7, 9, 11]);
            for (scenario, (number, states)) in scenarios.iter().zip(&expected) {
                let mut states = states.clone();
                // Two blocks have no middle one.
                if blocks == 2 && *number == 6 {
                    states.truncate(2);
                }
                let mut seen = simulate(blocks, scenario);
                seen.dedup();
                assert_eq!(seen, states, "scenario {number}, {blocks} blocks");
            }
        }
    }

    #[test]
    fn every_scenario_ends_released_and_never_reoccupies_near_a_release() {
        for blocks in [2, 3, 4, 8] {
            for scenario in scripted(blocks) {
                let number = scenario.number;
                let mut clear = vec![true; blocks];
                // How long the section has been clear, since it last went so.
                let mut clear_for: Option<Duration> = None;
                for step in &scenario.steps {
                    match &step.action {
                        Action::Blocks(changes) => {
                            for change in changes {
                                if let Some(gap) = clear_for.take() {
                                    let gap = gap.as_secs_f64();
                                    assert!(!(3.9..=5.6).contains(&gap), "{number}: {gap}");
                                }
                                clear[change.index] = change.clear;
                                if clear.iter().all(|c| *c) {
                                    clear_for = Some(Duration::ZERO);
                                }
                            }
                        }
                        Action::Reboot => {
                            clear_for = clear.iter().all(|c| *c).then_some(Duration::ZERO);
                        }
                    }
                    clear_for = clear_for.map(|gap| gap + step.wait);
                }
                assert!(clear.iter().all(|c| *c), "{number} ends occupied");
                let last = scenario.steps.last().unwrap();
                assert_eq!(last.wait, Duration::from_secs(7), "{number}");
                assert_eq!(simulate(blocks, &scenario).last(), Some(&FREE), "{number}");
            }
        }
    }
}
