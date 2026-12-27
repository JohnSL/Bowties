//! Pure derivation of the signals for an Automatic Block Signals facility.
//!
//! The block list is in travel order for the selected direction. Blocks are
//! grouped into signal blocks (a block joined to the one before it shares its
//! signals), and each signaled direction forms one chain of entrance signals.
//! A signal protects every block and turnout in its signal block and, with
//! three or more aspects, reads the next signal in its chain or whatever lies
//! beyond the last block.

use std::collections::HashSet;

use super::{
    ApproachLighting, BlockSignalsRequest, EntranceEnd, ExitEnd, LayoutSignalFacts, Movements, NextSignal,
    Observation, ProposalIssue, RuleCondition, SavedSignalIdentity, SelectedBlock,
    SignalAspectRule, SignalIndication, SignalPreview, SignalRun, SignalSettings, TravelDirection,
    TurnoutNotLined,
};

const DEFAULT_ASPECTS: u8 = 3;

/// One direction's chain before rules are derived.
struct ChainSignal {
    signal_id: String,
    entrance_block_id: String,
    protected_block_ids: Vec<String>,
    turnout_ids: Vec<String>,
    settings: SignalSettings,
    overridden: bool,
}

pub(super) fn derive_signals(
    request: &BlockSignalsRequest,
    layout: &LayoutSignalFacts,
    issues: &mut Vec<ProposalIssue>,
) -> Vec<SignalPreview> {
    report_request_issues(request, issues);

    let groups = signal_blocks(&request.blocks);
    let mut claimed_saved = HashSet::new();
    // Every saved ID is reserved before any new one is derived, in either run.
    let mut taken_ids: HashSet<String> =
        layout.saved_signals.iter().map(|saved| saved.signal_id.clone()).collect();
    let line_settings = SignalSettings {
        aspects: checked_aspects(request.settings.aspects, None, issues),
        approach_lighting: request.settings.approach_lighting.clone(),
    };

    let mut signals = chain(
        request,
        layout,
        &groups,
        SignalRun::WithList,
        &line_settings,
        &request.exit_end,
        &mut claimed_saved,
        &mut taken_ids,
        issues,
    );
    if request.movements == Movements::BothDirections {
        let reversed = groups
            .iter()
            .rev()
            .map(|group| group.iter().rev().copied().collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let beyond = match &request.entrance_end {
            EntranceEnd::NoPlant => ExitEnd::NothingBeyond,
            EntranceEnd::Plant { plant_id } => ExitEnd::Plant {
                plant_id: plant_id.clone(),
            },
        };
        signals.extend(chain(
            request,
            layout,
            &reversed,
            SignalRun::AgainstList,
            &line_settings,
            &beyond,
            &mut claimed_saved,
            &mut taken_ids,
            issues,
        ));
    }
    name_signals(request, layout, &mut signals);
    signals
}

/// Names every signal, over both runs at once. A typed name, else the saved
/// name, is kept unchanged. The rest get "<block> <direction>" in derivation
/// order, numbered from 2 when a kept name, an earlier default or the rest of
/// the layout already uses it.
fn name_signals(request: &BlockSignalsRequest, layout: &LayoutSignalFacts, signals: &mut [SignalPreview]) {
    let kept: Vec<Option<&String>> = signals
        .iter()
        .map(|signal| {
            request.signal_names.get(&signal.signal_id).or_else(|| {
                layout
                    .saved_signals
                    .iter()
                    .find(|saved| saved.signal_id == signal.signal_id && !saved.name.is_empty())
                    .map(|saved| &saved.name)
            })
        })
        .collect();
    let mut taken = layout.signal_names_in_use.clone();
    taken.extend(kept.iter().flatten().map(|name| (*name).clone()));

    for (signal, kept) in signals.iter_mut().zip(kept) {
        if let Some(name) = kept {
            signal.name = name.clone();
            continue;
        }
        // The layout owns the block's name; the list's copy may be out of date.
        let block_id = &signal.entrance_block_id;
        let block_name = layout.block_names.get(block_id).or_else(|| {
            request.blocks.iter().find(|b| b.block_id == *block_id).map(|b| &b.name)
        });
        let base = format!("{} {}", block_name.unwrap_or(block_id), signal.governs.name_suffix());
        let mut name = base.clone();
        let mut number = 1;
        while !taken.insert(name.clone()) {
            number += 1;
            name = format!("{base} {number}");
        }
        signal.name = name;
    }
}

/// The saved signal ID each signal block of one run keeps, if any. Each saved
/// signal is claimed at most once, and the order of the saved signals does not
/// matter. Within a signal block the blocks are searched in this run's travel
/// order:
///
/// 1. a saved signal of the run whose protected block is here;
/// 2. only after every such match, a saved signal of the run whose protected
///    block is no longer listed but whose saved signal block included one of
///    these blocks.
fn saved_signal_ids(
    request: &BlockSignalsRequest,
    saved_signals: &[SavedSignalIdentity],
    groups: &[Vec<usize>],
    run: &SignalRun,
    claimed_saved: &mut HashSet<usize>,
) -> Vec<Option<String>> {
    let mut claim = |group: &[usize], matches: &dyn Fn(&SavedSignalIdentity, &String) -> bool| {
        let index = group.iter().find_map(|&b| {
            saved_signals.iter().enumerate().position(|(index, saved)| {
                !claimed_saved.contains(&index)
                    && saved.run == *run
                    && matches(saved, &request.blocks[b].block_id)
            })
        })?;
        claimed_saved.insert(index);
        Some(saved_signals[index].signal_id.clone())
    };
    let mut ids: Vec<_> = groups
        .iter()
        .map(|group| claim(group, &|saved, block_id| saved.protected_block == *block_id))
        .collect();
    let listed = |block_id: &String| request.blocks.iter().any(|b| b.block_id == *block_id);
    for (id, group) in ids.iter_mut().zip(groups) {
        if id.is_none() {
            *id = claim(group, &|saved, block_id| {
                !listed(&saved.protected_block) && saved.signal_block.contains(block_id)
            });
        }
    }
    ids
}

/// The ID of a new signal, from its entrance block and run so that changing the
/// drawn direction never changes it. An ID already saved or derived gets the
/// lowest free number.
fn new_signal_id(
    facility_id: &str,
    entrance_block_id: &str,
    run: &SignalRun,
    taken_ids: &mut HashSet<String>,
) -> String {
    let base = format!("signal:{facility_id}:{entrance_block_id}:{}", run.id_suffix());
    let mut id = base.clone();
    let mut number = 1;
    while !taken_ids.insert(id.clone()) {
        number += 1;
        id = format!("{base}:{number}");
    }
    id
}

/// Signal blocks as lists of block indexes, in list order. The first block
/// always starts a signal block, whatever its joined flag says.
pub(crate) fn signal_blocks(blocks: &[SelectedBlock]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        match groups.last_mut() {
            Some(group) if block.joined_to_previous => group.push(index),
            _ => groups.push(vec![index]),
        }
    }
    groups
}

fn chain(
    request: &BlockSignalsRequest,
    layout: &LayoutSignalFacts,
    groups: &[Vec<usize>],
    run: SignalRun,
    line_settings: &SignalSettings,
    beyond: &ExitEnd,
    claimed_saved: &mut HashSet<usize>,
    taken_ids: &mut HashSet<String>,
    issues: &mut Vec<ProposalIssue>,
) -> Vec<SignalPreview> {
    let governs = match run {
        SignalRun::WithList => request.direction.clone(),
        SignalRun::AgainstList => request.direction.opposite(),
    };
    let saved_ids = saved_signal_ids(request, &layout.saved_signals, groups, &run, claimed_saved);
    let skeletons = groups
        .iter()
        .zip(saved_ids)
        .map(|(group, saved_id)| {
            let entrance = &request.blocks[group[0]];
            let signal_id = saved_id.unwrap_or_else(|| {
                new_signal_id(&request.facility_id, &entrance.block_id, &run, taken_ids)
            });
            let turnout_ids = group
                .iter()
                .flat_map(|&index| {
                    let turnouts = request.blocks[index].turnouts.iter().map(|t| t.turnout_id.clone());
                    match run {
                        SignalRun::WithList => turnouts.collect::<Vec<_>>(),
                        SignalRun::AgainstList => turnouts.rev().collect::<Vec<_>>(),
                    }
                })
                .collect();
            let override_settings = request
                .signal_overrides
                .iter()
                .find(|candidate| candidate.signal_id == signal_id);
            let (settings, overridden) = match override_settings {
                Some(custom) => (
                    SignalSettings {
                        aspects: checked_aspects(custom.aspects, Some(&signal_id), issues),
                        approach_lighting: custom.approach_lighting.clone(),
                    },
                    true,
                ),
                None => (line_settings.clone(), false),
            };
            ChainSignal {
                signal_id,
                entrance_block_id: entrance.block_id.clone(),
                protected_block_ids: group
                    .iter()
                    .map(|&index| request.blocks[index].block_id.clone())
                    .collect(),
                turnout_ids,
                settings,
                overridden,
            }
        })
        .collect::<Vec<_>>();

    let last = skeletons.len().saturating_sub(1);
    let uses_next = |index: usize| {
        skeletons[index].settings.aspects >= 3
            && (index < last || *beyond != ExitEnd::NothingBeyond)
    };

    skeletons
        .iter()
        .enumerate()
        .map(|(index, signal)| {
            let next = if signal.settings.aspects < 3 {
                NextSignal::NotUsed
            } else if !uses_next(index) {
                NextSignal::NothingBeyond
            } else if index < last {
                NextSignal::Signal {
                    signal_id: skeletons[index + 1].signal_id.clone(),
                }
            } else {
                match beyond {
                    ExitEnd::TreatAsStop => NextSignal::TreatedAsStop,
                    ExitEnd::Plant { plant_id } => NextSignal::PlantEntrance {
                        plant_id: plant_id.clone(),
                    },
                    ExitEnd::NothingBeyond => NextSignal::NothingBeyond,
                }
            };
            let rules = rules_for(
                signal,
                &next,
                &request.settings.turnout_not_lined,
                index < last && uses_next(index + 1),
            );
            SignalPreview {
                signal_id: signal.signal_id.clone(),
                // Assigned once both runs exist ([`name_signals`]).
                name: String::new(),
                governs: governs.clone(),
                run: run.clone(),
                entrance_block_id: signal.entrance_block_id.clone(),
                protected_block_ids: signal.protected_block_ids.clone(),
                turnout_ids: signal.turnout_ids.clone(),
                settings: signal.settings.clone(),
                overridden: signal.overridden,
                next,
                rules,
                observation: Observation::Unavailable,
                display: None,
                lamps: Vec::new(),
            }
        })
        .collect()
}

/// The conditions and indications for one signal, most restrictive first.
fn rules_for(
    signal: &ChainSignal,
    next: &NextSignal,
    turnout_not_lined: &TurnoutNotLined,
    next_uses_its_next: bool,
) -> Vec<SignalAspectRule> {
    let mut rules = vec![SignalAspectRule {
        condition: RuleCondition::BlockOccupied,
        indication: SignalIndication::Stop,
    }];
    let turnout_indication = match turnout_not_lined {
        TurnoutNotLined::Stop => SignalIndication::Stop,
        TurnoutNotLined::Restricting => SignalIndication::Restricting,
    };
    for turnout_id in &signal.turnout_ids {
        rules.push(SignalAspectRule {
            condition: RuleCondition::TurnoutNotLined {
                turnout_id: turnout_id.clone(),
            },
            indication: turnout_indication.clone(),
        });
    }
    let rule = |condition, indication| SignalAspectRule { condition, indication };
    match next {
        NextSignal::NotUsed | NextSignal::NothingBeyond => {
            rules.push(rule(RuleCondition::BlockClear, SignalIndication::Clear));
        }
        NextSignal::TreatedAsStop => {
            rules.push(rule(
                RuleCondition::ClearNothingBeyondTreatedAsStop,
                SignalIndication::Approach,
            ));
        }
        NextSignal::Signal { .. } | NextSignal::PlantEntrance { .. } => {
            rules.push(rule(RuleCondition::ClearNextAtStop, SignalIndication::Approach));
            let reads_a_signal_of_ours = matches!(next, NextSignal::Signal { .. });
            if signal.settings.aspects >= 4 && reads_a_signal_of_ours && next_uses_its_next {
                rules.push(rule(
                    RuleCondition::ClearNextAtApproach,
                    SignalIndication::AdvanceApproach,
                ));
            }
            rules.push(rule(RuleCondition::ClearNextPermissive, SignalIndication::Clear));
        }
    }
    rules
}

fn checked_aspects(aspects: u8, signal_id: Option<&str>, issues: &mut Vec<ProposalIssue>) -> u8 {
    if (2..=4).contains(&aspects) {
        return aspects;
    }
    issues.push(ProposalIssue::UnsupportedAspectCount {
        signal_id: signal_id.map(str::to_string),
        aspects,
    });
    DEFAULT_ASPECTS
}

fn report_request_issues(request: &BlockSignalsRequest, issues: &mut Vec<ProposalIssue>) {
    let mut seen = HashSet::new();
    for block in &request.blocks {
        if !seen.insert(block.block_id.as_str()) {
            issues.push(ProposalIssue::DuplicateBlock {
                block_id: block.block_id.clone(),
            });
        }
        for turnout in &block.turnouts {
            issues.push(ProposalIssue::TurnoutPositionUnavailable {
                turnout_id: turnout.turnout_id.clone(),
            });
        }
    }
}

impl TravelDirection {
    fn opposite(&self) -> Self {
        match self {
            Self::Eastward => Self::Westward,
            Self::Westward => Self::Eastward,
        }
    }

    fn name_suffix(&self) -> &'static str {
        match self {
            Self::Eastward => "East",
            Self::Westward => "West",
        }
    }
}

impl SignalRun {
    /// The run as written in a signal ID; the same spelling as its serialized form.
    fn id_suffix(&self) -> &'static str {
        match self {
            Self::WithList => "withList",
            Self::AgainstList => "againstList",
        }
    }
}

impl Default for ApproachLighting {
    fn default() -> Self {
        Self::AlwaysLit
    }
}
