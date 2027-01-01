//! What each command does, over a bus already open.

use std::path::Path;

use bowties_core::automaton::tower::generator::{generate_within, GenerateError, TowerProgram};
use bowties_core::automaton::tower::GROUP_BYTES;
use bowties_core::signaling::apb::{apb_automaton, Section};

use crate::bus::TowerBus;
use crate::layout::{BlockEvents, TowerFields};
use crate::program::{self, backup_path, ProgramError};
use crate::report::{self, Run};
use crate::runner::{watch, Output, RunOutcome, Runner};
use crate::scenario::{scripted, SPLIT};
use crate::trains::Train;

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error(transparent)]
    Program(#[from] ProgramError),
    #[error(transparent)]
    Generate(#[from] GenerateError),
    #[error("cannot make the APB logic: {0}")]
    Automaton(String),
    #[error("cannot write the report: {0}")]
    Report(#[from] std::io::Error),
}

/// Bytes of program in each Logic group for scenario 10.
const SPLIT_BYTES: usize = 150;
/// The scenarios run again with the program split.
const RUN_SPLIT: [u8; 2] = [1, 6];

/// What the commands work from.
pub struct Setup<'a> {
    pub fields: &'a TowerFields,
    /// Each block's events: faked, or the detectors' for `trains`.
    pub events: Vec<BlockEvents>,
    /// Where backups and reports go.
    pub out_dir: &'a Path,
}

impl Setup<'_> {
    fn program(&self, group_bytes: usize) -> Result<TowerProgram, CommandError> {
        let blocks = (1..=self.events.len()).map(|n| n.to_string()).collect();
        let automaton = apb_automaton(&Section::new(blocks))
            .map_err(|e| CommandError::Automaton(format!("{e:?}")))?;
        Ok(generate_within(&automaton, group_bytes)?)
    }
}

/// Whether the Tower holds the program. Only reads.
pub async fn check(
    bus: &TowerBus,
    setup: &Setup<'_>,
    out: &mut dyn Output,
) -> Result<bool, CommandError> {
    let program = setup.program(GROUP_BYTES)?;
    let differs = program::check(bus, setup.fields, &program, &setup.events).await?;
    if differs.is_empty() {
        out.say("The Tower holds the bench program.");
    } else {
        out.say("The Tower does not hold the bench program. These differ:");
        for name in &differs {
            out.say(&format!("  {name}"));
        }
    }
    let backup = backup_path(setup.out_dir, bus.tower());
    if backup.exists() {
        out.say(&format!("There is a backup at {}.", backup.display()));
    }
    Ok(differs.is_empty())
}

/// Loads `program` and says what that wrote.
async fn load(
    bus: &TowerBus,
    setup: &Setup<'_>,
    program: &TowerProgram,
    out: &mut dyn Output,
) -> Result<(), ProgramError> {
    let report =
        program::load(bus, setup.fields, program, &setup.events, setup.out_dir).await?;
    match report.written.len() {
        0 => out.say("The Tower already holds the program."),
        written => out.say(&format!("Wrote {written} fields and restarted the Tower.")),
    }
    Ok(())
}

fn mention_backup(bus: &TowerBus, setup: &Setup<'_>, out: &mut dyn Output) {
    let backup = backup_path(setup.out_dir, bus.tower());
    if backup.exists() {
        out.say(&format!(
            "There is an earlier backup at {}; `restore` will use it.",
            backup.display()
        ));
    }
}

/// Writes the report and says what to do next. Whether all passed.
fn finish(
    setup: &Setup<'_>,
    run: Run<'_>,
    folder: &str,
    out: &mut dyn Output,
) -> Result<bool, CommandError> {
    if let Some(why) = &run.stopped {
        out.say(&format!("Stopped early: {why}"));
    }
    let passed = run.results.iter().filter(|r| r.outcome == RunOutcome::Pass).count();
    out.say(&format!("{passed} of {} passed.", run.results.len()));
    let all = run.stopped.is_none() && passed == run.results.len();
    let written = report::write(setup.out_dir, folder, &run);
    // Said even if the report cannot be written.
    if backup_path(setup.out_dir, run.tower).exists() {
        out.say("The Tower now holds bench settings; `restore` puts the old settings back.");
    }
    out.say(&format!("Report: {}", written?.display()));
    Ok(all)
}

/// Runs the scripted scenarios in `only`, or all. Whether all passed.
pub async fn run(
    bus: &TowerBus,
    setup: &Setup<'_>,
    only: &[u8],
    folder: &str,
    out: &mut dyn Output,
) -> Result<bool, CommandError> {
    let wanted = |number: u8| only.is_empty() || only.contains(&number);
    let program = setup.program(GROUP_BYTES)?;
    let split = setup.program(SPLIT_BYTES)?;
    let every = scripted(setup.events.len());
    let mut whole = every.clone();
    whole.retain(|scenario| wanted(scenario.number));
    let mut again = every;
    again.retain(|scenario| wanted(SPLIT) && RUN_SPLIT.contains(&scenario.number));

    mention_backup(bus, setup, out);
    let mut results = Vec::new();
    let ran = async {
        for (program, scenarios, is_split) in [(&program, &whole, false), (&split, &again, true)] {
            if scenarios.is_empty() {
                continue;
            }
            load(bus, setup, program, out).await?;
            let watch = watch(setup.fields, program, &setup.events, false);
            let mut runner = Runner { bus, program, watch, out: &mut *out };
            runner.scripted(scenarios, is_split, &mut results).await?;
        }
        Ok::<(), ProgramError>(())
    };
    let stopped = ran.await.err().map(|error| error.to_string());
    let tower = bus.tower();
    let blocks = setup.events.len();
    let run = Run { command: "run", tower, blocks, stopped, results: &results };
    finish(setup, run, folder, out)
}

/// Runs the tests with real detectors in `only`, or all. Whether all passed.
pub async fn trains(
    bus: &TowerBus,
    setup: &Setup<'_>,
    only: &[Train],
    folder: &str,
    out: &mut dyn Output,
) -> Result<bool, CommandError> {
    let program = setup.program(GROUP_BYTES)?;
    let chosen = if only.is_empty() { &Train::ALL[..] } else { only };

    mention_backup(bus, setup, out);
    let mut results = Vec::new();
    let ran = async {
        load(bus, setup, &program, out).await?;
        let watch = watch(setup.fields, &program, &setup.events, true);
        let mut runner = Runner { bus, program: &program, watch, out: &mut *out };
        runner.trains(chosen, &mut results).await?;
        Ok::<(), ProgramError>(())
    };
    let stopped = ran.await.err().map(|error| error.to_string());
    let tower = bus.tower();
    let blocks = setup.events.len();
    let run = Run { command: "trains", tower, blocks, stopped, results: &results };
    finish(setup, run, folder, out)
}

/// Puts the Tower's original settings back.
pub async fn restore(
    bus: &TowerBus,
    out_dir: &Path,
    out: &mut dyn Output,
) -> Result<bool, CommandError> {
    let backup = backup_path(out_dir, bus.tower());
    if !backup.exists() {
        out.say(&format!("There is no backup at {}; nothing was changed.", backup.display()));
        return Ok(false);
    }
    let report = program::restore(bus, &backup).await?;
    out.say(&format!("Put {} fields back and restarted the Tower.", report.written.len()));
    out.say(&format!("The backup is now {}.", report.renamed.display()));
    let Some(errors) = report.syntax_errors else {
        return Ok(true);
    };
    out.say("The Tower reports syntax errors in the restored program:");
    for error in errors {
        out.say(&format!("  {error}"));
    }
    Ok(false)
}
