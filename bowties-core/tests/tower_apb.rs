//! Absolute Permissive Block over a single-track section, run directly on the
//! automaton (Spec 026).

use std::time::Duration;

use bowties_core::automaton::tower::generator::{
    generate, generate_within, GenerateError, Limit, TowerProgram,
};
use bowties_core::automaton::tower::simulator::TowerSim;
use bowties_core::automaton::tower::{GROUP_BYTES, SCAN_PERIOD};
use bowties_core::automaton::{Automaton, AutomatonRun, Expr, Step, StepKind};
use bowties_core::signaling::apb::{apb_automaton, clear_input, permitted_output, Section};
use bowties_core::signaling::TravelDirection::{Eastward, Westward};

const BLOCKS: [&str; 3] = ["block-1", "block-2", "block-3"];
const RELEASE: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(100);

fn three_block_section() -> Automaton {
    apb_automaton(&Section::new(BLOCKS.map(String::from).to_vec())).unwrap()
}

/// Make exactly the listed blocks (numbered west to east) occupied, then let
/// the program see it.
fn occupy(run: &mut AutomatonRun, occupied: &[usize]) {
    for (index, block_id) in BLOCKS.iter().enumerate() {
        run.set_input(&clear_input(block_id), !occupied.contains(&(index + 1)));
    }
    run.evaluate(Duration::ZERO);
}

/// (eastward permitted, westward permitted)
fn permitted(run: &AutomatonRun) -> (bool, bool) {
    (
        run.output(permitted_output(&Eastward)),
        run.output(permitted_output(&Westward)),
    )
}

#[test]
fn an_eastbound_train_holds_westward_until_the_section_has_been_clear() {
    let section = three_block_section();
    let mut run = AutomatonRun::new(&section);

    run.evaluate(Duration::ZERO);
    assert_eq!(permitted(&run), (false, false), "start-up is held");

    occupy(&mut run, &[]);
    run.evaluate(RELEASE - TICK);
    assert_eq!(permitted(&run), (false, false), "release delay not yet run");
    run.evaluate(TICK);
    assert_eq!(permitted(&run), (true, true), "free after the release delay");

    for occupied in [&[1][..], &[1, 2], &[2], &[2, 3], &[3], &[]] {
        occupy(&mut run, occupied);
        assert_eq!(permitted(&run), (true, false), "occupied: {occupied:?}");
    }

    run.evaluate(RELEASE - TICK);
    assert_eq!(permitted(&run), (true, false), "release delay not yet run");
    run.evaluate(TICK);
    assert_eq!(permitted(&run), (true, true), "free again");
}

#[test]
fn a_westbound_train_holds_eastward_until_the_section_has_been_clear() {
    let section = three_block_section();
    let mut run = AutomatonRun::new(&section);
    occupy(&mut run, &[]);
    run.evaluate(RELEASE);

    for occupied in [&[3][..], &[3, 2], &[2], &[2, 1], &[1], &[]] {
        occupy(&mut run, occupied);
        assert_eq!(permitted(&run), (false, true), "occupied: {occupied:?}");
    }

    run.evaluate(RELEASE - TICK);
    assert_eq!(permitted(&run), (false, true), "release delay not yet run");
    run.evaluate(TICK);
    assert_eq!(permitted(&run), (true, true), "free again");
}

fn address<'a>(entries: &'a [(String, String)], name: &str) -> &'a str {
    let entry = entries.iter().find(|(entry, _)| entry == name);
    &entry.unwrap_or_else(|| panic!("no address for '{name}'")).1
}

fn entries(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(n, a)| (n.to_string(), a.to_string())).collect()
}

/// Run the automaton and its program side by side, one Tower scan at a time.
/// Each part of the script holds the true inputs for a duration.
fn assert_agrees(
    automaton: &Automaton,
    inputs: &[&str],
    outputs: &[&str],
    script: &[(Vec<&str>, Duration)],
) {
    let program = generate(automaton).unwrap();
    let groups: Vec<&str> = program.groups.iter().map(String::as_str).collect();
    let mut sim = TowerSim::load(&groups).unwrap();
    let mut run = AutomatonRun::new(automaton);

    for (part, (on, duration)) in script.iter().enumerate() {
        for name in inputs {
            run.set_input(name, on.contains(name));
            sim.set_input(address(&program.inputs, name), on.contains(name));
        }
        for scan in 0..duration.as_millis() / SCAN_PERIOD.as_millis() {
            run.evaluate(SCAN_PERIOD);
            sim.advance(SCAN_PERIOD);
            for name in outputs {
                assert_eq!(
                    sim.output(address(&program.outputs, name)),
                    run.output(name),
                    "'{name}' in part {part}, scan {scan}"
                );
            }
        }
    }
}

/// What the Tower needs of any program: only the subset, and every `M` and `Q`
/// assigned.
fn assert_well_formed(program: &TowerProgram) {
    let lines: Vec<&str> = program.groups.iter().flat_map(|group| group.split('\n')).collect();
    for line in &lines {
        let opcode = line.split(' ').next().unwrap();
        assert!(
            ["A", "AN", "O", "ON", "A(", "O(", ")", "=", "L", "SD"].contains(&opcode),
            "{line:?}"
        );
        assert_ne!(*line, "O", "no AND-before-OR");
    }
    for (name, address) in program.memory.iter().chain(&program.outputs) {
        assert!(lines.contains(&format!("= {address}").as_str()), "'{name}' is assigned");
    }
}

/// Expressions APB has no use for, over inputs `a`, `b` and `c`: deeper
/// nesting and two timers, then constants. One Logic group holds each.
fn other_shapes() -> [(Automaton, Vec<&'static str>); 2] {
    let signal = |name: &str| Expr::Signal(name.to_string());
    let not = |name: &str| Expr::Not(name.to_string());
    let step = |name: &str, kind, expr| Step { name: name.to_string(), kind, expr };
    let automaton = |outputs: &[&'static str], steps| {
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        (
            Automaton::new(names(&["a", "b", "c"]), names(outputs), steps).unwrap(),
            outputs.to_vec(),
        )
    };
    let delay = |seconds| StepKind::OnDelay(Duration::from_secs(seconds));
    let (all, any) = (Expr::All, Expr::Any);

    let nested = automaton(
        &["p", "q"],
        vec![
            step(
                "s",
                StepKind::State,
                any(vec![
                    all(vec![any(vec![signal("a"), not("b")]), signal("c")]),
                    all(vec![signal("s"), not("a")]),
                ]),
            ),
            step("t", delay(1), any(vec![signal("s"), not("c")])),
            step("u", delay(2), all(vec![signal("t"), signal("a")])),
            step(
                "p",
                StepKind::Output,
                all(vec![
                    all(vec![signal("a"), all(vec![not("u")])]),
                    any(vec![any(vec![signal("t"), not("s")]), all(vec![signal("b"), signal("c")])]),
                ]),
            ),
            step("q", StepKind::Output, any(vec![signal("p"), signal("u")])),
        ],
    );
    let constants = automaton(
        &["true", "false", "mixed"],
        vec![
            step("true", StepKind::Output, all(vec![])),
            step("false", StepKind::Output, any(vec![])),
            step(
                "mixed",
                StepKind::Output,
                any(vec![
                    all(vec![any(vec![]), signal("a")]),
                    not("true"),
                    all(vec![signal("b"), any(vec![all(vec![]), signal("c")])]),
                ]),
            ),
        ],
    );
    [nested, constants]
}

#[test]
fn the_tower_program_behaves_as_the_automaton_does() {
    let section = three_block_section();
    let program = generate(&section).unwrap();

    let clear = BLOCKS.map(clear_input);
    assert_eq!(
        program.inputs,
        entries(&[(&clear[0], "I0.0"), (&clear[1], "I0.1"), (&clear[2], "I0.2")])
    );
    let permitted = [permitted_output(&Eastward), permitted_output(&Westward)];
    assert_eq!(program.outputs, entries(&[(permitted[0], "Q0.0"), (permitted[1], "Q0.1")]));
    assert_eq!(
        program.memory,
        entries(&[("eastward", "M0.0"), ("westward", "M0.1"), ("free", "M0.2")])
    );
    assert_eq!(program.timers, entries(&[("release", "T0")]));
    assert_eq!(program.groups.len(), 1);
    assert_eq!(generate(&three_block_section()).unwrap(), program, "deterministic");
    assert_well_formed(&program);

    let inputs: Vec<&str> = clear.iter().map(String::as_str).collect();
    let blocks = |occupied: &[usize]| {
        (1..=BLOCKS.len())
            .filter(|number| !occupied.contains(number))
            .map(|number| inputs[number - 1])
            .collect::<Vec<_>>()
    };
    // Start-up with nothing heard from, release, then a train each way.
    let mut script = vec![(vec![], RELEASE), (blocks(&[]), RELEASE + TICK)];
    let eastbound: [&[usize]; 6] = [&[1], &[1, 2], &[2], &[2, 3], &[3], &[]];
    let westbound: [&[usize]; 6] = [&[3], &[3, 2], &[2], &[2, 1], &[1], &[]];
    for train in [eastbound, westbound] {
        script.extend(train.iter().map(|occupied| (blocks(occupied), TICK)));
        script.push((blocks(&[]), RELEASE + TICK));
    }
    assert_agrees(&section, &inputs, &permitted, &script);

    let inputs = ["a", "b", "c"];
    let script: Vec<_> = (0..64usize)
        .map(|part| {
            // Visits the input combinations in a mixed order, short and long.
            let combination = part * 5 % 8 ^ part / 8;
            let on = (0..3).filter(|bit| combination & (1 << bit) != 0).map(|bit| inputs[bit]);
            let duration = if part % 3 == 0 { Duration::from_secs(4) } else { TICK };
            (on.collect(), duration)
        })
        .collect();
    for (shape, outputs) in other_shapes() {
        assert_well_formed(&generate(&shape).unwrap());
        assert_agrees(&shape, &inputs, &outputs, &script);
    }
}

#[test]
fn a_long_program_is_split_between_statements() {
    let apb = |blocks: usize| {
        let ids = (1..=blocks).map(|n| n.to_string()).collect();
        apb_automaton(&Section::new(ids)).unwrap()
    };
    let check = |program: &TowerProgram, budget: usize| {
        assert!(program.groups.len() >= 2, "{:?}", program.groups);
        for group in &program.groups {
            assert!(group.len() <= budget, "{} bytes", group.len());
            let last = group.rsplit('\n').next().unwrap();
            assert!(last.starts_with("= ") || last.starts_with("SD "), "{group:?}");
        }
        assert_well_formed(program);
    };

    let long = generate(&apb(8)).unwrap();
    check(&long, GROUP_BYTES);
    // A budget beyond what the board holds changes nothing.
    assert_eq!(generate_within(&apb(8), usize::MAX).unwrap(), long);

    for (blocks, budget) in [(3, 100), (4, 150)] {
        let split = generate_within(&apb(blocks), budget).unwrap();
        check(&split, budget);
        let whole = generate(&apb(blocks)).unwrap();
        assert_eq!(whole.groups, [split.groups.join("\n")]);
    }
}

fn names(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|n| format!("{prefix}{n}")).collect()
}

fn too_big(limit: Limit, excess: usize) -> Option<GenerateError> {
    Some(GenerateError::DoesNotFit { limit, excess })
}

#[test]
fn a_program_too_big_for_the_tower_is_reported_and_not_truncated() {
    let signal = || Expr::Signal("i0".to_string());
    let step = |name: &str, kind, expr| Step { name: name.to_string(), kind, expr };
    let output = |expr| step("o0", StepKind::Output, expr);
    let rejection = |inputs: usize, outputs: usize, steps: Vec<Step>| {
        let automaton = Automaton::new(names("i", inputs), names("o", outputs), steps).unwrap();
        generate(&automaton).err()
    };

    // Each term is 7 bytes with its line break, and "= Q0.0" is 6.
    let terms = |count| vec![output(Expr::All(vec![signal(); count]))];
    assert_eq!(rejection(1, 1, terms(35)), None, "251 bytes");
    assert_eq!(rejection(1, 1, terms(36)), too_big(Limit::GroupBytes, 3));

    // Parentheses nested `depth` deep.
    let nested = |depth: usize| {
        let expr = (0..=depth).fold(signal(), |inner, level| {
            let terms = vec![signal(), inner];
            if level % 2 == 0 {
                Expr::All(terms)
            } else {
                Expr::Any(terms)
            }
        });
        vec![output(expr)]
    };
    assert_eq!(rejection(1, 1, nested(7)), None);
    assert_eq!(rejection(1, 1, nested(8)), too_big(Limit::Nesting, 1));

    assert_eq!(rejection(129, 1, vec![output(signal())]), too_big(Limit::Inputs, 1));
    let outputs = names("o", 130).iter().map(|name| step(name, StepKind::Output, signal())).collect();
    assert_eq!(rejection(1, 130, outputs), too_big(Limit::Outputs, 2));
    let many = |prefix: &str, count, kind| {
        let mut steps: Vec<Step> = names(prefix, count)
            .iter()
            .map(|name| step(name, kind, signal()))
            .collect();
        steps.push(output(signal()));
        steps
    };
    assert_eq!(rejection(1, 1, many("s", 129, StepKind::State)), too_big(Limit::MemoryBits, 1));
    let timer = StepKind::OnDelay(RELEASE);
    assert_eq!(rejection(1, 1, many("t", 65, timer)), too_big(Limit::Timers, 1));
}

#[test]
fn what_cannot_be_split_to_fit_is_refused_naming_the_limit() {
    // One output step per entry, ANDing the input that many times.
    let rejection = |terms: &[usize], budget: usize| {
        let names = names("o", terms.len());
        let steps = names
            .iter()
            .zip(terms)
            .map(|(name, &count)| Step {
                name: name.clone(),
                kind: StepKind::Output,
                expr: Expr::All(vec![Expr::Signal("i".to_string()); count]),
            })
            .collect();
        let automaton = Automaton::new(vec!["i".to_string()], names, steps).unwrap();
        generate_within(&automaton, budget).err()
    };

    // A statement of n terms is 7n + 6 bytes; the longest one gives the excess.
    assert_eq!(rejection(&[1, 40, 50], GROUP_BYTES), too_big(Limit::GroupBytes, 101));
    assert_eq!(rejection(&[2], 19), too_big(Limit::GroupBytes, 1));
    assert_eq!(rejection(&[2], 20), None);
    assert_eq!(rejection(&[36], 1000), too_big(Limit::GroupBytes, 3), "the board's limit");

    // A budget of one statement puts each in its own group.
    assert_eq!(rejection(&[1; 16], 13), None);
    assert_eq!(rejection(&[1; 19], 13), too_big(Limit::LogicGroups, 3));

    let message = |limit| too_big(limit, 3).unwrap().to_string();
    let expected = "the program does not fit the Tower: 3 over the limit of ";
    assert_eq!(message(Limit::GroupBytes), format!("{expected}bytes in one statement"));
    assert_eq!(message(Limit::LogicGroups), format!("{expected}Logic groups"));
}

#[test]
fn a_timer_delay_must_be_whole_seconds_from_1_to_999() {
    let with_delay = |delay| {
        let mut section = Section::new(BLOCKS.map(String::from).to_vec());
        section.release_delay = delay;
        generate(&apb_automaton(&section).unwrap())
    };

    for seconds in [1, 999] {
        let program = with_delay(Duration::from_secs(seconds)).unwrap();
        assert!(program.groups[0].contains(&format!("L W#2#{seconds}\n")));
    }
    for millis in [0, 500, 1_500, 1_000_000] {
        let delay = Duration::from_millis(millis);
        assert_eq!(with_delay(delay).err(), Some(GenerateError::UnsupportedDelay(delay)));
    }
}
