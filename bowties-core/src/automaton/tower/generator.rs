//! Turns an automaton into the Tower's STL.

use std::collections::HashMap;
use std::time::Duration;

use super::{BITS_PER_AREA, GROUP_BYTES, LOGIC_GROUPS, MAX_NESTING, TIMERS};
use crate::automaton::{Automaton, Expr, Step, StepKind};

/// The text for the Tower's Logic groups, and where each name went.
///
/// Each list holds `(name, address)` in automaton order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TowerProgram {
    /// Text for Logic groups, in order.
    pub groups: Vec<String>,
    pub inputs: Vec<(String, String)>,
    pub outputs: Vec<(String, String)>,
    /// Stored states.
    pub memory: Vec<(String, String)>,
    pub timers: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GenerateError {
    #[error("the program does not fit the Tower: {excess} over the limit of {limit}")]
    DoesNotFit { limit: Limit, excess: usize },
    #[error("a Tower timer needs whole seconds from 1 to 999, not {0:?}")]
    UnsupportedDelay(Duration),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    Inputs,
    Outputs,
    MemoryBits,
    Timers,
    /// Bytes of text in one statement, which cannot be split over Logic groups.
    GroupBytes,
    LogicGroups,
    /// Parentheses open at once.
    Nesting,
}

impl std::fmt::Display for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Limit::Inputs => "inputs",
            Limit::Outputs => "outputs",
            Limit::MemoryBits => "memory bits",
            Limit::Timers => "timers",
            Limit::GroupBytes => "bytes in one statement",
            Limit::LogicGroups => "Logic groups",
            Limit::Nesting => "open parentheses",
        })
    }
}

/// The same automaton always gives the same text, which holds no names.
///
/// Logic groups are filled in order with whole statements, one per automaton
/// step.
pub fn generate(automaton: &Automaton) -> Result<TowerProgram, GenerateError> {
    generate_within(automaton, GROUP_BYTES)
}

/// [`generate`] with at most `group_bytes` of text in each Logic group, and
/// never more than a group holds.
pub fn generate_within(
    automaton: &Automaton,
    group_bytes: usize,
) -> Result<TowerProgram, GenerateError> {
    let group_bytes = group_bytes.min(GROUP_BYTES);
    let steps_where = |wanted: fn(&StepKind) -> bool| {
        automaton
            .steps()
            .iter()
            .filter(move |step| wanted(&step.kind))
            .map(|step| &step.name)
    };
    let inputs = assign(automaton.inputs(), |n| bit('I', n));
    let outputs = assign(automaton.outputs(), |n| bit('Q', n));
    let memory = assign(steps_where(|kind| *kind == StepKind::State), |n| bit('M', n));
    let timers = assign(
        steps_where(|kind| matches!(kind, StepKind::OnDelay(_))),
        |n| format!("T{n}"),
    );

    check_limit(Limit::Inputs, inputs.len(), BITS_PER_AREA)?;
    check_limit(Limit::Outputs, outputs.len(), BITS_PER_AREA)?;
    check_limit(Limit::MemoryBits, memory.len(), BITS_PER_AREA)?;
    check_limit(Limit::Timers, timers.len(), TIMERS)?;

    for step in automaton.steps() {
        if let StepKind::OnDelay(delay) = step.kind {
            // `L W#2#n` counts whole seconds.
            if delay.subsec_nanos() != 0 || !(1..=999).contains(&delay.as_secs()) {
                return Err(GenerateError::UnsupportedDelay(delay));
            }
        }
    }

    let addresses: HashMap<&str, &str> = [&inputs, &outputs, &memory, &timers]
        .into_iter()
        .flatten()
        .map(|(name, address)| (name.as_str(), address.as_str()))
        .collect();
    let mut writer = Writer {
        addresses,
        lines: Vec::new(),
    };
    let statements: Vec<Vec<String>> = automaton
        .steps()
        .iter()
        .map(|step| writer.statement(step))
        .collect();

    // A statement closes what it opens, so each is measured on its own.
    let deepest = statements.iter().map(|lines| nesting(lines)).max().unwrap_or(0);
    check_limit(Limit::Nesting, deepest, MAX_NESTING)?;
    let statements: Vec<String> = statements.iter().map(|lines| lines.join("\n")).collect();
    let longest = statements.iter().map(String::len).max().unwrap_or(0);
    check_limit(Limit::GroupBytes, longest, group_bytes)?;
    let groups = fill_groups(statements, group_bytes);
    check_limit(Limit::LogicGroups, groups.len(), LOGIC_GROUPS)?;

    Ok(TowerProgram {
        groups,
        inputs,
        outputs,
        memory,
        timers,
    })
}

/// Joins statements into groups of at most `group_bytes`, none split. No
/// statement may be longer than that.
fn fill_groups(statements: Vec<String>, group_bytes: usize) -> Vec<String> {
    let mut groups: Vec<String> = Vec::new();
    for statement in statements {
        match groups.last_mut() {
            Some(group) if group.len() + 1 + statement.len() <= group_bytes => {
                group.push('\n');
                group.push_str(&statement);
            }
            _ => groups.push(statement),
        }
    }
    groups
}

fn check_limit(limit: Limit, used: usize, available: usize) -> Result<(), GenerateError> {
    match used.checked_sub(available) {
        None | Some(0) => Ok(()),
        Some(excess) => Err(GenerateError::DoesNotFit { limit, excess }),
    }
}

/// The most parentheses open at once.
fn nesting(lines: &[String]) -> usize {
    let mut open: usize = 0;
    let mut deepest = 0;
    for line in lines {
        if line.ends_with('(') {
            open += 1;
            deepest = deepest.max(open);
        } else if line == ")" {
            open -= 1;
        }
    }
    deepest
}

/// Pairs each name with the address for its position.
fn assign<'a>(
    names: impl IntoIterator<Item = &'a String>,
    address: impl Fn(usize) -> String,
) -> Vec<(String, String)> {
    names
        .into_iter()
        .enumerate()
        .map(|(n, name)| (name.clone(), address(n)))
        .collect()
}

fn bit(area: char, index: usize) -> String {
    format!("{area}{}.{}", index / 8, index % 8)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Logic {
    And,
    Or,
}

impl Logic {
    fn opcode(self) -> &'static str {
        match self {
            Logic::And => "A",
            Logic::Or => "O",
        }
    }
}

struct Writer<'a> {
    addresses: HashMap<&'a str, &'a str>,
    lines: Vec<String>,
}

impl Writer<'_> {
    /// The lines that evaluate one step and store its result.
    fn statement(&mut self, step: &Step) -> Vec<String> {
        let target = self.addresses[step.name.as_str()].to_string();
        // A whole expression starts a new logic string, so its own operator
        // needs no parentheses.
        let logic = match step.expr {
            Expr::Any(_) => Logic::Or,
            _ => Logic::And,
        };
        self.term(&step.expr, logic, &target);
        match step.kind {
            StepKind::State | StepKind::Output => self.lines.push(format!("= {target}")),
            StepKind::OnDelay(delay) => {
                self.lines.push(format!("L W#2#{}", delay.as_secs()));
                self.lines.push(format!("SD {target}"));
            }
        }
        std::mem::take(&mut self.lines)
    }

    /// Combines `expr` into the current logic string. `target` is the step's
    /// own operand, which a constant is made from.
    fn term(&mut self, expr: &Expr, logic: Logic, target: &str) {
        let opcode = logic.opcode();
        match expr {
            Expr::Signal(name) => {
                let address = self.addresses[name.as_str()];
                self.lines.push(format!("{opcode} {address}"));
            }
            Expr::Not(name) => {
                let address = self.addresses[name.as_str()];
                self.lines.push(format!("{opcode}N {address}"));
            }
            Expr::All(terms) => self.group(Logic::And, terms, logic, target),
            Expr::Any(terms) => self.group(Logic::Or, terms, logic, target),
        }
    }

    /// Combines terms joined by `inner` into a logic string joined by `logic`.
    fn group(&mut self, inner: Logic, terms: &[Expr], logic: Logic, target: &str) {
        let opcode = logic.opcode();
        match terms {
            [only] => self.term(only, logic, target),
            // An empty group is a constant: `x or not x` is true,
            // `x and not x` false.
            [] => {
                let joined = match inner {
                    Logic::And => Logic::Or,
                    Logic::Or => Logic::And,
                };
                let joined = joined.opcode();
                self.lines.push(format!("{opcode}("));
                self.lines.push(format!("{joined} {target}"));
                self.lines.push(format!("{joined}N {target}"));
                self.lines.push(")".to_string());
            }
            _ if inner == logic => {
                for term in terms {
                    self.term(term, logic, target);
                }
            }
            _ => {
                self.lines.push(format!("{opcode}("));
                for term in terms {
                    self.term(term, inner, target);
                }
                self.lines.push(")".to_string());
            }
        }
    }
}
