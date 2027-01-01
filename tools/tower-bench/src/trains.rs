//! The tests with real detectors, where a person runs trains and cuts the
//! power.

use std::str::FromStr;
use std::time::Duration;

use tokio::time::{sleep, Instant};

use crate::bus::BusError;
use crate::record::Recorder;
use crate::runner::{Done, Judged, Runner, ScenarioResult, Stop, ANSWER};
use crate::timeline::{Entry, Event, Timeline};

/// A test with real detectors, which needs a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Train {
    Eastbound,
    Westbound,
    CutLeftInPlace,
    CutRemoved,
    CutAdded,
}

impl Train {
    pub fn name(self) -> &'static str {
        match self {
            Train::Eastbound => "Eastbound train through",
            Train::Westbound => "Westbound train through",
            Train::CutLeftInPlace => "Power cut, train left in place",
            Train::CutRemoved => "Power cut, train removed",
            Train::CutAdded => "Power cut, train added",
        }
    }

    pub const ALL: [Train; 5] = [
        Train::Eastbound,
        Train::Westbound,
        Train::CutLeftInPlace,
        Train::CutRemoved,
        Train::CutAdded,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Train::Eastbound => "T1",
            Train::Westbound => "T2",
            Train::CutLeftInPlace => "8a",
            Train::CutRemoved => "8b",
            Train::CutAdded => "8c",
        }
    }
}

impl FromStr for Train {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        Train::ALL
            .into_iter()
            .find(|train| train.id().eq_ignore_ascii_case(text))
            .ok_or_else(|| format!("'{text}' is not one of T1, T2, 8a, 8b, 8c"))
    }
}

const POLL: Duration = Duration::from_millis(100);
/// How long a person has to do what was asked.
const GIVE_UP: Duration = Duration::from_secs(600);
/// How often the detectors are asked while waiting for them.
const ASK_AGAIN: Duration = Duration::from_secs(5);
/// How long a train must stay put before the power may go.
const STANDING: Duration = Duration::from_secs(2);
/// A section clear this long has seen a train out.
const PASSED: Duration = Duration::from_secs(7);
/// When the detectors are asked after the Tower restarts, and how long it is
/// then watched.
const FIRST_ASK: Duration = Duration::from_millis(500);
const SECOND_ASK: Duration = Duration::from_secs(3);
const RESTART_WATCH: Duration = Duration::from_secs(9);

impl Runner<'_> {
    /// Runs tests with real detectors. The Tower and `watch` use their events.
    pub async fn trains(
        &mut self,
        trains: &[Train],
        results: &mut Vec<ScenarioResult>,
    ) -> Result<(), BusError> {
        for &train in trains {
            self.out.say(&format!("{}: {}", train.id(), train.name()));
            let mut recorder = self.bus.record(self.watch.clone());
            let ran = match self.ready(&recorder).await {
                Ok(()) => {
                    recorder = self.bus.record(self.watch.clone());
                    self.train(train, &recorder).await
                }
                Err(stop) => Err(stop),
            };
            let id = train.id().to_string();
            self.record_result(id, train.name(), 1, &recorder, ran, results)?;
        }
        Ok(())
    }

    /// Gets the section empty and released before a test with trains.
    async fn ready(&mut self, recorder: &Recorder) -> Result<(), Stop> {
        let count = self.watch.blocks.len();
        self.bus.ask_detectors(&self.watch).await?;
        sleep(ANSWER).await;
        let state = blocks(&recorder.timeline()?.entries, count);
        if !all_clear(&state) {
            self.out.say(&format!(
                "Clear the track: take every train out of the section (detectors show {}).",
                describe(&state)
            ));
            self.wait_until(recorder, "the track to be cleared", true, |timeline, _| {
                all_clear(&blocks(&timeline.entries, count))
            })
            .await?;
        }
        self.confirm_released(recorder).await
    }

    async fn wait_until(
        &mut self,
        recorder: &Recorder,
        what: &str,
        ask_detectors: bool,
        mut done: impl FnMut(&Timeline, Duration) -> bool,
    ) -> Result<Timeline, Stop> {
        let deadline = Instant::now() + GIVE_UP;
        let mut asked = Instant::now();
        loop {
            let timeline = recorder.timeline()?;
            if done(&timeline, recorder.elapsed()) {
                return Ok(timeline);
            }
            if Instant::now() >= deadline {
                return Err(Stop::NotProven(format!(
                    "gave up after {} minutes waiting for {what}",
                    GIVE_UP.as_secs() / 60
                )));
            }
            if ask_detectors && asked.elapsed() >= ASK_AGAIN {
                self.bus.ask_detectors(&self.watch).await?;
                asked = Instant::now();
            }
            sleep(POLL).await;
        }
    }

    async fn train(&mut self, train: Train, recorder: &Recorder) -> Result<Judged, Stop> {
        match train {
            Train::Eastbound | Train::Westbound => self.through(train, recorder).await,
            _ => self.power_cut(train, recorder).await,
        }
    }

    async fn through(&mut self, train: Train, recorder: &Recorder) -> Result<Judged, Stop> {
        let count = self.watch.blocks.len();
        let (way, from, to) = match train {
            Train::Westbound => ("westbound", count, 1),
            _ => ("eastbound", 1, count),
        };
        self.out.say(&format!(
            "Run one train {way}, from block {from} to block {to}, and right out of the section."
        ));
        let what = format!("a train to run {way} through the section");
        self.wait_until(recorder, &what, false, |timeline, now| {
            passed(&timeline.entries, now, from - 1, count)
        })
        .await?;
        let mut done = Done::default();
        self.ask(recorder, &mut done).await?;
        self.judged(recorder, &done)
    }

    async fn power_cut(&mut self, train: Train, recorder: &Recorder) -> Result<Judged, Stop> {
        let count = self.watch.blocks.len();
        if train != Train::CutAdded {
            self.out
                .say("Put a train in one block and leave it standing. Leave the power on.");
            self.wait_until(recorder, "a train to stand in a block", false, |timeline, now| {
                let occupied = !all_clear(&blocks(&timeline.entries, count));
                let changed = timeline.entries.iter().rev().find_map(|entry| {
                    matches!(entry.event, Event::Block { .. }).then_some(entry.at)
                });
                occupied && changed.is_some_and(|at| now >= at + STANDING)
            })
            .await?;
        }
        let meanwhile = match train {
            Train::CutRemoved => "take the train off the track",
            Train::CutAdded => "put a train in the section",
            _ => "leave the train where it is",
        };
        self.out.say(&format!("Cut the bus power, {meanwhile}, then restore power."));
        let lost = |stop| match stop {
            Stop::Bus { error, .. } => {
                Stop::Bus { during: "the connection failed during the power cut", error }
            }
            other => other,
        };
        let restarted = |entry: &Entry| entry.event == Event::Restart;
        let timeline = self
            .wait_until(recorder, "the Tower to come back", false, |timeline, _| {
                timeline.entries.iter().any(restarted)
            })
            .await
            .map_err(lost)?;
        let restart = timeline.entries.iter().position(restarted).expect("waited for");
        let at = timeline.entries[restart].at;

        for ask in [FIRST_ASK, SECOND_ASK] {
            sleep((at + ask).saturating_sub(recorder.elapsed())).await;
            self.bus.ask_detectors(&self.watch).await?;
        }
        sleep((at + RESTART_WATCH).saturating_sub(recorder.elapsed())).await;
        let mut done = Done { reboots: 1, ..Done::default() };
        self.ask(recorder, &mut done).await?;

        // The detectors have to show that the move was made.
        let timeline = recorder.timeline()?;
        let since = blocks(&timeline.entries[restart..], count);
        if let Some(silent) = since.iter().position(Option::is_none) {
            return Err(Stop::NotProven(format!(
                "the detector of block {} did not answer after the restart",
                silent + 1
            )));
        }
        if all_clear(&since) != (train == Train::CutRemoved) {
            return Err(Stop::NotProven(format!(
                "after the power came back the detectors show {}, but you were to {meanwhile}",
                describe(&since)
            )));
        }
        self.judged(recorder, &done)
    }
}

/// Each block's state as last reported: clear, occupied or not heard from.
fn blocks(entries: &[Entry], count: usize) -> Vec<Option<bool>> {
    let mut state = vec![None; count];
    for entry in entries {
        if let Event::Block { index, clear } = entry.event {
            state[index] = Some(clear);
        }
    }
    state
}

fn all_clear(state: &[Option<bool>]) -> bool {
    state.iter().all(|clear| *clear == Some(true))
}

fn describe(state: &[Option<bool>]) -> String {
    let odd: Vec<String> = state
        .iter()
        .enumerate()
        .filter_map(|(index, clear)| match clear {
            Some(true) => None,
            Some(false) => Some(format!("block {} occupied", index + 1)),
            None => Some(format!("nothing from block {}", index + 1)),
        })
        .collect();
    match odd.is_empty() {
        true => "every block clear".to_string(),
        false => odd.join(", "),
    }
}

/// Whether a train that came in at block `from` has been in every block and has
/// been gone for a while. The section starts clear.
fn passed(entries: &[Entry], now: Duration, from: usize, count: usize) -> bool {
    let mut clear = vec![true; count];
    let mut first = None;
    let mut visited = vec![false; count];
    let mut left: Option<Duration> = None;
    let complete = |first, visited: &[bool], left: Option<Duration>, at: Duration| {
        first == Some(from)
            && visited.iter().all(|seen| *seen)
            && left.is_some_and(|left| at >= left + PASSED)
    };
    for entry in entries {
        let Event::Block { index, clear: is_clear } = entry.event else {
            continue;
        };
        if complete(first, &visited, left, entry.at) {
            return true;
        }
        if !is_clear {
            // Another train, once the section has stood empty.
            if first.is_none() || left.is_some_and(|left| entry.at >= left + PASSED) {
                first = Some(index);
                visited = vec![false; count];
            }
            visited[index] = true;
            left = None;
        }
        let changed = clear[index] != is_clear;
        clear[index] = is_clear;
        if changed && clear.iter().all(|c| *c) {
            left = Some(entry.at);
        }
    }
    complete(first, &visited, left, now)
}
