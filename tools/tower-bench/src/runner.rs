//! Runs the scenarios against a Tower and says what each showed.

use std::fmt;
use std::time::Duration;

use bowties_core::automaton::tower::generator::TowerProgram;
use bowties_core::signaling::TravelDirection;
use tokio::time::{sleep, Instant};

use crate::bus::{BusError, TowerBus, Watch};
use crate::layout::{BlockEvents, TowerFields};
use crate::record::{Recorded, Recorder};
use crate::scenario::{Action, Scenario};
use crate::timeline::{judge, Difference, Event, Outcome, Timeline};

/// Where the person running the bench is told things.
pub trait Output: Send {
    fn say(&mut self, text: &str);
}

impl fmt::Display for RunOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunOutcome::Pass => f.write_str("Pass"),
            RunOutcome::Fail(differences) => {
                f.write_str("Fail")?;
                differences.iter().try_for_each(|difference| write!(f, "\n    {difference}"))
            }
            RunOutcome::Inconclusive(reason) => write!(f, "Inconclusive: {reason}"),
            RunOutcome::NotProven(reason) => write!(f, "Not proven: {reason}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    Pass,
    Fail(Vec<Difference>),
    /// The board and the simulator may rightly differ.
    Inconclusive(String),
    /// The record does not show that the scenario happened as intended.
    NotProven(String),
}

#[derive(Debug, Clone)]
pub struct ScenarioResult {
    pub id: String,
    pub name: String,
    pub outcome: RunOutcome,
    /// Something wrong with the record of a failed run.
    pub note: Option<String>,
    pub tries: u32,
    pub out_of_date: Option<Duration>,
    /// The permission events the Tower sent.
    pub permissions: Vec<(Duration, TravelDirection, bool)>,
    pub frames: Vec<Recorded>,
}

/// The events a run watches for. `detectors` is true with real detectors.
pub fn watch(
    fields: &TowerFields,
    program: &TowerProgram,
    events: &[BlockEvents],
    detectors: bool,
) -> Watch {
    let output = |index: usize| fields.outputs[&program.outputs[index].1];
    Watch {
        blocks: events.to_vec(),
        detectors: if detectors { events.to_vec() } else { Vec::new() },
        eastward: output(0),
        westward: output(1),
    }
}

/// How long a clear section may take to be released before a scenario.
const RELEASE_WAIT: Duration = Duration::from_secs(10);
/// For answers to arrive after asking.
pub(crate) const ANSWER: Duration = Duration::from_millis(500);
/// Tries in all for a scenario that keeps being inconclusive.
const TRIES: u32 = 3;

pub struct Runner<'a> {
    pub bus: &'a TowerBus,
    /// The program the Tower holds.
    pub program: &'a TowerProgram,
    pub watch: Watch,
    pub out: &'a mut dyn Output,
}

/// Why a run could not be judged.
pub(crate) enum Stop {
    NotProven(String),
    /// The connection is no good for anything more.
    Bus { during: &'static str, error: BusError },
}

impl From<BusError> for Stop {
    fn from(error: BusError) -> Self {
        Stop::Bus { during: "the run stopped", error }
    }
}

pub(crate) struct Judged {
    outcome: RunOutcome,
    note: Option<String>,
    out_of_date: Option<Duration>,
}

/// What was done during a run, which its record has to show.
#[derive(Default)]
pub(crate) struct Done {
    /// Each block event sent, and whether it reported clear.
    pub(crate) sent: Vec<(usize, bool)>,
    pub(crate) reboots: usize,
    /// When the outputs were asked for.
    pub(crate) asks: Vec<Duration>,
}

impl Runner<'_> {
    /// Runs each scripted scenario, adding its result to `results`. `split`
    /// marks them as scenario 10's. Stops at a bus error.
    pub async fn scripted(
        &mut self,
        scenarios: &[Scenario],
        split: bool,
        results: &mut Vec<ScenarioResult>,
    ) -> Result<(), BusError> {
        for scenario in scenarios {
            let id = match split {
                true => format!("10 ({})", scenario.number),
                false => scenario.number.to_string(),
            };
            self.out.say(&format!("Scenario {id}: {}", scenario.name));
            let mut tries = 1;
            let (recorder, ran) = loop {
                let (recorder, ran) = self.attempt(scenario).await;
                let unsure = matches!(
                    &ran,
                    Ok(Judged { outcome: RunOutcome::Inconclusive(_), .. })
                );
                if !unsure || tries == TRIES {
                    break (recorder, ran);
                }
                tries += 1;
                self.out.say("  inconclusive, trying again");
            };
            self.record_result(id, scenario.name, tries, &recorder, ran, results)?;
        }
        Ok(())
    }

    pub(crate) fn record_result(
        &mut self,
        id: String,
        name: &str,
        tries: u32,
        recorder: &Recorder,
        ran: Result<Judged, Stop>,
        results: &mut Vec<ScenarioResult>,
    ) -> Result<(), BusError> {
        let (judged, broken) = match ran {
            Ok(judged) => (judged, None),
            Err(stop) => {
                let (reason, broken) = match stop {
                    Stop::NotProven(reason) => (reason, None),
                    Stop::Bus { during, error } => (format!("{during}: {error}"), Some(error)),
                };
                let outcome = RunOutcome::NotProven(reason);
                (Judged { outcome, note: None, out_of_date: None }, broken)
            }
        };
        self.out.say(&format!("  {}", judged.outcome));
        let timeline = recorder.timeline().unwrap_or_default();
        let permissions = timeline
            .entries
            .into_iter()
            .filter_map(|entry| match entry.event {
                Event::Output { direction, permitted } => Some((entry.at, direction, permitted)),
                _ => None,
            })
            .collect();
        results.push(ScenarioResult {
            id,
            name: name.to_string(),
            outcome: judged.outcome,
            note: judged.note,
            tries,
            out_of_date: judged.out_of_date,
            permissions,
            frames: recorder.frames(),
        });
        broken.map_or(Ok(()), Err)
    }

    /// One try at a scripted scenario, from a released section.
    async fn attempt(&mut self, scenario: &Scenario) -> (Recorder, Result<Judged, Stop>) {
        let recorder = self.bus.record(self.watch.clone());
        if let Err(stop) = self.clear_all(&recorder).await {
            return (recorder, Err(stop));
        }
        let recorder = self.bus.record(self.watch.clone());
        let ran = self.play(scenario, &recorder).await;
        (recorder, ran)
    }

    async fn clear_all(&mut self, recorder: &Recorder) -> Result<(), Stop> {
        for block in &self.watch.blocks {
            self.bus.send_event(block.clear).await?;
        }
        self.confirm_released(recorder).await
    }

    /// Waits until the Tower answers that both directions are permitted.
    pub(crate) async fn confirm_released(&mut self, recorder: &Recorder) -> Result<(), Stop> {
        let deadline = Instant::now() + RELEASE_WAIT;
        loop {
            let asked = recorder.elapsed();
            self.bus.ask_outputs(&self.watch).await?;
            sleep(ANSWER).await;
            let answers = answers(&recorder.timeline()?, asked, None);
            if answers == [Some(true), Some(true)] {
                return Ok(());
            }
            if Instant::now() >= deadline {
                let said = |answer: Option<bool>| {
                    answer.map_or("nothing".to_string(), |permitted| permitted.to_string())
                };
                return Err(Stop::NotProven(match answers {
                    [None, None] => "the Tower did not answer when asked for its outputs".into(),
                    [east, west] => format!(
                        "the section was not released: asked, the Tower answered eastward {}, \
                         westward {}",
                        said(east),
                        said(west)
                    ),
                }));
            }
        }
    }

    async fn play(&mut self, scenario: &Scenario, recorder: &Recorder) -> Result<Judged, Stop> {
        let mut done = Done::default();
        for step in &scenario.steps {
            match &step.action {
                Action::Blocks(changes) => {
                    for change in changes {
                        let block = self.watch.blocks[change.index];
                        let event = if change.clear { block.clear } else { block.occupied };
                        self.bus.send_event(event).await?;
                        done.sent.push((change.index, change.clear));
                    }
                }
                Action::Reboot => {
                    self.bus.reboot().await?;
                    done.reboots += 1;
                }
            }
            sleep(step.wait).await;
            self.ask(recorder, &mut done).await?;
        }
        self.judged(recorder, &done)
    }

    pub(crate) async fn ask(&mut self, recorder: &Recorder, done: &mut Done) -> Result<(), Stop> {
        done.asks.push(recorder.elapsed());
        self.bus.ask_outputs(&self.watch).await?;
        sleep(ANSWER).await;
        Ok(())
    }

    pub(crate) fn judged(&self, recorder: &Recorder, done: &Done) -> Result<Judged, Stop> {
        let end = recorder.elapsed();
        let timeline = recorder.timeline()?;
        let start = vec![true; self.watch.blocks.len()];
        let verdict = judge(self.program, &start, &timeline, end);
        let missing = proven(&timeline, done).err();
        let (outcome, note) = match (verdict.outcome, missing) {
            (Outcome::Fail(differences), missing) => (RunOutcome::Fail(differences), missing),
            (_, Some(missing)) => (RunOutcome::NotProven(missing), None),
            (Outcome::Pass, None) => (RunOutcome::Pass, None),
            (Outcome::Inconclusive(reason), None) => (RunOutcome::Inconclusive(reason), None),
        };
        Ok(Judged { outcome, note, out_of_date: verdict.out_of_date })
    }
}

/// The last answer for each direction from `since` until `until`.
fn answers(timeline: &Timeline, since: Duration, until: Option<Duration>) -> [Option<bool>; 2] {
    let mut answers = [None, None];
    for entry in &timeline.entries {
        let late = until.is_some_and(|until| entry.at >= until);
        if entry.at < since || late {
            continue;
        }
        if let Event::Answer { direction, permitted } = &entry.event {
            let side = usize::from(*direction == TravelDirection::Westward);
            answers[side] = Some(*permitted);
        }
    }
    answers
}

/// Whether the record shows that the run happened as it was meant to.
fn proven(timeline: &Timeline, done: &Done) -> Result<(), String> {
    let restarts =
        timeline.entries.iter().filter(|entry| entry.event == Event::Restart).count();
    if restarts > done.reboots {
        return Err("the Tower restarted by itself".into());
    }
    if restarts < done.reboots {
        return Err("the Tower's restart was not recorded".into());
    }
    let mut reported = timeline.entries.iter().filter_map(|entry| match entry.event {
        Event::Block { index, clear } => Some((index, clear)),
        _ => None,
    });
    for &(index, clear) in &done.sent {
        if !reported.any(|seen| seen == (index, clear)) {
            let state = if clear { "clear" } else { "occupied" };
            return Err(format!("the record lacks block {} {state}, which was sent", index + 1));
        }
    }
    for (number, &asked) in done.asks.iter().enumerate() {
        let answers = answers(timeline, asked, done.asks.get(number + 1).copied());
        for (answer, direction) in answers.iter().zip(["eastward", "westward"]) {
            if answer.is_none() {
                let at = asked.as_secs_f64();
                return Err(format!(
                    "the Tower did not answer for {direction} when asked at {at:.1} s"
                ));
            }
        }
    }
    Ok(())
}
