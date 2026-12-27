//! APB against the spec's state table (Spec 026, "States of a section"): the
//! automaton and its Tower program must both match it.
//!
//! [`Table`] restates the table and shares nothing with the APB code.

use std::collections::{HashSet, VecDeque};
use std::time::Duration;

use bowties_core::automaton::tower::generator::generate_within;
use bowties_core::automaton::tower::simulator::TowerSim;
use bowties_core::automaton::tower::{GROUP_BYTES, SCAN_PERIOD};
use bowties_core::automaton::{Automaton, AutomatonRun};
use bowties_core::signaling::apb::{apb_automaton, clear_input, permitted_output, Section};
use bowties_core::signaling::TravelDirection::{Eastward, Westward};

const RELEASE: Duration = Duration::from_secs(5);
/// Well short of the release delay, even twice over.
const BRIEF: Duration = Duration::from_secs(1);
/// Past the release delay.
const LONG: Duration = Duration::from_secs(6);

/// (eastward permitted, westward permitted)
type Permitted = (bool, bool);
const HELD: Permitted = (false, false);
const BOTH: Permitted = (true, true);
const EAST_ONLY: Permitted = (true, false);
const WEST_ONLY: Permitted = (false, true);

/// Occupied blocks as bits: bit 0 is the west end block.
type Occupied = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum State {
    Holding,
    Free,
    Eastward,
    Westward,
}

#[derive(Debug, Clone, Copy)]
struct Table {
    state: State,
    /// How long every block has been clear.
    clear_for: Duration,
}

impl Table {
    const START: Table = Table {
        state: State::Holding,
        clear_for: Duration::ZERO,
    };

    fn pass(&mut self, blocks: usize, occupied: Occupied, duration: Duration) {
        if occupied == 0 {
            self.clear_for += duration;
            if self.clear_for >= RELEASE {
                self.state = State::Free;
            }
            return;
        }
        self.clear_for = Duration::ZERO;
        if self.state == State::Free {
            let (west, east) = (1, 1 << (blocks - 1));
            self.state = match occupied {
                only if only == west => State::Eastward,
                only if only == east => State::Westward,
                _ => State::Holding,
            };
        }
    }

    fn permitted(&self) -> Permitted {
        match self.state {
            State::Holding => HELD,
            State::Free => BOTH,
            State::Eastward => EAST_ONLY,
            State::Westward => WEST_ONLY,
        }
    }
}

fn block_ids(blocks: usize) -> Vec<String> {
    (1..=blocks).map(|n| format!("block-{n}")).collect()
}

fn section(blocks: usize) -> Automaton {
    apb_automaton(&Section::new(block_ids(blocks))).unwrap()
}

fn permitted(run: &AutomatonRun) -> Permitted {
    (
        run.output(permitted_output(&Eastward)),
        run.output(permitted_output(&Westward)),
    )
}

/// The automaton and its program, freshly started and run scan by scan.
#[derive(Clone)]
struct Board<'a> {
    run: AutomatonRun<'a>,
    sim: TowerSim,
    /// Per block: the automaton's input name and the program's address.
    inputs: Vec<(String, String)>,
    outputs: [String; 2],
    /// Logic groups the program takes.
    groups: usize,
}

impl<'a> Board<'a> {
    fn start(automaton: &'a Automaton, blocks: usize, group_bytes: usize) -> Self {
        let program = generate_within(automaton, group_bytes).unwrap();
        let groups: Vec<&str> = program.groups.iter().map(String::as_str).collect();
        let address = |entries: &[(String, String)], name: &str| {
            let entry = entries.iter().find(|(entry, _)| entry == name);
            entry.expect("addressed").1.clone()
        };
        Self {
            run: AutomatonRun::new(automaton),
            sim: TowerSim::load(&groups).unwrap(),
            inputs: block_ids(blocks)
                .iter()
                .map(|id| clear_input(id))
                .map(|name| (name.clone(), address(&program.inputs, &name)))
                .collect(),
            outputs: [Eastward, Westward]
                .map(|d| address(&program.outputs, permitted_output(&d))),
            groups: program.groups.len(),
        }
    }

    /// The detector of block `index` (0 is the west end) reports.
    fn report(&mut self, index: usize, clear: bool) {
        let (name, address) = &self.inputs[index];
        self.run.set_input(name, clear);
        self.sim.set_input(address, clear);
    }

    fn occupy(&mut self, occupied: Occupied) {
        for index in 0..self.inputs.len() {
            self.report(index, occupied & (1 << index) == 0);
        }
    }

    /// Let time pass, requiring the two to agree on every scan.
    fn wait(&mut self, duration: Duration) -> Permitted {
        for scan in 0..duration.as_millis() / SCAN_PERIOD.as_millis() {
            self.run.evaluate(SCAN_PERIOD);
            self.sim.advance(SCAN_PERIOD);
            let [east, west] = &self.outputs;
            assert_eq!(
                (self.sim.output(east), self.sim.output(west)),
                permitted(&self.run),
                "program and automaton differ at scan {scan}"
            );
        }
        permitted(&self.run)
    }

    fn pass(&mut self, occupied: Occupied, duration: Duration) -> Permitted {
        self.occupy(occupied);
        self.wait(duration)
    }
}

#[test]
fn every_reachable_state_matches_the_state_table() {
    // The last case splits the program over two Logic groups.
    for (blocks, budget) in [(2, GROUP_BYTES), (3, GROUP_BYTES), (4, GROUP_BYTES), (4, 150)] {
        let automaton = section(blocks);
        let every_occupancy = 0..(1 << blocks) as Occupied;
        let mut seen = HashSet::new();
        let mut queue = VecDeque::new();

        // A restart with any blocks occupied: the Tower remembers its inputs.
        let restarted = Board::start(&automaton, blocks, budget);
        assert_eq!(restarted.groups > 1, budget < GROUP_BYTES);
        let mut from = vec![(restarted, Table::START, String::from("restart"))];

        loop {
            for (board, table, path) in from {
                for occupied in every_occupancy.clone() {
                    for duration in [BRIEF, LONG] {
                        let (mut board, mut table) = (board.clone(), table);
                        let path = format!("{path}, {occupied:0blocks$b} for {duration:?}");
                        table.pass(blocks, occupied, duration);
                        let actual = board.pass(occupied, duration);

                        assert_eq!(actual, table.permitted(), "{path}");
                        assert!(occupied == 0 || actual != BOTH, "{path}");
                        if seen.insert((table.state, occupied)) {
                            queue.push_back((board, table, path));
                        }
                    }
                }
            }
            match queue.pop_front() {
                Some(next) => from = vec![next],
                None => break,
            }
        }

        // Holding, Eastward and Westward with any occupancy; Free only clear.
        assert_eq!(seen.len(), 3 * (1 << blocks) + 1, "{blocks} blocks");
    }
}

/// Start up clear, then pass through each occupancy in turn.
fn assert_trace(blocks: usize, trace: &[(Occupied, Duration, Permitted)]) {
    let automaton = section(blocks);
    let mut board = Board::start(&automaton, blocks, GROUP_BYTES);
    assert_eq!(board.pass(0, LONG), BOTH);
    for (step, &(occupied, duration, expected)) in trace.iter().enumerate() {
        assert_eq!(board.pass(occupied, duration), expected, "step {step}");
    }
}

#[test]
fn a_direction_is_kept_until_the_section_has_stayed_clear() {
    // Following: a second train enters behind the first.
    assert_trace(
        3,
        &[
            (0b001, BRIEF, EAST_ONLY),
            (0b010, BRIEF, EAST_ONLY),
            (0b101, BRIEF, EAST_ONLY),
            (0b110, BRIEF, EAST_ONLY),
            (0b100, BRIEF, EAST_ONLY),
            (0, LONG, BOTH),
        ],
    );
    // Backing out the way it came.
    assert_trace(
        3,
        &[
            (0b001, BRIEF, EAST_ONLY),
            (0b011, BRIEF, EAST_ONLY),
            (0b001, BRIEF, EAST_ONLY),
            (0, LONG, BOTH),
        ],
    );
    // Reversing inside: the first direction stays until the section clears.
    assert_trace(
        3,
        &[
            (0b100, BRIEF, WEST_ONLY),
            (0b010, LONG, WEST_ONLY),
            (0b100, BRIEF, WEST_ONLY),
            (0, LONG, BOTH),
        ],
    );
    // Detection drops briefly, twice: neither drop releases the section.
    assert_trace(
        3,
        &[
            (0b001, BRIEF, EAST_ONLY),
            (0b010, LONG, EAST_ONLY),
            (0, BRIEF * 3, EAST_ONLY),
            (0b010, BRIEF, EAST_ONLY),
            (0, BRIEF * 3, EAST_ONLY),
            (0b010, BRIEF, EAST_ONLY),
        ],
    );
}

#[test]
fn a_direction_that_cannot_be_known_holds_both() {
    // Both ends together, and a middle block first.
    assert_trace(3, &[(0b101, LONG, HELD), (0b001, BRIEF, HELD), (0, LONG, BOTH)]);
    assert_trace(3, &[(0b010, LONG, HELD), (0, BRIEF, HELD), (0, LONG, BOTH)]);
}

#[test]
fn a_section_too_long_for_one_logic_group_matches_the_state_table() {
    const BLOCKS: usize = 8;
    let automaton = section(BLOCKS);
    assert!(Board::start(&automaton, BLOCKS, GROUP_BYTES).groups > 1);

    // A train each way, a block at a time, its length spanning two.
    let eastbound: Vec<Occupied> = (0..BLOCKS)
        .flat_map(|block| [1 << block, (0b11 << block) & 0xff])
        .collect();
    let westbound = eastbound.iter().map(|occupied| occupied.reverse_bits() >> 24);
    for (train, expected) in [(eastbound.clone(), EAST_ONLY), (westbound.collect(), WEST_ONLY)] {
        let mut trace: Vec<_> = train.iter().map(|&o| (o, BRIEF, expected)).collect();
        trace.push((0, LONG, BOTH));
        assert_trace(BLOCKS, &trace);
    }
    // Entries that give no direction: both ends together, and a middle block.
    assert_trace(BLOCKS, &[(0b1000_0001, LONG, HELD), (1, BRIEF, HELD), (0, LONG, BOTH)]);
    assert_trace(BLOCKS, &[(0b0001_0000, LONG, HELD), (0, BRIEF, HELD), (0, LONG, BOTH)]);
}

#[test]
fn a_detector_that_never_reports_keeps_both_held() {
    for blocks in 2..=4 {
        let automaton = section(blocks);
        for silent in 0..blocks {
            let mut board = Board::start(&automaton, blocks, GROUP_BYTES);
            for index in (0..blocks).filter(|index| *index != silent) {
                board.report(index, true);
            }
            assert_eq!(board.wait(RELEASE * 4), HELD, "block {silent} of {blocks}");
        }
    }
}

#[test]
fn results_do_not_depend_on_how_often_the_automaton_is_evaluated() {
    let script: [(Occupied, Duration); 10] = [
        (0b111, BRIEF),
        (0, LONG),
        (0b001, BRIEF),
        (0b010, BRIEF),
        (0, BRIEF),
        (0b100, BRIEF),
        (0, LONG),
        (0b100, BRIEF),
        (0b101, BRIEF),
        (0, LONG),
    ];
    let automaton = section(3);
    let ids = block_ids(3);

    for tick in [SCAN_PERIOD, Duration::from_millis(700), LONG] {
        let mut run = AutomatonRun::new(&automaton);
        let mut table = Table::START;
        for (part, &(occupied, duration)) in script.iter().enumerate() {
            for (index, id) in ids.iter().enumerate() {
                run.set_input(&clear_input(id), occupied & (1 << index) == 0);
            }
            // The change is seen at once, then time passes in ticks.
            run.evaluate(Duration::ZERO);
            let mut remaining = duration;
            while !remaining.is_zero() {
                let step = tick.min(remaining);
                run.evaluate(step);
                remaining -= step;
            }
            table.pass(3, occupied, duration);
            assert_eq!(permitted(&run), table.permitted(), "part {part}, tick {tick:?}");
        }
    }
}

#[test]
fn a_section_needs_two_or_more_different_blocks() {
    let rejected = |ids: &[&str]| {
        let ids = ids.iter().map(|id| id.to_string()).collect();
        apb_automaton(&Section::new(ids)).is_err()
    };
    assert!(rejected(&[]));
    assert!(rejected(&["a"]));
    assert!(rejected(&["a", "a"]));
    assert!(rejected(&["a", "b", "a"]));
    assert!(!rejected(&["a", "b"]));
}
