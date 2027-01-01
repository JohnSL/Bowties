//! What a run leaves behind: a results table and a log of the frames.

use std::io;
use std::path::{Path, PathBuf};

use lcc_rs::NodeID;

use crate::record::{Meaning, Says};
use crate::runner::{RunOutcome, ScenarioResult};
use crate::timeline::{output_name, Difference};

/// What the results are of.
pub struct Run<'a> {
    /// The command, such as `run`.
    pub command: &'a str,
    pub tower: NodeID,
    pub blocks: usize,
    /// Why the run did not finish, if it did not.
    pub stopped: Option<String>,
    pub results: &'a [ScenarioResult],
}

fn results_md(run: &Run) -> String {
    let passed = run.results.iter().filter(|r| r.outcome == RunOutcome::Pass).count();
    let mut text = format!(
        "# Tower bench results\n\n`{}` against Tower {}, {} blocks. {passed} of {} passed.\n",
        run.command,
        run.tower,
        run.blocks,
        run.results.len()
    );
    if let Some(why) = &run.stopped {
        text += &format!("\nStopped early: {why}\n");
    }
    text += "\n| Scenario | Name | Result | Permission events | Notes |\n|---|---|---|---|---|\n";
    for result in run.results {
        let events: Vec<String> = result
            .permissions
            .iter()
            .map(|(at, direction, permitted)| {
                let output = output_name(direction, *permitted);
                format!("{:.1} s {output}", at.as_secs_f64())
            })
            .collect();
        text += &format!(
            "| {} | {} | {} | {} | {} |\n",
            result.id,
            cell(&result.name),
            verdict(&result.outcome),
            events.join("; "),
            cell(&notes(result).join("; ")),
        );
    }
    let failed: Vec<(&ScenarioResult, &Vec<Difference>)> = run
        .results
        .iter()
        .filter_map(|result| match &result.outcome {
            RunOutcome::Fail(differences) => Some((result, differences)),
            _ => None,
        })
        .collect();
    if !failed.is_empty() {
        text += "\n## Differences\n\nTimes are from the start of the scenario.\n";
        for (result, differences) in failed {
            text += &format!("\n### {} {}\n\n", result.id, result.name);
            for difference in differences {
                text += &format!("- {difference}\n");
            }
        }
    }
    text
}

fn verdict(outcome: &RunOutcome) -> &'static str {
    match outcome {
        RunOutcome::Pass => "Pass",
        RunOutcome::Fail(_) => "Fail",
        RunOutcome::Inconclusive(_) => "Inconclusive",
        RunOutcome::NotProven(_) => "Not proven",
    }
}

fn notes(result: &ScenarioResult) -> Vec<String> {
    let mut notes = Vec::new();
    if let RunOutcome::Inconclusive(reason) | RunOutcome::NotProven(reason) = &result.outcome {
        notes.push(reason.clone());
    }
    notes.extend(result.note.clone());
    if let Some(after) = result.out_of_date {
        notes.push(format!(
            "announced out-of-date outputs, corrected after {:.1} s",
            after.as_secs_f64()
        ));
    }
    if result.tries > 1 {
        notes.push(format!("{} tries", result.tries));
    }
    notes
}

/// Text that stays in its table cell.
fn cell(text: &str) -> String {
    text.replace('|', "/").replace('\n', " ")
}

/// Every frame of each result's last try, with its time, text and what it is.
fn frames_log(run: &Run) -> String {
    let mut text = String::new();
    for result in run.results {
        text += &format!("== {} {}\n", result.id, result.name);
        for recorded in &result.frames {
            let seconds = recorded.at.as_secs_f64();
            let line = format!("{seconds:9.3}  {}", recorded.frame.to_string());
            match &recorded.meaning {
                Some(meaning) => text += &format!("{line:<44}{}\n", name(meaning)),
                None => text += &format!("{line}\n"),
            }
        }
    }
    text
}

/// How the log words a frame's meaning.
fn name(meaning: &Meaning) -> String {
    let said = |what: String, says: &Says| match says {
        Says::Report => what,
        Says::Question => format!("asking: {what}"),
        Says::Yes => format!("{what}: yes"),
        Says::No => format!("{what}: no"),
        Says::Unknown => format!("{what}: unknown"),
    };
    match meaning {
        Meaning::Restart => "Tower restarted".to_string(),
        Meaning::Block { index, clear, says, .. } => {
            let state = if *clear { "clear" } else { "occupied" };
            said(format!("block {} {state}", index + 1), says)
        }
        Meaning::Output { direction, permitted, says, from_tower } => {
            let name = said(output_name(direction, *permitted), says);
            // Questions are the bench's own.
            match *from_tower || *says == Says::Question {
                true => name,
                false => format!("{name} (not from the Tower)"),
            }
        }
    }
}

/// Writes both files to a new folder `name` in `out`, and gives the folder.
pub fn write(out: &Path, name: &str, run: &Run) -> io::Result<PathBuf> {
    std::fs::create_dir_all(out)?;
    let mut folder = out.join(name);
    let mut number = 1;
    loop {
        match std::fs::create_dir(&folder) {
            Ok(()) => break,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                number += 1;
                folder = out.join(format!("{name}-{number}"));
            }
            Err(error) => return Err(error),
        }
    }
    std::fs::write(folder.join("results.md"), results_md(run))?;
    std::fs::write(folder.join("frames.log"), frames_log(run))?;
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use bowties_core::signaling::TravelDirection;
    use lcc_rs::{EventID, GridConnectFrame, MTI};
    use crate::bus::Watch;
    use crate::layout::{BlockEvents, EventField, EventPair, Field};
    use crate::record::{Listener, Recorded};

    const TOWER: NodeID = NodeID([0x02, 0, 0, 0, 0, 0x01]);

    fn event(kind: u8, number: u8) -> EventID {
        EventID([kind, 0, 0, 0, 0, 0, 0, number])
    }

    fn watched() -> Watch {
        let field = Field { space: 253, offset: 0, size: 8 };
        let pair = |number| EventPair {
            on_true: EventField { field, event: event(2, number) },
            on_false: EventField { field, event: event(2, number + 1) },
        };
        let block = BlockEvents { clear: event(1, 0), occupied: event(1, 1) };
        Watch { blocks: vec![block], detectors: Vec::new(), eastward: pair(0), westward: pair(2) }
    }

    fn frame(mti: MTI, data: &[u8]) -> GridConnectFrame {
        GridConnectFrame::from_mti(mti, 0x123, data.to_vec()).unwrap()
    }

    /// The frames as a recorder keeps them, a second apart. The Tower's alias
    /// is the one `frame` sends from.
    fn recorded(frames: &[GridConnectFrame]) -> Vec<Recorded> {
        let mut listener = Listener::new(watched(), TOWER, 0x123);
        let recorded = frames.iter().enumerate().map(|(n, frame)| Recorded {
            at: Duration::from_secs(n as u64),
            frame: frame.clone(),
            meaning: listener.decode(frame),
        });
        recorded.collect()
    }

    fn result(id: &str, outcome: RunOutcome) -> ScenarioResult {
        ScenarioResult {
            id: id.into(),
            name: format!("name {id}"),
            outcome,
            note: None,
            tries: 1,
            out_of_date: None,
            permissions: Vec::new(),
            frames: Vec::new(),
        }
    }

    fn run(results: &[ScenarioResult]) -> Run<'_> {
        Run { command: "run", tower: TOWER, blocks: 4, stopped: None, results }
    }

    fn row<'a>(text: &'a str, id: &str) -> &'a str {
        text.lines()
            .find(|line| line.starts_with(&format!("| {id} |")))
            .unwrap_or_else(|| panic!("no row {id} in\n{text}"))
    }

    #[test]
    fn the_table_has_results_events_and_notes_then_the_differences() {
        let mut passed = result("1", RunOutcome::Pass);
        passed.tries = 2;
        passed.out_of_date = Some(Duration::from_millis(400));
        passed.permissions = vec![
            (Duration::from_millis(1200), TravelDirection::Westward, false),
            (Duration::from_millis(9000), TravelDirection::Westward, true),
        ];
        let difference = Difference::Missing {
            direction: TravelDirection::Eastward,
            permitted: false,
            expected: Duration::from_secs(1),
        };
        let mut failed = result("2", RunOutcome::Fail(vec![difference.clone()]));
        failed.note = Some("the Tower restarted by itself".into());
        let unproven = result("3", RunOutcome::NotProven("nothing was heard".into()));
        let results = [passed, failed, unproven];
        let text = results_md(&run(&results));

        assert!(text.contains("1 of 3 passed"), "{text}");
        let one = row(&text, "1");
        for part in ["name 1", "Pass", "1.2 s westward false", "9.0 s westward true"] {
            assert!(one.contains(part), "{one}");
        }
        assert!(one.contains("out-of-date") && one.contains("0.4 s"), "{one}");
        assert!(one.contains("2 tries"), "{one}");
        assert!(row(&text, "2").contains("Fail"), "{text}");
        assert!(row(&text, "2").contains("restarted by itself"), "{text}");
        let three = row(&text, "3");
        assert!(three.contains("Not proven") && three.contains("nothing was heard"), "{three}");
        let after = &text[text.find("## Differences").expect("differences")..];
        assert!(after.contains(&difference.to_string()), "{after}");
    }

    #[test]
    fn a_run_that_stopped_early_says_why() {
        let mut stopped = run(&[]);
        stopped.stopped = Some("the connection failed".into());
        let text = results_md(&stopped);
        assert!(text.contains("Stopped early: the connection failed"), "{text}");
    }

    #[test]
    fn the_log_names_the_frames_it_knows() {
        let mut one = result("1", RunOutcome::Pass);
        let frames = [
            frame(MTI::ProducerConsumerEventReport, &event(1, 1).0),
            frame(MTI::ProducerConsumerEventReport, &event(2, 1).0),
            frame(MTI::IdentifyProducers, &event(2, 2).0),
            frame(MTI::ProducerIdentifiedInvalid, &event(2, 2).0),
            frame(MTI::InitializationComplete, TOWER.as_bytes()),
            frame(MTI::VerifiedNode, TOWER.as_bytes()),
        ];
        one.frames = recorded(&frames);
        let results = [one];
        let log = frames_log(&run(&results));
        let lines: Vec<&str> = log.lines().collect();
        assert!(lines[0].contains("name 1"), "{log}");
        let named = [
            "block 1 occupied",
            "eastward false",
            "asking: westward true",
            "westward true: no",
            "Tower restarted",
        ];
        for (line, name) in lines[1..].iter().zip(named) {
            assert!(line.ends_with(name), "{line} / {name}");
        }
        assert!(lines[1].contains(&frames[0].to_string()), "{log}");
        assert!(lines[6].ends_with(&frames[5].to_string()), "{log}");
    }

    #[test]
    fn an_output_from_another_node_is_said_to_be_and_is_not_judged() {
        let other = |mti, data: &[u8]| GridConnectFrame::from_mti(mti, 0x456, data.to_vec());
        let mut one = result("1", RunOutcome::Pass);
        one.frames = recorded(&[
            other(MTI::ProducerConsumerEventReport, &event(2, 1).0).unwrap(),
            other(MTI::ProducerIdentifiedValid, &event(2, 2).0).unwrap(),
        ]);
        assert!(one.frames.iter().all(|r| r.meaning.as_ref().unwrap().event().is_none()));
        let results = [one];
        let log = frames_log(&run(&results));
        let lines: Vec<&str> = log.lines().collect();
        assert!(lines[1].ends_with("eastward false (not from the Tower)"), "{log}");
        assert!(lines[2].ends_with("westward true: yes (not from the Tower)"), "{log}");
    }

    #[test]
    fn each_run_gets_its_own_folder() {
        let dir = tempfile::TempDir::new().unwrap();
        let results = [result("1", RunOutcome::Pass)];
        let first = write(dir.path(), "2026-01-02_03-04-05", &run(&results)).unwrap();
        let second = write(dir.path(), "2026-01-02_03-04-05", &run(&results)).unwrap();
        assert_ne!(first, second);
        for folder in [first, second] {
            assert!(folder.starts_with(dir.path()));
            let text = std::fs::read_to_string(folder.join("results.md")).unwrap();
            assert!(text.contains("name 1"), "{text}");
            assert!(folder.join("frames.log").exists());
        }
    }
}
