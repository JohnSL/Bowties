//! The bus against a simulated Tower.

mod support;

use std::time::Duration;

use bowties_core::automaton::tower::GROUP_BYTES;
use bowties_core::signaling::TravelDirection::{Eastward, Westward};
use support::{faked, fields, program, wait, SimTower, TOWER};
use tower_bench::bus::{TowerBus, Watch};
use tower_bench::timeline::{judge, Event, Outcome};

fn running() -> SimTower {
    let groups = program(GROUP_BYTES).groups;
    SimTower::new(&groups.iter().map(String::as_str).collect::<Vec<_>>())
}

fn watch() -> Watch {
    Watch {
        blocks: faked(4),
        detectors: Vec::new(),
        eastward: fields().outputs["Q0.0"],
        westward: fields().outputs["Q0.1"],
    }
}

async fn connected(sim: &SimTower) -> TowerBus {
    TowerBus::over(sim.transport(), TOWER).await.unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_tower_that_does_not_answer_is_reported() {
    let sim = running();
    sim.board().faults.silent = true;
    let error = TowerBus::over(sim.transport(), TOWER).await.err().unwrap().to_string();
    assert!(error.contains("02.00.00.00.00.01") && error.contains("did not answer"), "{error}");
}

#[tokio::test(start_paused = true)]
async fn fields_are_read_and_written() {
    let sim = running();
    let bus = connected(&sim).await;
    let group = fields().logic_groups[0];

    let read = bus.read(group).await.unwrap();
    assert_eq!(read, sim.board().bytes(group));
    assert_eq!(read.len(), 256);

    let text: Vec<u8> = (0..150).map(|n| b'a' + n % 26).collect();
    bus.write(fields().logic_groups[1], &text).await.unwrap();
    assert_eq!(sim.board().bytes(fields().logic_groups[1])[..150], text);

    sim.board().faults.refuse_write_after = Some(0);
    assert!(bus.write(group, b"x").await.is_err());
    bus.close().await;
}

#[tokio::test(start_paused = true)]
async fn a_reboot_waits_for_the_tower_to_come_back_under_a_new_alias() {
    let sim = running();
    let bus = connected(&sim).await;
    let success = fields().build_successful.event;

    let mut after = bus.reboot().await.unwrap();
    let seen = after.wait_for_event(&[success], Duration::from_secs(5)).await.unwrap();
    assert_eq!(seen, Some(success));
    assert_eq!(bus.read(fields().logic_groups[0]).await.unwrap().len(), 256);
    let commands = sim.board().commands.clone();
    assert!(commands.contains(&vec![0x20, 0xA9]));
    assert!(!commands.iter().any(|command| command.starts_with(&[0x20, 0xAA])));

    sim.board().faults.silent = true;
    let error = bus.reboot().await.err().unwrap().to_string();
    assert!(error.contains("did not come back"), "{error}");
}

#[tokio::test(start_paused = true)]
async fn a_recorded_run_passes_the_judge() {
    let sim = running();
    sim.board().faults.stale_announcement = true;
    let bus = connected(&sim).await;
    let events = faked(4);
    let start = [true; 4];
    for block in &events {
        bus.send_event(block.clear).await.unwrap();
    }
    wait(6.0).await;

    let recorder = bus.record(watch());
    bus.send_event(events[0].occupied).await.unwrap();
    wait(1.0).await;
    bus.ask_outputs(&watch()).await.unwrap();
    wait(1.0).await;
    bus.reboot().await.unwrap();
    wait(3.0).await;
    bus.send_event(events[0].clear).await.unwrap();
    wait(7.0).await;

    let timeline = recorder.timeline().unwrap();
    let seen: Vec<Event> = timeline.entries.iter().map(|entry| entry.event.clone()).collect();
    let output = |direction, permitted| Event::Output { direction, permitted };
    let answer = |direction, permitted| Event::Answer { direction, permitted };
    assert_eq!(
        seen,
        [
            Event::Block { index: 0, clear: false },
            output(Westward, false),
            // Each output is asked about by both its events.
            answer(Eastward, true),
            answer(Eastward, true),
            answer(Westward, false),
            answer(Westward, false),
            Event::Restart,
            output(Eastward, true),
            output(Eastward, false),
            Event::Block { index: 0, clear: true },
            output(Eastward, true),
            output(Westward, true),
        ]
    );
    let verdict = judge(&program(GROUP_BYTES), &start, &timeline, recorder.elapsed());
    assert_eq!(verdict.outcome, Outcome::Pass, "{verdict}");
    assert!(verdict.out_of_date.is_some());
    assert!(recorder.frames().len() > timeline.entries.len());
    bus.close().await;
}

#[tokio::test(start_paused = true)]
async fn a_detector_is_recorded_from_its_events_and_its_answers() {
    let sim = running();
    let bus = connected(&sim).await;
    let mut watch = watch();
    watch.detectors = watch.blocks.clone();
    let recorder = bus.record(watch);
    let block = faked(4)[2];
    sim.board().detector(block.occupied);
    wait(0.1).await;
    sim.send_identified(block.clear);
    wait(0.1).await;
    let seen: Vec<Event> =
        recorder.timeline().unwrap().entries.into_iter().map(|entry| entry.event).collect();
    assert_eq!(
        seen,
        [Event::Block { index: 2, clear: false }, Event::Block { index: 2, clear: true }]
    );
}

#[tokio::test(start_paused = true)]
async fn a_dead_connection_is_an_error_not_a_quiet_gap() {
    let sim = running();
    let bus = connected(&sim).await;
    let recorder = bus.record(watch());
    sim.board().unplug();
    wait(0.1).await;
    let error = recorder.timeline().unwrap_err().to_string();
    assert!(error.contains("unplugged"), "{error}");
    assert!(bus.send_event(faked(1)[0].clear).await.is_err());
}

/// The switches later tests lean on.
#[tokio::test(start_paused = true)]
async fn the_simulated_tower_releases_when_told_and_can_miss_an_input() {
    for (release, before, after) in [(4.0, 3.9, 4.1), (5.0, 4.9, 5.1), (6.5, 6.4, 6.6)] {
        let sim = running();
        sim.board().faults.release = Duration::from_secs_f64(release);
        let bus = connected(&sim).await;
        let recorder = bus.record(watch());
        for block in faked(4) {
            bus.send_event(block.clear).await.unwrap();
        }
        wait(before).await;
        assert_eq!(recorder.timeline().unwrap().entries.len(), 4, "{release} s");
        wait(after - before).await;
        assert_eq!(recorder.timeline().unwrap().entries.len(), 6, "{release} s");

        sim.board().faults.ignore_inputs = vec!["I0.0".to_string()];
        bus.send_event(faked(4)[0].occupied).await.unwrap();
        wait(0.1).await;
        assert_eq!(recorder.timeline().unwrap().entries.len(), 7, "nothing but the event");
    }
}

#[tokio::test(start_paused = true)]
async fn asking_the_detectors_records_what_each_sees() {
    let sim = running();
    let bus = connected(&sim).await;
    let mut watch = watch();
    watch.detectors = watch.blocks.clone();
    sim.board().wire_detectors(&watch.blocks);
    sim.board().set_block(1, true);
    wait(0.1).await;
    let recorder = bus.record(watch.clone());
    bus.ask_detectors(&watch).await.unwrap();
    wait(0.5).await;
    let mut seen: Vec<(usize, bool)> = recorder
        .timeline()
        .unwrap()
        .entries
        .iter()
        .filter_map(|entry| match entry.event {
            Event::Block { index, clear } => Some((index, clear)),
            _ => None,
        })
        .collect();
    seen.dedup();
    assert_eq!(seen, [(0, true), (1, false), (2, true), (3, true)]);
}

