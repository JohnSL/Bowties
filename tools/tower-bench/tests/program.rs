//! Loading and restoring against a simulated Tower.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bowties_core::automaton::tower::generator::TowerProgram;
use bowties_core::automaton::tower::GROUP_BYTES;
use support::{detectors, fields, program, wait, SimTower, TOWER};
use tempfile::TempDir;
use tower_bench::bus::TowerBus;
use tower_bench::program::{backup_path, check, load, restore, LoadReport, ProgramError};

const ORIGINAL: &str = "A I0.7\n= Q0.7";

struct Bench {
    sim: SimTower,
    bus: TowerBus,
    dir: TempDir,
}

impl Bench {
    async fn holding(original: &str) -> Bench {
        let sim = SimTower::new(&[original]);
        let bus = TowerBus::over(sim.transport(), TOWER).await.unwrap();
        Bench { sim, bus, dir: TempDir::new().unwrap() }
    }

    async fn load(&self, program: &TowerProgram) -> Result<LoadReport, ProgramError> {
        load(&self.bus, &fields(), program, &detectors(), self.dir.path()).await
    }

    async fn check(&self) -> Vec<String> {
        check(&self.bus, &fields(), &program(GROUP_BYTES), &detectors()).await.unwrap()
    }

    fn backup(&self) -> PathBuf {
        backup_path(self.dir.path(), TOWER)
    }

    fn memory(&self) -> BTreeMap<u32, u8> {
        self.sim.board().memory.clone()
    }

    fn writes(&self) -> usize {
        self.sim.board().writes.len()
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_loaded_program_checks_clean_and_is_not_written_again() {
    let bench = Bench::holding(ORIGINAL).await;
    let before = bench.check().await;
    assert!(before.contains(&"Logic group 1".to_string()), "{before:?}");
    assert!(before.contains(&"I0.3 False event".to_string()), "{before:?}");
    assert_eq!(bench.writes(), 0, "checking only reads");

    let report = bench.load(&program(GROUP_BYTES)).await.unwrap();
    // One group and eight events; the other groups are already empty.
    assert_eq!(report.written.len(), 9, "{:?}", report.written);
    assert_eq!(report.backup, bench.backup());
    assert_eq!(bench.sim.board().text(fields().logic_groups[0]), program(GROUP_BYTES).groups[0]);
    assert_eq!(bench.check().await, Vec::<String>::new());

    let (writes, saved) = (bench.writes(), read(&bench.backup()));
    let again = bench.load(&program(GROUP_BYTES)).await.unwrap();
    assert_eq!(again.written, Vec::<String>::new());
    assert_eq!(bench.writes(), writes);
    assert_eq!(read(&bench.backup()), saved);
}

#[tokio::test(start_paused = true)]
async fn the_first_load_makes_the_backup_folder() {
    let bench = Bench::holding(ORIGINAL).await;
    let folder = bench.dir.path().join("temp").join("tower-bench");
    let report = load(&bench.bus, &fields(), &program(GROUP_BYTES), &detectors(), &folder)
        .await
        .unwrap();
    assert_eq!(report.backup, backup_path(&folder, TOWER));
    assert!(report.backup.exists());
}

#[tokio::test(start_paused = true)]
async fn restore_puts_every_byte_back_and_retires_the_backup() {
    let bench = Bench::holding(ORIGINAL).await;
    let original = bench.memory();
    bench.load(&program(GROUP_BYTES)).await.unwrap();
    assert_ne!(bench.memory(), original);

    let report = restore(&bench.bus, &bench.backup()).await.unwrap();
    assert_eq!(bench.memory(), original);
    assert_eq!(report.written.len(), 9);
    assert_eq!(report.syntax_errors, None);
    assert!(!bench.backup().exists());
    assert!(report.renamed.to_string_lossy().contains("restored"));
    assert!(report.renamed.exists());

    // The next load saves afresh, and the next restore keeps both.
    bench.load(&program(GROUP_BYTES)).await.unwrap();
    assert!(bench.backup().exists());
    let second = restore(&bench.bus, &bench.backup()).await.unwrap();
    assert_ne!(second.renamed, report.renamed);
}

#[tokio::test(start_paused = true)]
async fn a_refused_write_leaves_a_backup_that_restores() {
    let bench = Bench::holding(ORIGINAL).await;
    let original = bench.memory();
    bench.sim.board().faults.refuse_write_after = Some(3);
    let error = bench.load(&program(GROUP_BYTES)).await.unwrap_err().to_string();
    assert!(error.contains("restore"), "{error}");
    assert!(error.contains(&bench.backup().display().to_string()), "{error}");
    assert_ne!(bench.memory(), original);

    restore(&bench.bus, &bench.backup()).await.unwrap();
    assert_eq!(bench.memory(), original);
}

#[tokio::test(start_paused = true)]
async fn a_syntax_error_is_reported_with_its_text() {
    let mut broken = program(GROUP_BYTES);
    broken.groups[0] = "X I0.0".to_string();
    for no_event in [false, true] {
        let bench = Bench::holding(ORIGINAL).await;
        bench.sim.board().faults.no_syntax_event = no_event;
        let error = bench.load(&broken).await.unwrap_err().to_string();
        assert!(error.contains("syntax errors: ERROR"), "{error}");
        assert!(error.contains("X I0.0"), "{error}");

        // Without the event, empty messages mean it compiled.
        bench.load(&program(GROUP_BYTES)).await.unwrap();
    }
}

#[tokio::test(start_paused = true)]
async fn errors_in_the_original_program_do_not_fail_a_restore() {
    let bench = Bench::holding("nonsense").await;
    bench.load(&program(GROUP_BYTES)).await.unwrap();
    let report = restore(&bench.bus, &bench.backup()).await.unwrap();
    let errors = report.syntax_errors.expect("the original does not compile");
    assert!(errors[0].contains("nonsense"), "{errors:?}");
    assert!(report.renamed.exists());
}

#[tokio::test(start_paused = true)]
async fn another_towers_backup_is_refused() {
    let bench = Bench::holding(ORIGINAL).await;
    bench.load(&program(GROUP_BYTES)).await.unwrap();
    let theirs = read(&bench.backup()).replace("020000000001", "020000000002");
    std::fs::write(bench.backup(), &theirs).unwrap();
    let writes = bench.writes();

    for error in [
        restore(&bench.bus, &bench.backup()).await.unwrap_err().to_string(),
        bench.load(&program(GROUP_BYTES)).await.unwrap_err().to_string(),
    ] {
        assert!(error.contains("020000000002"), "{error}");
    }
    assert_eq!(bench.writes(), writes);
    assert_eq!(read(&bench.backup()), theirs);
}

/// The commands other than memory reads and writes, in order.
fn controls(sim: &SimTower) -> Vec<u8> {
    let commands = sim.board().commands.clone();
    commands.iter().filter(|c| c.len() == 2).map(|c| c[1]).collect()
}

#[tokio::test(start_paused = true)]
async fn update_complete_follows_the_writes_and_comes_before_the_reboot() {
    let bench = Bench::holding(ORIGINAL).await;
    bench.load(&program(GROUP_BYTES)).await.unwrap();
    assert_eq!(controls(&bench.sim), [0xA8, 0xA9]);
    bench.load(&program(GROUP_BYTES)).await.unwrap();
    assert_eq!(controls(&bench.sim), [0xA8, 0xA9, 0xA9], "nothing was written");
    restore(&bench.bus, &bench.backup()).await.unwrap();
    assert_eq!(controls(&bench.sim), [0xA8, 0xA9, 0xA9, 0xA8, 0xA9]);
}

/// A board that restarts on Update Complete is still rebooted as asked.
#[tokio::test(start_paused = true)]
async fn a_restart_caused_by_update_complete_is_not_taken_for_the_reboot() {
    let bench = Bench::holding(ORIGINAL).await;
    bench.sim.board().faults.restart_on_update = Some(Duration::from_secs(3));
    bench.load(&program(GROUP_BYTES)).await.unwrap();
    assert_eq!(controls(&bench.sim), [0xA8, 0xA9]);
    wait(1.0).await;
    assert_eq!(bench.sim.board().boots, 2);
}

#[tokio::test(start_paused = true)]
async fn a_tower_whose_own_events_are_not_the_layouts_is_not_written() {
    let fields = fields();
    let changed = [
        (fields.outputs["Q0.0"].on_true, "Q0.0 True"),
        (fields.outputs["Q0.1"].on_false, "Q0.1 False"),
        (fields.build_successful, "Build Successful"),
        (fields.syntax_error, "Syntax Error"),
    ];
    for (field, name) in changed {
        let bench = Bench::holding(ORIGINAL).await;
        bench.sim.board().memory.insert(field.field.offset, 0x99);
        let checked = check(&bench.bus, &fields, &program(GROUP_BYTES), &detectors()).await;
        for error in [
            checked.unwrap_err().to_string(),
            bench.load(&program(GROUP_BYTES)).await.unwrap_err().to_string(),
        ] {
            assert!(error.contains(name) && error.contains("captured again"), "{error}");
        }
        assert_eq!(bench.writes(), 0);
        assert!(!bench.backup().exists());
    }
}
