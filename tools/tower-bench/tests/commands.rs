//! The commands against a simulated Tower.

mod support;

use std::path::PathBuf;

use support::{faked, fields, SimTower, TOWER};
use tempfile::TempDir;
use tower_bench::bus::TowerBus;
use tower_bench::commands::{check, restore, run, trains, Setup};
use tower_bench::layout::TowerFields;
use tower_bench::program::backup_path;
use tower_bench::runner::Output;
use tower_bench::trains::Train;

#[derive(Default)]
struct Said(String);

impl Output for Said {
    fn say(&mut self, text: &str) {
        self.0.push_str(text);
        self.0.push('\n');
    }
}

struct Bench {
    sim: SimTower,
    bus: TowerBus,
    fields: TowerFields,
    dir: TempDir,
}

impl Bench {
    async fn new() -> Bench {
        let sim = SimTower::new(&["A I0.7\n= Q0.7"]);
        let bus = TowerBus::over(sim.transport(), TOWER).await.unwrap();
        Bench { sim, bus, fields: fields(), dir: TempDir::new().unwrap() }
    }

    fn setup(&self) -> Setup<'_> {
        Setup { fields: &self.fields, events: faked(4), out_dir: self.dir.path() }
    }

    fn report(&self, folder: &str) -> String {
        let path: PathBuf = self.dir.path().join(folder).join("results.md");
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }
}

#[tokio::test(start_paused = true)]
async fn check_says_what_differs_and_writes_nothing() {
    let bench = Bench::new().await;
    let mut said = Said::default();
    assert!(!check(&bench.bus, &bench.setup(), &mut said).await.unwrap());
    assert!(said.0.contains("Logic group 1"), "{}", said.0);
    assert!(bench.sim.board().writes.is_empty());
}

#[tokio::test(start_paused = true)]
async fn run_loads_runs_reports_and_restore_puts_back() {
    let bench = Bench::new().await;
    let original = bench.sim.board().memory.clone();
    let mut said = Said::default();
    let passed = run(&bench.bus, &bench.setup(), &[1, 10], "first", &mut said).await.unwrap();
    assert!(passed, "{}", said.0);
    let report = bench.report("first");
    for row in ["| 1 |", "| 10 (1) |", "| 10 (6) |"] {
        assert!(report.contains(row), "{report}");
    }
    assert!(!report.contains("| 2 |"), "{report}");
    assert!(said.0.contains("`restore` puts the old settings back"), "{}", said.0);
    assert!(!said.0.contains("earlier backup"), "{}", said.0);

    let mut said = Said::default();
    run(&bench.bus, &bench.setup(), &[1], "second", &mut said).await.unwrap();
    assert!(said.0.contains("earlier backup"), "{}", said.0);

    let mut said = Said::default();
    assert!(restore(&bench.bus, bench.dir.path(), &mut said).await.unwrap(), "{}", said.0);
    assert_eq!(bench.sim.board().memory, original);
}

#[tokio::test(start_paused = true)]
async fn a_run_that_cannot_load_still_leaves_a_report() {
    let bench = Bench::new().await;
    bench.sim.board().faults.refuse_write_after = Some(2);
    let mut said = Said::default();
    let passed = run(&bench.bus, &bench.setup(), &[1], "stopped", &mut said).await.unwrap();
    assert!(!passed);
    assert!(bench.report("stopped").contains("Stopped early"), "{}", said.0);
    assert!(said.0.contains("`restore` puts"), "{}", said.0);
    assert!(backup_path(bench.dir.path(), TOWER).exists());
}

#[tokio::test(start_paused = true)]
async fn restore_without_a_backup_changes_nothing() {
    let bench = Bench::new().await;
    let mut said = Said::default();
    assert!(!restore(&bench.bus, bench.dir.path(), &mut said).await.unwrap());
    assert!(said.0.contains("no backup"), "{}", said.0);
    assert!(bench.sim.board().writes.is_empty());
}

#[tokio::test(start_paused = true)]
async fn trains_loads_the_detector_events_and_reports() {
    let bench = Bench::new().await;
    let mut said = Said::default();
    // Nothing here answers for a detector, so the track is never seen clear.
    let passed =
        trains(&bench.bus, &bench.setup(), &[Train::Eastbound], "trains", &mut said).await.unwrap();
    assert!(!passed);
    let report = bench.report("trains");
    assert!(report.contains("| T1 |") && report.contains("10 minutes"), "{report}");
    assert!(!bench.sim.board().writes.is_empty());
}
