//! The record of a run, and the judge that replays it through the simulator.

use std::fmt;
use std::time::Duration;

use bowties_core::automaton::tower::generator::TowerProgram;
use bowties_core::automaton::tower::simulator::TowerSim;
use bowties_core::automaton::tower::SCAN_PERIOD;
use bowties_core::signaling::apb::permitted_output;
use bowties_core::signaling::TravelDirection;

/// How late a held direction may be seen.
const HELD_LATE: Duration = Duration::from_secs(1);
/// The board's timer counts whole seconds, so it releases 4 to 5 s after the
/// section clears where the simulator takes exactly 5 s.
const RELEASE_EARLY: Duration = Duration::from_millis(1100);
const RELEASE_LATE: Duration = Duration::from_millis(600);
/// How long after a restart the board's announcements are not judged.
const SETTLING: Duration = Duration::from_secs(2);
/// Extra slack for a release timed from a restart, as it is not known when the
/// board read its inputs.
const RESTART_SLACK: Duration = Duration::from_secs(2);
/// A block occupied this long after the section went clear may or may not find
/// it released.
const UNSURE_FROM: Duration = Duration::from_millis(3900);
const UNSURE_TO: Duration = Duration::from_millis(5600);
/// Trains this close together may reach the board one at a time or at once.
const NEARLY_TOGETHER: Duration = Duration::from_millis(100);
/// Long enough for the simulator to release a clear section.
const WARM_UP: Duration = Duration::from_secs(6);

const DIRECTIONS: [TravelDirection; 2] = [TravelDirection::Eastward, TravelDirection::Westward];

/// Something seen or done during a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// An occupancy event on the bus, faked or a detector's. Blocks count from
    /// 0 at the west end.
    Block { index: usize, clear: bool },
    /// The Tower announced itself after a reboot or power-up.
    Restart,
    /// A permission event from the Tower.
    Output { direction: TravelDirection, permitted: bool },
    /// The Tower's reply when asked for its present output state.
    Answer { direction: TravelDirection, permitted: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// From the start of the run.
    pub at: Duration,
    pub event: Event,
}

/// What happened during a run. Entries at the same time keep their order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timeline {
    pub entries: Vec<Entry>,
}

impl Timeline {
    pub fn push(&mut self, at: Duration, event: Event) {
        self.entries.push(Entry { at, event });
    }
}

/// One way the Tower and the simulator disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    Early { direction: TravelDirection, permitted: bool, expected: Duration, seen: Duration },
    Late { direction: TravelDirection, permitted: bool, expected: Duration, seen: Duration },
    Missing { direction: TravelDirection, permitted: bool, expected: Duration },
    Unexpected { direction: TravelDirection, permitted: bool, seen: Duration },
    /// The Tower said its output was `permitted` when it should not have been.
    WrongState { direction: TravelDirection, permitted: bool, at: Duration },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail(Vec<Difference>),
    /// The board and the simulator may rightly differ.
    Inconclusive(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub outcome: Outcome,
    /// The longest an out-of-date announcement stood after a restart before
    /// the Tower corrected it.
    pub out_of_date: Option<Duration>,
}

/// Compares the Tower's outputs in `timeline` with the simulator's.
///
/// `start_clear` is each block's state at the start, west to east, when a clear
/// section has been released. `end` is when watching stopped.
///
/// Panics if the program does not load, or does not fit the blocks.
pub fn judge(
    program: &TowerProgram,
    start_clear: &[bool],
    timeline: &Timeline,
    end: Duration,
) -> Verdict {
    let mut entries = timeline.entries.clone();
    entries.sort_by_key(|entry| entry.at);

    let replay = replay(program, start_clear, &entries, end);
    let restarts: Vec<Duration> = entries
        .iter()
        .filter(|entry| entry.event == Event::Restart)
        .map(|entry| entry.at)
        .collect();
    let settling = |at| restarts.iter().any(|&r| at >= r && at < r + SETTLING);

    let mut differences = Vec::new();
    let mut out_of_date = None;
    for (side, direction) in DIRECTIONS.iter().enumerate() {
        let expected: Vec<&Change> = replay.changes.iter().filter(|c| c.side == side).collect();
        let mut seen = Vec::new();
        for entry in &entries {
            match &entry.event {
                Event::Output { direction: d, permitted } if d == direction && !settling(entry.at) => {
                    seen.push((entry.at, *permitted));
                }
                Event::Answer { direction: d, permitted } if d == direction && !settling(entry.at) => {
                    let changing = expected.iter().any(|c| c.covers(entry.at));
                    if !changing && *permitted != replay.permitted(side, entry.at) {
                        differences.push(wrong_state(direction, *permitted, entry.at));
                    }
                }
                _ => {}
            }
        }
        compare(direction, &expected, &seen, end, &mut differences);

        for &restart in &restarts {
            let settled = restart + SETTLING;
            let said: Vec<(Duration, bool)> = entries
                .iter()
                .filter(|entry| entry.at >= restart && entry.at < settled)
                .filter_map(|entry| match &entry.event {
                    Event::Output { direction: d, permitted }
                    | Event::Answer { direction: d, permitted }
                        if d == direction =>
                    {
                        Some((entry.at, *permitted))
                    }
                    _ => None,
                })
                .collect();
            for (index, &(at, permitted)) in said.iter().enumerate() {
                // The simulator shows a restart from the scan that follows it.
                if permitted == replay.permitted(side, at + SCAN_PERIOD) {
                    continue;
                }
                if let Some(&(corrected, _)) =
                    said[index + 1..].iter().find(|(_, later)| *later != permitted)
                {
                    out_of_date = out_of_date.max(Some(corrected - at));
                }
            }
            if let Some(&(_, permitted)) = said.last() {
                let changing = expected.iter().any(|c| c.covers(settled));
                if settled <= end && !changing && permitted != replay.permitted(side, settled) {
                    differences.push(wrong_state(direction, permitted, settled));
                }
            }
        }
    }
    differences.sort_by_key(Difference::time);

    let unseen = replay.together.iter().find(|pair| {
        !differences.is_empty() && differences.iter().all(|d| pair.explains(d.time()))
    });
    let outcome = match (replay.unsure, unseen) {
        (Some(at), _) => Outcome::Inconclusive(format!(
            "a block was occupied at {}, about when the section was being released",
            seconds(at)
        )),
        (None, _) if differences.is_empty() => Outcome::Pass,
        (None, Some(pair)) => Outcome::Inconclusive(format!(
            "blocks were occupied {} ms apart at {}, so the Tower may have seen them one at a time",
            pair.apart.as_millis(),
            seconds(pair.at)
        )),
        (None, None) => Outcome::Fail(differences),
    };
    Verdict { outcome, out_of_date }
}

/// An output change the simulator predicts.
struct Change {
    side: usize,
    permitted: bool,
    at: Duration,
    /// How long before and after `at` it may be seen.
    early: Duration,
    late: Duration,
    /// Around a restart the board need not announce it.
    optional: bool,
}

impl Change {
    fn earliest(&self) -> Duration {
        self.at.saturating_sub(self.early)
    }

    fn latest(&self) -> Duration {
        self.at + self.late
    }

    fn covers(&self, time: Duration) -> bool {
        time >= self.earliest() && time <= self.latest()
    }
}

/// Blocks of a released section occupied nearly at once.
struct Together {
    at: Duration,
    apart: Duration,
    /// When the section was next released, after which it cannot matter.
    until: Option<Duration>,
}

impl Together {
    fn explains(&self, time: Duration) -> bool {
        time + SCAN_PERIOD >= self.at && self.until.is_none_or(|until| time <= until)
    }
}

struct Replay {
    initial: [bool; 2],
    /// In time order.
    changes: Vec<Change>,
    /// When a block was occupied too near a release to say what happens.
    unsure: Option<Duration>,
    together: Vec<Together>,
}

impl Replay {
    fn permitted(&self, side: usize, time: Duration) -> bool {
        self.changes
            .iter()
            .take_while(|change| change.at <= time)
            .filter(|change| change.side == side)
            .last()
            .map_or(self.initial[side], |change| change.permitted)
    }
}

/// Runs the simulator a scan at a time through the blocks and restarts.
fn replay(
    program: &TowerProgram,
    start_clear: &[bool],
    entries: &[Entry],
    end: Duration,
) -> Replay {
    let groups: Vec<&str> = program.groups.iter().map(String::as_str).collect();
    let fresh = TowerSim::load(&groups).expect("a generated program loads");
    let inputs: Vec<&str> = program.inputs.iter().map(|(_, address)| address.as_str()).collect();
    assert_eq!(inputs.len(), start_clear.len(), "one start state for each block");
    let outputs = DIRECTIONS.map(|direction| {
        let name = permitted_output(&direction);
        let (_, address) = program
            .outputs
            .iter()
            .find(|(output, _)| output == name)
            .expect("an APB program publishes both directions");
        address.as_str()
    });
    let load = |clear: &[bool]| {
        let mut sim = fresh.clone();
        for (address, clear) in inputs.iter().zip(clear) {
            sim.set_input(address, *clear);
        }
        sim
    };

    let mut clear = start_clear.to_vec();
    let mut sim = load(&clear);
    sim.advance(WARM_UP);
    let initial = outputs.map(|address| sim.output(address));

    let mut replay = Replay { initial, changes: Vec::new(), unsure: None, together: Vec::new() };
    let mut now = initial;
    // When the section last went all clear, and how much later than that the
    // board's release might be timed from.
    let mut cleared: Option<(Duration, Duration)> = None;
    let mut restarted: Option<Duration> = None;
    // Whether any block has changed since the last restart had settled.
    let mut moved = false;
    // The first occupation of a released section, while another may join it.
    let mut first: Option<(Duration, usize)> = None;
    let mut pending = entries.iter().peekable();
    let mut time = Duration::ZERO;
    while time <= end {
        // Occupations within a scan of the first are applied with it.
        let mut with_first: Option<Duration> = None;
        while let Some(entry) = pending.next_if(|entry| {
            entry.at <= time
                || with_first.is_some_and(|limit| {
                    entry.at <= limit
                        && !matches!(entry.event, Event::Block { clear: true, .. } | Event::Restart)
                })
        }) {
            match entry.event {
                Event::Block { index, clear: is_clear } => {
                    if clear[index] == is_clear {
                        continue;
                    }
                    let all_clear = clear.iter().all(|c| *c);
                    if let (true, Some((since, slack))) = (all_clear, cleared) {
                        let gap = entry.at - since;
                        if gap + slack >= UNSURE_FROM && gap <= UNSURE_TO + slack {
                            replay.unsure.get_or_insert(entry.at);
                        }
                    }
                    if !is_clear {
                        match first {
                            _ if all_clear && now == [true, true] => {
                                first = Some((entry.at, index));
                                with_first = Some(entry.at + SCAN_PERIOD);
                            }
                            Some((at, block)) if block != index => {
                                let apart = entry.at - at;
                                if apart <= NEARLY_TOGETHER {
                                    replay.together.push(Together { at, apart, until: None });
                                    first = None;
                                }
                            }
                            _ => {}
                        }
                    }
                    clear[index] = is_clear;
                    sim.set_input(inputs[index], is_clear);
                    // Soon after a restart this is a detector saying what it
                    // sees, which the Tower may have learned at another time.
                    let told = restarted.is_some_and(|restart| entry.at < restart + SETTLING);
                    moved |= !told;
                    let slack = if told { RESTART_SLACK } else { Duration::ZERO };
                    cleared = clear.iter().all(|c| *c).then_some((entry.at, slack));
                }
                Event::Restart => {
                    sim = load(&clear);
                    restarted = Some(entry.at);
                    moved = false;
                    cleared = clear.iter().all(|c| *c).then_some((entry.at, RESTART_SLACK));
                }
                Event::Output { .. } | Event::Answer { .. } => {}
            }
        }
        sim.advance(SCAN_PERIOD);
        for (side, address) in outputs.iter().enumerate() {
            let permitted = sim.output(address);
            if permitted == now[side] {
                continue;
            }
            now[side] = permitted;
            let slack = match restarted {
                Some(_) if permitted && !moved => RESTART_SLACK,
                _ => Duration::ZERO,
            };
            // A change is seen no sooner than its cause, which this scan may
            // trail by up to a scan.
            let (early, late) = match permitted {
                true => (RELEASE_EARLY + slack, RELEASE_LATE + slack),
                false => (SCAN_PERIOD, HELD_LATE),
            };
            let optional = entries.iter().any(|entry| {
                entry.event == Event::Restart
                    && time + late >= entry.at
                    && time < entry.at + SETTLING
            });
            replay.changes.push(Change { side, permitted, at: time, early, late, optional });
        }
        if now == [true, true] && clear.iter().all(|c| *c) {
            for pair in replay.together.iter_mut().filter(|pair| pair.at < time) {
                pair.until.get_or_insert(time + RELEASE_LATE);
            }
        }
        time += SCAN_PERIOD;
    }
    replay
}

/// Pairs the changes seen in one direction with those expected, in order.
fn compare(
    direction: &TravelDirection,
    expected: &[&Change],
    seen: &[(Duration, bool)],
    end: Duration,
    differences: &mut Vec<Difference>,
) {
    // For each expected change, the output seen in time for it.
    let mut matched: Vec<Option<usize>> = Vec::new();
    let mut next = 0;
    for change in expected {
        let found = (next..seen.len())
            .find(|&i| seen[i].1 == change.permitted && change.covers(seen[i].0));
        if let Some(i) = found {
            next = i + 1;
        }
        matched.push(found);
    }

    // What is left between two matches is paired by value, as early or late.
    let mut used = vec![false; seen.len()];
    matched.iter().flatten().for_each(|&i| used[i] = true);
    let mut from = 0;
    for (index, change) in expected.iter().enumerate() {
        if let Some(i) = matched[index] {
            from = i + 1;
            continue;
        }
        let to = matched[index..].iter().flatten().next().copied().unwrap_or(seen.len());
        let found = (from..to).find(|&i| !used[i] && seen[i].1 == change.permitted);
        let (direction, permitted, at) = (direction.clone(), change.permitted, change.at);
        match found {
            Some(i) => {
                used[i] = true;
                from = i + 1;
                let seen = seen[i].0;
                differences.push(if seen < at {
                    Difference::Early { direction, permitted, expected: at, seen }
                } else {
                    Difference::Late { direction, permitted, expected: at, seen }
                });
            }
            None if !change.optional && change.latest() <= end => {
                differences.push(Difference::Missing { direction, permitted, expected: at });
            }
            None => {}
        }
    }

    for (&(at, permitted), used) in seen.iter().zip(used) {
        if !used {
            let direction = direction.clone();
            differences.push(Difference::Unexpected { direction, permitted, seen: at });
        }
    }
}

fn wrong_state(direction: &TravelDirection, permitted: bool, at: Duration) -> Difference {
    Difference::WrongState { direction: direction.clone(), permitted, at }
}

impl Difference {
    /// When it happened, or should have.
    fn time(&self) -> Duration {
        match *self {
            Difference::Early { seen, .. }
            | Difference::Late { seen, .. }
            | Difference::Unexpected { seen, .. } => seen,
            Difference::Missing { expected, .. } => expected,
            Difference::WrongState { at, .. } => at,
        }
    }
}

fn seconds(time: Duration) -> String {
    format!("{:.2} s", time.as_secs_f64())
}

/// `eastward false`, as the outputs are published.
pub(crate) fn output_name(direction: &TravelDirection, permitted: bool) -> String {
    let direction = match direction {
        TravelDirection::Eastward => "eastward",
        TravelDirection::Westward => "westward",
    };
    format!("{direction} {permitted}")
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Difference::Early { direction, permitted, expected, seen }
            | Difference::Late { direction, permitted, expected, seen } => {
                let name = if seen < expected { "Early" } else { "Late" };
                let output = output_name(direction, *permitted);
                let (seen, expected) = (seconds(*seen), seconds(*expected));
                write!(f, "{name}: {output} at {seen}, expected at {expected}")
            }
            Difference::Missing { direction, permitted, expected } => {
                let output = output_name(direction, *permitted);
                write!(f, "Missing: {output}, expected at {}", seconds(*expected))
            }
            Difference::Unexpected { direction, permitted, seen } => {
                let output = output_name(direction, *permitted);
                write!(f, "Unexpected: {output} at {}", seconds(*seen))
            }
            Difference::WrongState { direction, permitted, at } => {
                let output = output_name(direction, *permitted);
                write!(f, "WrongState: the Tower had {output} at {}", seconds(*at))
            }
        }
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.outcome {
            Outcome::Pass => f.write_str("Pass")?,
            Outcome::Fail(differences) => {
                f.write_str("Fail")?;
                for difference in differences {
                    write!(f, "\n  {difference}")?;
                }
            }
            Outcome::Inconclusive(reason) => write!(f, "Inconclusive: {reason}")?,
        }
        if let Some(time) = self.out_of_date {
            write!(f, "\nAn out-of-date announcement stood for {}", seconds(time))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bowties_core::automaton::tower::generator::generate_within;
    use bowties_core::automaton::tower::GROUP_BYTES;
    use bowties_core::signaling::apb::{apb_automaton, Section};
    use Difference::*;
    use TravelDirection::{Eastward as E, Westward as W};

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn program() -> TowerProgram {
        let section = Section::new((1..=4).map(|n| n.to_string()).collect());
        generate_within(&apb_automaton(&section).unwrap(), GROUP_BYTES).unwrap()
    }

    fn block(index: usize, clear: bool) -> Event {
        Event::Block { index, clear }
    }

    fn output(direction: TravelDirection, permitted: bool) -> Event {
        Event::Output { direction, permitted }
    }

    fn answer(direction: TravelDirection, permitted: bool) -> Event {
        Event::Answer { direction, permitted }
    }

    fn run(entries: &[(u64, Event)]) -> Timeline {
        let mut timeline = Timeline::default();
        for (at, event) in entries {
            timeline.push(ms(*at), event.clone());
        }
        timeline
    }

    fn judged(start: [bool; 4], entries: &[(u64, Event)]) -> Verdict {
        judge(&program(), &start, &run(entries), ms(20_000))
    }

    const CLEAR: [bool; 4] = [true; 4];

    /// Eastbound through four blocks: west held at 1 s, and released 5 s after
    /// the section clears at 6 s. `extra` is added in time order.
    fn eastbound(release_at: u64, extra: &[(u64, Event)]) -> Vec<(u64, Event)> {
        let mut entries = vec![
            (1000, block(0, false)),
            (1060, output(W, false)),
            (2000, block(1, false)),
            (2010, block(0, true)),
            (3000, block(2, false)),
            (3010, block(1, true)),
            (4000, block(3, false)),
            (4010, block(2, true)),
            (6000, block(3, true)),
            (release_at, output(W, true)),
        ];
        entries.extend_from_slice(extra);
        entries.sort_by_key(|(at, _)| *at);
        entries
    }

    fn differences(entries: &[(u64, Event)]) -> Vec<Difference> {
        match judged(CLEAR, entries).outcome {
            Outcome::Fail(differences) => differences,
            other => panic!("expected a failure, not {other:?}"),
        }
    }

    #[test]
    fn a_train_the_board_follows_passes() {
        let verdict = judged(CLEAR, &eastbound(10_800, &[]));
        assert_eq!(verdict, Verdict { outcome: Outcome::Pass, out_of_date: None });
        assert_eq!(verdict.to_string(), "Pass");
        assert_eq!(judged(CLEAR, &eastbound(10_100, &[])).outcome, Outcome::Pass, "4.1 s");
        let right = [(500, answer(W, true)), (5000, answer(W, false)), (5000, answer(E, true))];
        assert_eq!(judged(CLEAR, &eastbound(10_800, &right)).outcome, Outcome::Pass);
        // While the state is changing either answer is right.
        let changing = [(10_700, answer(W, false))];
        assert_eq!(judged(CLEAR, &eastbound(10_800, &changing)).outcome, Outcome::Pass);
    }

    #[test]
    fn a_release_outside_four_to_five_seconds_is_named() {
        let found = differences(&eastbound(9500, &[]));
        assert!(
            matches!(found[..], [Early { direction: W, permitted: true, seen, .. }] if seen == ms(9500)),
            "{found:?}"
        );
        let found = differences(&eastbound(12_000, &[]));
        assert!(
            matches!(found[..], [Late { direction: W, permitted: true, seen, .. }] if seen == ms(12_000)),
            "{found:?}"
        );
    }

    #[test]
    fn missing_extra_and_swapped_events_are_named() {
        let mut entries = eastbound(10_800, &[]);
        entries.remove(1);
        let found = differences(&entries);
        assert!(
            matches!(found[..], [Missing { direction: W, permitted: false, .. }]),
            "{found:?}"
        );

        let found = differences(&eastbound(10_800, &[(3500, output(E, false))]));
        assert_eq!(found, [Unexpected { direction: E, permitted: false, seen: ms(3500) }]);

        let mut entries = eastbound(10_800, &[]);
        entries[1].1 = output(E, false);
        let found = differences(&entries);
        assert!(
            matches!(
                found[..],
                [
                    Missing { direction: W, permitted: false, .. },
                    Unexpected { direction: E, permitted: false, .. }
                ]
            ),
            "{found:?}"
        );
        let text = judged(CLEAR, &entries).to_string();
        assert!(text.contains("Fail"), "{text}");
        assert!(text.contains("Unexpected: eastward false at 1.06 s"), "{text}");
        assert!(text.contains("Missing: westward false"), "{text}");
    }

    #[test]
    fn a_wrong_answer_is_a_wrong_state() {
        let found = differences(&eastbound(10_800, &[(5000, answer(W, true))]));
        assert_eq!(found, [WrongState { direction: W, permitted: true, at: ms(5000) }]);
    }

    #[test]
    fn a_section_not_clear_at_the_start_is_held_until_released() {
        let start = [true, false, true, true];
        let entries = [
            (500, answer(E, false)),
            (500, answer(W, false)),
            (1000, block(1, true)),
            (5500, output(E, true)),
            (5500, output(W, true)),
        ];
        assert_eq!(judged(start, &entries).outcome, Outcome::Pass);
    }

    /// Rebooted at 3 s with a train in block 1, which leaves at 6 s.
    #[test]
    fn a_stale_announcement_after_a_restart_is_timed_not_failed() {
        let entries = [
            (1000, block(0, false)),
            (1060, output(W, false)),
            (3000, Event::Restart),
            (3000, output(E, true)),
            (3400, output(E, false)),
            (6000, block(0, true)),
            (10_800, output(E, true)),
            (10_800, output(W, true)),
        ];
        assert_eq!(
            judged(CLEAR, &entries),
            Verdict { outcome: Outcome::Pass, out_of_date: Some(ms(400)) }
        );
    }

    /// The Tower announces as it restarts, before its first scan.
    #[test]
    fn an_announcement_in_the_same_scan_as_the_restart_is_timed() {
        let entries = [
            (1000, block(0, false)),
            (1060, output(W, false)),
            (3013, Event::Restart),
            (3013, output(E, true)),
            (3413, output(E, false)),
        ];
        assert_eq!(judged(CLEAR, &entries).out_of_date, Some(ms(400)));
    }

    /// A detector's answer after a restart may tell the judge what the Tower
    /// had already learned.
    #[test]
    fn a_release_after_a_detector_answers_a_restart_keeps_the_slack() {
        let restarted = [
            (500, block(0, false)),
            (560, output(W, false)),
            (3000, Event::Restart),
            (4500, block(0, true)),
        ];
        let mut entries = restarted.to_vec();
        entries.extend([(7500, output(E, true)), (7500, output(W, true))]);
        assert_eq!(judged(CLEAR, &entries).outcome, Outcome::Pass);
        let mut entries = restarted.to_vec();
        entries.push((8000, block(3, false)));
        let outcome = judged(CLEAR, &entries).outcome;
        assert!(matches!(outcome, Outcome::Inconclusive(_)), "{outcome:?}");
    }

    #[test]
    fn a_wrong_state_left_after_a_restart_fails() {
        let entries = [
            (1000, block(0, false)),
            (1060, output(W, false)),
            (3000, Event::Restart),
            (3100, output(E, true)),
        ];
        let found = differences(&entries);
        assert!(
            matches!(found[..], [WrongState { direction: E, permitted: true, .. }]),
            "{found:?}"
        );
    }

    #[test]
    fn a_release_timed_from_a_restart_has_extra_slack() {
        let rebooted = |release_at| {
            [
                (1000, Event::Restart),
                (release_at, output(E, true)),
                (release_at, output(W, true)),
            ]
        };
        for release_at in [3000, 8500] {
            assert_eq!(judged(CLEAR, &rebooted(release_at)).outcome, Outcome::Pass, "{release_at}");
        }
        assert_ne!(judged(CLEAR, &rebooted(9000)).outcome, Outcome::Pass);
    }

    #[test]
    fn a_train_arriving_about_as_the_section_releases_is_inconclusive() {
        let verdict = judged(CLEAR, &eastbound(10_800, &[(10_500, block(0, false))]));
        let Outcome::Inconclusive(reason) = verdict.outcome else {
            panic!("{verdict:?}");
        };
        assert!(reason.contains("10.50 s"), "{reason}");
    }

    /// Trains at both ends, the second `apart` after the first, then both
    /// leave. The board holds both directions unless `chose_east`.
    fn both_ends(apart: u64, chose_east: bool) -> Vec<(u64, Event)> {
        let mut entries = vec![(1018, block(0, false)), (1018 + apart, block(3, false))];
        if !chose_east {
            entries.push((1080, output(E, false)));
        }
        entries.push((1080, output(W, false)));
        entries.extend([(2000, block(0, true)), (2000, block(3, true))]);
        if !chose_east {
            entries.push((6800, output(E, true)));
        }
        entries.push((6800, output(W, true)));
        entries.sort_by_key(|(at, _)| *at);
        entries
    }

    #[test]
    fn occupations_within_a_scan_are_simulated_together() {
        // A scan boundary at 1020 ms falls between the two.
        assert_eq!(judged(CLEAR, &both_ends(5, false)).outcome, Outcome::Pass);
    }

    #[test]
    fn a_board_that_may_have_seen_near_occupations_one_at_a_time_is_inconclusive() {
        for (apart, chose_east) in [(5, true), (50, false)] {
            let verdict = judged(CLEAR, &both_ends(apart, chose_east));
            let Outcome::Inconclusive(reason) = &verdict.outcome else {
                panic!("{apart} ms: {verdict}");
            };
            assert!(reason.contains(&format!("{apart} ms apart")), "{reason}");
        }
        // A difference from another time is still a failure.
        let mut entries = both_ends(5, true);
        entries.push((12_000, output(E, false)));
        assert!(matches!(judged(CLEAR, &entries).outcome, Outcome::Fail(_)));
    }

    #[test]
    fn occupations_well_apart_are_judged_strictly() {
        let mut entries = vec![
            (1000, block(0, false)),
            (1060, output(W, false)),
            (1500, block(3, false)),
        ];
        assert_eq!(judged(CLEAR, &entries).outcome, Outcome::Pass);
        entries.push((1560, output(E, false)));
        assert!(matches!(judged(CLEAR, &entries).outcome, Outcome::Fail(_)));
    }
}
