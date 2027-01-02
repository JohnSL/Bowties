//! The runner against a simulated Tower, with a scripted person.

mod support;

use std::time::Duration;

use bowties_core::automaton::tower::GROUP_BYTES;
use support::{detectors, faked, fields, program, wait, SimTower, TOWER};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tower_bench::bus::TowerBus;
use tower_bench::program::load;
use tower_bench::runner::{watch, Output, RunOutcome, Runner, ScenarioResult};
use tower_bench::scenario::{scripted, Action, BlockChange, Scenario, Step};
use tower_bench::timeline::Difference;
use tower_bench::trains::Train;

struct Said(UnboundedSender<String>);

impl Output for Said {
    fn say(&mut self, text: &str) {
        let _ = self.0.send(text.to_string());
    }
}

struct Bench {
    sim: SimTower,
    bus: TowerBus,
    said: Said,
    heard: Option<UnboundedReceiver<String>>,
}

impl Bench {
    async fn new() -> Bench {
        let groups = program(GROUP_BYTES).groups;
        let sim = SimTower::new(&groups.iter().map(String::as_str).collect::<Vec<_>>());
        let bus = TowerBus::over(sim.transport(), TOWER).await.unwrap();
        let (tx, rx) = unbounded_channel();
        Bench { sim, bus, said: Said(tx), heard: Some(rx) }
    }

    /// Leaves the section clear and released.
    async fn released(&self) {
        for block in faked(4) {
            self.bus.send_event(block.clear).await.unwrap();
        }
        wait(6.0).await;
    }

    async fn run(&mut self, scenarios: &[Scenario]) -> (Vec<ScenarioResult>, bool) {
        let program = program(GROUP_BYTES);
        let mut runner = Runner {
            bus: &self.bus,
            program: &program,
            watch: watch(&fields(), &program, &faked(4), false),
            out: &mut self.said,
        };
        let mut results = Vec::new();
        let ran = runner.scripted(scenarios, false, &mut results).await;
        (results, ran.is_ok())
    }

    /// Loads the detector events and runs the tests with a person who does
    /// what each prompt says.
    async fn trains(&mut self, trains: &[Train], person: Person) -> Vec<ScenarioResult> {
        let program = program(GROUP_BYTES);
        let dir = TempDir::new().unwrap();
        self.sim.board().wire_detectors(&detectors());
        load(&self.bus, &fields(), &program, &detectors(), dir.path()).await.unwrap();
        if person.train_standing {
            self.sim.board().set_block(0, true);
            wait(0.1).await;
        }
        let task = tokio::spawn(person.act(self.sim.clone(), self.heard.take().unwrap()));
        let mut runner = Runner {
            bus: &self.bus,
            program: &program,
            watch: watch(&fields(), &program, &detectors(), true),
            out: &mut self.said,
        };
        let mut results = Vec::new();
        let _ = runner.trains(trains, &mut results).await;
        task.abort();
        results
    }
}

fn first(scenario: usize) -> Vec<Scenario> {
    vec![scripted(4).swap_remove(scenario - 1)]
}

#[derive(Clone, Copy, Default)]
struct Person {
    /// Forgets to take the train off the track in 8b.
    leaves_the_train: bool,
    /// The connection fails with the power.
    loses_the_connection: bool,
    /// A train is in the section before the first test.
    train_standing: bool,
}

async fn drive(sim: &SimTower, path: [usize; 4]) {
    sim.board().set_block(path[0], true);
    wait(1.0).await;
    for pair in path.windows(2) {
        sim.board().set_block(pair[1], true);
        wait(0.5).await;
        sim.board().set_block(pair[0], false);
        wait(1.0).await;
    }
    sim.board().set_block(path[3], false);
}

impl Person {
    async fn act(self, sim: SimTower, mut heard: UnboundedReceiver<String>) {
        while let Some(prompt) = heard.recv().await {
            wait(1.0).await;
            if prompt.contains("Clear the track") {
                for block in 0..4 {
                    sim.board().set_block(block, false);
                }
            } else if prompt.contains("eastbound, from") {
                drive(&sim, [0, 1, 2, 3]).await;
            } else if prompt.contains("westbound, from") {
                drive(&sim, [3, 2, 1, 0]).await;
            } else if prompt.contains("Put a train in one block") {
                sim.board().set_block(1, true);
            } else if prompt.contains("Cut the bus power") {
                sim.board().power_off();
                if self.loses_the_connection {
                    sim.board().unplug();
                }
                wait(3.0).await;
                if prompt.contains("take the train off") && !self.leaves_the_train {
                    sim.board().set_block(1, false);
                }
                if prompt.contains("put a train in") {
                    sim.board().set_block(2, true);
                }
                wait(1.0).await;
                sim.board().power_on();
            }
        }
    }
}

fn outcomes(results: &[ScenarioResult]) -> Vec<(&str, &RunOutcome)> {
    results.iter().map(|result| (result.id.as_str(), &result.outcome)).collect()
}

fn not_proven(results: &[ScenarioResult]) -> &str {
    match &results[0].outcome {
        RunOutcome::NotProven(reason) => reason,
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn every_scripted_scenario_passes_whole_and_split() {
    let mut bench = Bench::new().await;
    let dir = TempDir::new().unwrap();
    for (split, group_bytes) in [(false, GROUP_BYTES), (true, 150)] {
        let program = program(group_bytes);
        assert_eq!(program.groups.len() > 1, split);
        load(&bench.bus, &fields(), &program, &faked(4), dir.path()).await.unwrap();
        let mut runner = Runner {
            bus: &bench.bus,
            program: &program,
            watch: watch(&fields(), &program, &faked(4), false),
            out: &mut bench.said,
        };
        let mut results = Vec::new();
        runner.scripted(&scripted(4), split, &mut results).await.unwrap();
        let ids: Vec<&str> = results.iter().map(|result| result.id.as_str()).collect();
        if split {
            assert_eq!(ids[0], "10 (1)");
        } else {
            assert_eq!(ids, ["1", "2", "3", "4", "5", "6", "7", "9", "11"]);
        }
        for result in &results {
            assert_eq!(result.outcome, RunOutcome::Pass, "{}: {result:?}", result.id);
            assert_eq!(result.tries, 1);
            assert!(!result.frames.is_empty());
        }
        assert!(!results[0].permissions.is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn an_ignored_input_is_not_a_pass() {
    let mut bench = Bench::new().await;
    bench.sim.board().faults.ignore_inputs = vec!["I0.0".to_string()];
    let (results, _) = bench.run(&first(1)).await;
    let reason = not_proven(&results);
    assert!(reason.contains("eastward false"), "{reason}");

    bench.sim.board().faults.ignore_inputs.clear();
    bench.released().await;
    bench.sim.board().faults.ignore_inputs = vec!["I0.0".to_string()];
    let (results, _) = bench.run(&first(1)).await;
    assert!(matches!(results[0].outcome, RunOutcome::Fail(_)), "{results:?}");
}

#[tokio::test(start_paused = true)]
async fn a_late_release_fails() {
    let mut bench = Bench::new().await;
    bench.sim.board().faults.release = Duration::from_millis(6500);
    let (results, _) = bench.run(&first(1)).await;
    let RunOutcome::Fail(differences) = &results[0].outcome else {
        panic!("{results:?}");
    };
    assert!(matches!(differences[..], [Difference::Late { .. }]), "{differences:?}");
}

#[tokio::test(start_paused = true)]
async fn a_silent_tower_proves_nothing() {
    let mut bench = Bench::new().await;
    bench.released().await;
    bench.sim.board().faults.silent = true;
    let (results, ran) = bench.run(&first(1)).await;
    assert!(ran);
    let reason = not_proven(&results);
    assert!(reason.contains("did not answer"), "{reason}");
}

#[tokio::test(start_paused = true)]
async fn a_tower_that_restarts_by_itself_is_not_a_pass() {
    // With the section occupied when it restarts, and with it clear.
    for after in [1.5, 9.0] {
        let mut bench = Bench::new().await;
        bench.released().await;
        let sim = bench.sim.clone();
        tokio::spawn(async move {
            wait(after).await;
            sim.board().reboot();
        });
        let (results, _) = bench.run(&first(1)).await;
        assert_ne!(results[0].outcome, RunOutcome::Pass, "{after} s");
        let said = format!("{:?} {:?}", results[0].outcome, results[0].note);
        assert!(said.contains("restarted by itself"), "{said}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_inconclusive_scenario_is_tried_three_times() {
    let mut bench = Bench::new().await;
    let occupy = |clear| Action::Blocks(vec![BlockChange { index: 0, clear }]);
    let step = |clear, ms| Step { action: occupy(clear), wait: Duration::from_millis(ms) };
    let scenario = Scenario {
        number: 1,
        name: "back as it is released",
        steps: vec![step(false, 1000), step(true, 4000), step(false, 1000), step(true, 7000)],
    };
    let (results, _) = bench.run(&[scenario]).await;
    assert!(matches!(results[0].outcome, RunOutcome::Inconclusive(_)), "{results:?}");
    assert_eq!(results[0].tries, 3);
}

#[tokio::test(start_paused = true)]
async fn a_dead_connection_stops_the_run_and_keeps_the_results() {
    let mut bench = Bench::new().await;
    bench.released().await;
    let sim = bench.sim.clone();
    tokio::spawn(async move {
        wait(16.0).await;
        sim.board().unplug();
    });
    let (results, ran) = bench.run(&scripted(4)).await;
    assert!(!ran);
    assert_eq!(results.len(), 2, "{:?}", outcomes(&results));
    assert_eq!(results[0].outcome, RunOutcome::Pass);
    assert!(matches!(results[1].outcome, RunOutcome::NotProven(_)), "{results:?}");
}

#[tokio::test(start_paused = true)]
async fn a_person_running_trains_and_cutting_power_passes_every_test() {
    let mut bench = Bench::new().await;
    let person = Person { train_standing: true, ..Person::default() };
    let results = bench.trains(&Train::ALL, person).await;
    assert_eq!(results.len(), 5);
    for result in &results {
        assert_eq!(result.outcome, RunOutcome::Pass, "{}: {result:?}", result.id);
    }
}

#[tokio::test(start_paused = true)]
async fn a_power_cut_done_wrongly_is_not_proven() {
    let mut bench = Bench::new().await;
    let person = Person { leaves_the_train: true, ..Person::default() };
    let results = bench.trains(&[Train::CutRemoved], person).await;
    let reason = not_proven(&results);
    assert!(reason.contains("detectors show block 2 occupied"), "{reason}");
}

#[tokio::test(start_paused = true)]
async fn a_connection_lost_with_the_power_is_said_plainly() {
    let mut bench = Bench::new().await;
    let person = Person { loses_the_connection: true, ..Person::default() };
    let results = bench.trains(&[Train::CutLeftInPlace, Train::CutAdded], person).await;
    assert_eq!(results.len(), 1);
    let reason = not_proven(&results);
    assert!(reason.contains("connection failed during the power cut"), "{reason}");
}

#[tokio::test(start_paused = true)]
async fn a_test_nobody_carries_out_times_out() {
    let mut bench = Bench::new().await;
    // The person hears the prompts and does nothing.
    let (_, silence) = unbounded_channel();
    let heard = bench.heard.replace(silence);
    let program = program(GROUP_BYTES);
    let dir = TempDir::new().unwrap();
    bench.sim.board().wire_detectors(&detectors());
    load(&bench.bus, &fields(), &program, &detectors(), dir.path()).await.unwrap();
    let mut runner = Runner {
        bus: &bench.bus,
        program: &program,
        watch: watch(&fields(), &program, &detectors(), true),
        out: &mut bench.said,
    };
    let mut results = Vec::new();
    runner.trains(&[Train::Eastbound], &mut results).await.unwrap();
    let reason = not_proven(&results);
    assert!(reason.contains("10 minutes"), "{reason}");
    drop(heard);
}
