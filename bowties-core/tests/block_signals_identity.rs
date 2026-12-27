//! Saved signal IDs win: editing an existing facility keeps the IDs its
//! signals were saved under, matched by protected block.

use bowties_core::signaling::{
    preview_block_signals_with_hardware, BlockSignalsPreview, BlockSignalsRequest, LayoutSignalFacts,
    SavedSignalIdentity, SelectedBlock, TravelDirection,
};

/// A request with the signals the layout holds saved for its facility.
#[derive(Clone, Default)]
struct Line {
    request: BlockSignalsRequest,
    saved_signals: Vec<SavedSignalIdentity>,
}

impl std::ops::Deref for Line {
    type Target = BlockSignalsRequest;
    fn deref(&self) -> &BlockSignalsRequest {
        &self.request
    }
}

impl std::ops::DerefMut for Line {
    fn deref_mut(&mut self) -> &mut BlockSignalsRequest {
        &mut self.request
    }
}

fn preview(line: Line) -> BlockSignalsPreview {
    let layout = LayoutSignalFacts { saved_signals: line.saved_signals, ..Default::default() };
    preview_block_signals_with_hardware(line.request, &layout, Default::default())
}

fn block(id: &str) -> SelectedBlock {
    SelectedBlock { block_id: id.into(), name: id.into(), joined_to_previous: false, turnouts: vec![] }
}

fn one_block(direction: TravelDirection, saved: Vec<SavedSignalIdentity>) -> Line {
    Line {
        request: BlockSignalsRequest {
            facility_id: "abs:f".into(),
            direction,
            blocks: vec![block("block:a")],
            ..Default::default()
        },
        saved_signals: saved,
    }
}

fn saved(signal_id: &str, block: &str) -> SavedSignalIdentity {
    SavedSignalIdentity { signal_id: signal_id.into(), protected_block: block.into(), run: Default::default(), signal_block: vec![], name: String::new() }
}

fn ids(line: Line) -> Vec<String> {
    preview(line).signals.into_iter().map(|s| s.signal_id).collect()
}

#[test]
fn reversed_one_block_line_keeps_the_saved_signal_id() {
    let saved_id = "signal:abs:f:block:a:eastward";
    let request = one_block(TravelDirection::Westward, vec![saved(saved_id, "block:a")]);
    assert_eq!(ids(request), [saved_id]);
}

#[test]
fn unmatched_signal_keeps_the_derived_id() {
    let request = one_block(TravelDirection::Westward, vec![saved("signal:old", "block:other")]);
    assert_eq!(ids(request), ["signal:abs:f:block:a:withList"]);
}

#[test]
fn no_saved_signals_derives_ids() {
    let request = one_block(TravelDirection::Eastward, vec![]);
    assert_eq!(ids(request), ["signal:abs:f:block:a:withList"]);
}

#[test]
fn a_saved_signal_is_claimed_by_at_most_one_derived_signal() {
    let mut request = one_block(TravelDirection::Eastward, vec![saved("signal:old", "block:a")]);
    request.movements = bowties_core::signaling::Movements::BothDirections;
    let got = ids(request);
    assert_eq!(got.len(), 2);
    assert_eq!(got.iter().filter(|id| id.as_str() == "signal:old").count(), 1);
}

#[test]
fn saved_id_carries_names_keyed_by_it() {
    let mut request = one_block(TravelDirection::Westward, vec![saved("signal:old", "block:a")]);
    request.signal_names.insert("signal:old".into(), "Main Home".into());
    let preview = preview(request);
    assert_eq!(preview.signals[0].name, "Main Home");
}

#[test]
fn reordering_a_saved_three_block_line_keeps_each_signal_id_by_its_protected_block() {
    let line = |order: &[&str], saved: Vec<SavedSignalIdentity>| Line {
        request: BlockSignalsRequest {
            facility_id: "abs:f".into(),
            blocks: order.iter().map(|b| block(&format!("block:{b}"))).collect(),
            ..Default::default()
        },
        saved_signals: saved,
    };
    let original = ids(line(&["a", "b", "c"], vec![]));
    let saved_all: Vec<SavedSignalIdentity> =
        original.iter().zip(["a", "b", "c"]).map(|(id, b)| saved(id, &format!("block:{b}"))).collect();
    let reordered = ids(line(&["c", "a", "b"], saved_all));
    assert_eq!(reordered, [original[2].clone(), original[0].clone(), original[1].clone()]);
}

/// A saved identity as `facilities.yaml` or the frontend carries it.
fn saved_run(signal_id: &str, block: &str, run: &str) -> SavedSignalIdentity {
    serde_json::from_value(serde_json::json!({
        "signalId": signal_id, "protectedBlock": block, "run": run,
    }))
    .unwrap()
}

#[test]
fn a_saved_signal_matches_only_a_derived_signal_of_the_same_run() {
    let mut request = one_block(TravelDirection::Eastward, vec![saved_run("signal:back", "block:a", "againstList")]);
    request.movements = bowties_core::signaling::Movements::BothDirections;
    let signals = preview(request).signals;
    assert_ne!(signals[0].signal_id, "signal:back");
    assert_eq!(signals[1].signal_id, "signal:back");
}

/// What saving a preview records for each signal.
fn save(request: &Line) -> Vec<SavedSignalIdentity> {
    preview(request.clone())
        .signals
        .iter()
        .map(|s| {
            let run = serde_json::to_value(&s.run).unwrap();
            saved_run(&s.signal_id, &s.entrance_block_id, run.as_str().unwrap())
        })
        .collect()
}

#[test]
fn join_then_separate_never_moves_an_against_list_identity_to_a_with_list_signal() {
    let mut request = one_block(TravelDirection::Eastward, vec![]);
    request.blocks = vec![block("block:a"), block("block:b")];
    request.movements = bowties_core::signaling::Movements::BothDirections;
    let original = save(&request);
    // Saved order must not matter: against-list signals first.
    request.saved_signals = original.iter().rev().cloned().collect();
    let against: Vec<String> = original[2..].iter().map(|s| s.signal_id.clone()).collect();
    request.blocks[1].joined_to_previous = true;
    request.saved_signals = save(&request);
    request.blocks[1].joined_to_previous = false;
    let signals = preview(request).signals;
    assert!(signals[..2].iter().all(|s| !against.contains(&s.signal_id)), "{:?}", signals[..2].iter().map(|s| &s.signal_id).collect::<Vec<_>>());
}

/// Blocks a, b, c in list order, all sharing one signal block when `joined`.
fn line(ids: &[&str], joined: bool) -> Line {
    let mut request = one_block(TravelDirection::Eastward, vec![]);
    request.movements = bowties_core::signaling::Movements::BothDirections;
    request.blocks = ids.iter().map(|id| block(&format!("block:{id}"))).collect();
    for b in request.blocks.iter_mut().skip(1) {
        b.joined_to_previous = joined;
    }
    request
}

#[test]
fn a_joined_signal_block_keeps_the_signal_its_trains_reach_first_whatever_the_saved_order() {
    let mut saved = save(&line(&["a", "b"], false));
    let (with_a, against_b) = (saved[0].signal_id.clone(), saved[2].signal_id.clone());
    for _ in 0..saved.len() {
        saved.rotate_left(1);
        for order in [saved.clone(), saved.iter().rev().cloned().collect()] {
            let mut joined = line(&["a", "b"], true);
            joined.saved_signals = order;
            assert_eq!(ids(joined), [with_a.clone(), against_b.clone()]);
        }
    }
}

/// What saving records when the signal's blocks are known.
fn saved_block(signal_id: &str, protected: &str, run: &str, signal_block: &[&str]) -> SavedSignalIdentity {
    serde_json::from_value(serde_json::json!({
        "signalId": signal_id, "protectedBlock": protected, "run": run, "signalBlock": signal_block,
    }))
    .unwrap()
}

#[test]
fn a_joined_signal_block_that_lost_its_entrance_keeps_its_signal_on_the_rest() {
    let joined = ["block:a", "block:b", "block:c"];
    let mut request = line(&["b", "c"], true);
    request.saved_signals = vec![
        saved_block("signal:back", "block:c", "againstList", &joined),
        saved_block("signal:with", "block:a", "withList", &joined),
    ];
    // The with-list signal lost its entrance; the against-list one kept it.
    assert_eq!(ids(request.clone()), ["signal:with", "signal:back"]);

    // Separated as well: the first block its trains reach takes it.
    request.blocks[1].joined_to_previous = false;
    assert_eq!(ids(request)[0], "signal:with");
}

#[test]
fn a_protected_block_match_beats_the_rest_of_another_saved_signal_block() {
    let mut request = line(&["b", "d"], true);
    request.saved_signals = vec![
        saved_block("signal:orphan", "block:a", "withList", &["block:a", "block:b"]),
        saved_block("signal:d", "block:d", "withList", &["block:d"]),
    ];
    assert_eq!(ids(request)[0], "signal:d");
}

#[test]
fn a_protected_block_moved_to_another_signal_block_keeps_its_signal() {
    let mut request = line(&["b", "a"], false);
    request.saved_signals = vec![saved_block("signal:a", "block:a", "withList", &["block:a", "block:b"])];
    let got = ids(request);
    assert_eq!(got[1], "signal:a");
    assert_ne!(got[0], "signal:a");
}

#[test]
fn a_new_signal_never_takes_the_id_of_a_kept_one() {
    let mut request = one_block(TravelDirection::Eastward, vec![]);
    request.blocks = vec![block("block:a"), block("block:b")];
    request.blocks[1].joined_to_previous = true;
    request.saved_signals = save(&request);
    let kept = request.saved_signals[0].signal_id.clone();

    request.blocks = vec![block("block:b"), block("block:a")];
    request.blocks[1].joined_to_previous = true;
    request.saved_signals = save(&request);

    request.blocks[1].joined_to_previous = false;
    let got = ids(request);
    assert_eq!(got[0], kept);
    assert_ne!(got[1], kept);
}

#[test]
fn a_new_id_comes_from_the_run_and_takes_the_lowest_free_number() {
    let taken = |id: &str| saved(id, "block:elsewhere");
    for direction in [TravelDirection::Eastward, TravelDirection::Westward] {
        let mut request = line(&["a"], false);
        request.direction = direction;
        assert_eq!(ids(request.clone()), ["signal:abs:f:block:a:withList", "signal:abs:f:block:a:againstList"]);

        // Any saved ID is taken, whether or not its signal is still claimed.
        request.saved_signals = vec![
            taken("signal:abs:f:block:a:withList"),
            taken("signal:abs:f:block:a:withList:3"),
            taken("signal:abs:f:block:a:againstList"),
        ];
        assert_eq!(ids(request), ["signal:abs:f:block:a:withList:2", "signal:abs:f:block:a:againstList:2"]);
    }
}

fn names(request: BlockSignalsRequest, layout: &LayoutSignalFacts) -> Vec<String> {
    preview_block_signals_with_hardware(request, layout, Default::default())
        .signals
        .into_iter()
        .map(|s| s.name)
        .collect()
}

/// Blocks named B1 and B2, signaled both ways.
fn named_line() -> BlockSignalsRequest {
    let mut request = line(&["a", "b"], false).request;
    request.blocks[0].name = "B1".into();
    request.blocks[1].name = "B2".into();
    request
}

fn in_use(names: &[&str]) -> LayoutSignalFacts {
    LayoutSignalFacts { signal_names_in_use: names.iter().map(|n| n.to_string()).collect(), ..Default::default() }
}

#[test]
fn a_default_name_takes_the_lowest_free_number_in_either_run() {
    let layout = in_use(&["B1 East", "B1 East 3", "B2 West", "B2 West 2", "b2 east"]);
    // Names compare exactly, so "b2 east" does not take "B2 East".
    assert_eq!(names(named_line(), &layout), ["B1 East 2", "B2 East", "B2 West 3", "B1 West"]);
}

#[test]
fn a_typed_name_never_changes_and_is_reserved_before_any_default() {
    let mut request = named_line();
    // The last signal in derivation order takes the first one's default.
    request.signal_names.insert("signal:abs:f:block:a:againstList".into(), "B1 East".into());
    // A typed name stays even though the layout already uses it.
    request.signal_names.insert("signal:abs:f:block:b:withList".into(), "Home".into());
    assert_eq!(names(request, &in_use(&["Home"])), ["B1 East 2", "Home", "B2 West", "B1 East"]);
}

#[test]
fn defaults_never_repeat_between_the_two_runs() {
    let mut request = named_line();
    request.blocks[1].name = "B1".into();
    request.signal_names.insert("signal:abs:f:block:a:againstList".into(), "B1 East".into());
    assert_eq!(names(request, &in_use(&[])), ["B1 East 2", "B1 East 3", "B1 West", "B1 East"]);
}

#[test]
fn a_kept_signal_sent_without_a_name_keeps_its_saved_one() {
    let mut request = named_line();
    request.movements = Default::default();
    // The second saved signal holds what the first signal's default would be.
    let kept = |id: &str, block: &str, name: &str| SavedSignalIdentity { name: name.into(), ..saved(id, block) };
    let layout = LayoutSignalFacts {
        saved_signals: vec![kept("signal:a", "block:a", "Yard Home"), kept("signal:b", "block:b", "B1 East")],
        ..Default::default()
    };
    assert_eq!(names(request.clone(), &layout), ["Yard Home", "B1 East"]);

    request.signal_names.insert("signal:a".into(), "Renamed".into());
    assert_eq!(names(request, &layout), ["Renamed", "B1 East"]);
}
