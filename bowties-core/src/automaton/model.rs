//! The automaton and a run of it.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// A boolean expression over named signals. Negation applies to a name only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Signal(String),
    Not(String),
    All(Vec<Expr>),
    Any(Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    /// Stored state: may be read before its step, giving the previous value.
    State,
    /// True once the expression has stayed true for the delay.
    OnDelay(Duration),
    /// A published value.
    Output,
}

/// One assignment, defining the state, timer or output called `name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub kind: StepKind,
    pub expr: Expr,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AutomatonError {
    #[error("'{0}' is defined more than once")]
    DuplicateName(String),
    #[error("'{0}' is not defined")]
    UnknownName(String),
    #[error("output '{name}' needs exactly one step, not {steps}")]
    OutputStepCount { name: String, steps: usize },
    #[error("'{0}' is read before its step")]
    ReadBeforeStep(String),
}

/// Named inputs, named outputs and the ordered steps between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Automaton {
    inputs: Vec<String>,
    outputs: Vec<String>,
    steps: Vec<Step>,
}

impl Automaton {
    pub fn new(
        inputs: Vec<String>,
        outputs: Vec<String>,
        steps: Vec<Step>,
    ) -> Result<Self, AutomatonError> {
        check(&inputs, &outputs, &steps)?;
        Ok(Self {
            inputs,
            outputs,
            steps,
        })
    }

    pub(crate) fn inputs(&self) -> &[String] {
        &self.inputs
    }

    pub(crate) fn outputs(&self) -> &[String] {
        &self.outputs
    }

    pub(crate) fn steps(&self) -> &[Step] {
        &self.steps
    }
}

impl Expr {
    fn names(&self) -> Vec<&str> {
        match self {
            Expr::Signal(name) | Expr::Not(name) => vec![name],
            Expr::All(terms) | Expr::Any(terms) => terms.iter().flat_map(Expr::names).collect(),
        }
    }
}

fn check(inputs: &[String], outputs: &[String], steps: &[Step]) -> Result<(), AutomatonError> {
    let duplicate = |name: &String| AutomatonError::DuplicateName(name.clone());

    let mut declared_outputs = HashSet::new();
    for name in outputs {
        if !declared_outputs.insert(name.as_str()) {
            return Err(duplicate(name));
        }
    }
    for name in outputs {
        let count = steps
            .iter()
            .filter(|step| step.kind == StepKind::Output && step.name == *name)
            .count();
        if count != 1 {
            return Err(AutomatonError::OutputStepCount {
                name: name.clone(),
                steps: count,
            });
        }
    }

    let mut defined = HashSet::new();
    for name in inputs.iter().chain(steps.iter().map(|step| &step.name)) {
        if !defined.insert(name.as_str()) {
            return Err(duplicate(name));
        }
    }

    // Inputs, states and the steps already run may be read.
    let mut readable: HashSet<&str> = inputs.iter().map(String::as_str).collect();
    readable.extend(
        steps
            .iter()
            .filter(|step| step.kind == StepKind::State)
            .map(|step| step.name.as_str()),
    );
    for step in steps {
        if step.kind == StepKind::Output && !declared_outputs.contains(step.name.as_str()) {
            return Err(AutomatonError::UnknownName(step.name.clone()));
        }
        for name in step.expr.names() {
            if !defined.contains(name) {
                return Err(AutomatonError::UnknownName(name.to_string()));
            }
            if !readable.contains(name) {
                return Err(AutomatonError::ReadBeforeStep(name.to_string()));
            }
        }
        readable.insert(&step.name);
    }
    Ok(())
}

/// One execution of an automaton. Starts with everything false.
#[derive(Debug, Clone)]
pub struct AutomatonRun<'a> {
    automaton: &'a Automaton,
    values: HashMap<&'a str, bool>,
    /// How long each running timer's expression has been seen true.
    held: HashMap<&'a str, Duration>,
}

impl<'a> AutomatonRun<'a> {
    pub fn new(automaton: &'a Automaton) -> Self {
        let names = automaton
            .inputs
            .iter()
            .chain(automaton.steps.iter().map(|step| &step.name));
        Self {
            automaton,
            values: names.map(|name| (name.as_str(), false)).collect(),
            held: HashMap::new(),
        }
    }

    /// Panics if `name` is not an input of the automaton.
    pub fn set_input(&mut self, name: &str, value: bool) {
        let input = self
            .automaton
            .inputs
            .iter()
            .find(|input| *input == name)
            .unwrap_or_else(|| panic!("no input named '{name}'"));
        self.values.insert(input, value);
    }

    /// Run every step once, `elapsed` after the previous evaluation.
    ///
    /// A timer counts from the first evaluation that sees its expression true,
    /// so the `elapsed` passed to that evaluation does not count.
    pub fn evaluate(&mut self, elapsed: Duration) {
        for step in &self.automaton.steps {
            let name = step.name.as_str();
            let mut value = self.holds(&step.expr);
            if let StepKind::OnDelay(delay) = step.kind {
                if value {
                    let held = self
                        .held
                        .entry(name)
                        .and_modify(|held| *held = held.saturating_add(elapsed))
                        .or_insert(Duration::ZERO);
                    value = *held >= delay;
                } else {
                    self.held.remove(name);
                }
            }
            self.values.insert(name, value);
        }
    }

    /// Panics if `name` is not an output of the automaton.
    pub fn output(&self, name: &str) -> bool {
        assert!(
            self.automaton.outputs.iter().any(|output| output == name),
            "no output named '{name}'"
        );
        self.values[name]
    }

    fn holds(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Signal(name) => self.values[name.as_str()],
            Expr::Not(name) => !self.values[name.as_str()],
            Expr::All(terms) => terms.iter().all(|term| self.holds(term)),
            Expr::Any(terms) => terms.iter().any(|term| self.holds(term)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(name: &str, kind: StepKind, expr: Expr) -> Step {
        Step {
            name: name.to_string(),
            kind,
            expr,
        }
    }

    fn signal(name: &str) -> Expr {
        Expr::Signal(name.to_string())
    }

    fn rejection(inputs: &[&str], outputs: &[&str], steps: Vec<Step>) -> Option<AutomatonError> {
        let owned = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        Automaton::new(owned(inputs), owned(outputs), steps).err()
    }

    #[test]
    fn new_rejects_an_automaton_that_is_not_well_formed() {
        use AutomatonError::*;
        use StepKind::{Output, State};
        let timer = StepKind::OnDelay(Duration::from_secs(1));
        let q = || step("q", Output, signal("a"));
        let name = str::to_string;

        let duplicate = |n: &str| Some(DuplicateName(name(n)));
        assert_eq!(rejection(&["a", "a"], &["q"], vec![q()]), duplicate("a"));
        assert_eq!(rejection(&["a"], &["q", "q"], vec![q()]), duplicate("q"));
        assert_eq!(
            rejection(&["a"], &["q"], vec![step("a", State, signal("a")), q()]),
            duplicate("a")
        );
        let s = || step("s", State, signal("a"));
        assert_eq!(rejection(&["a"], &["q"], vec![s(), s(), q()]), duplicate("s"));

        for expr in [
            signal("x"),
            Expr::Not(name("x")),
            Expr::All(vec![signal("a"), Expr::Any(vec![signal("x")])]),
        ] {
            assert_eq!(
                rejection(&["a"], &["q"], vec![step("q", Output, expr)]),
                Some(UnknownName(name("x")))
            );
        }
        assert_eq!(
            rejection(&["a"], &[], vec![q()]),
            Some(UnknownName(name("q"))),
            "an output step for an undeclared output"
        );

        let count = |steps| Some(OutputStepCount { name: name("q"), steps });
        assert_eq!(rejection(&["a"], &["q"], vec![]), count(0));
        assert_eq!(
            rejection(&["a"], &["q"], vec![step("q", State, signal("a"))]),
            count(0)
        );
        assert_eq!(rejection(&["a"], &["q"], vec![q(), q()]), count(2));

        let early = |n: &str| Some(ReadBeforeStep(name(n)));
        let reads_t = step("s", State, signal("t"));
        let t = step("t", timer, signal("a"));
        assert_eq!(
            rejection(&["a"], &["q"], vec![reads_t, t, q()]),
            early("t")
        );
        assert_eq!(
            rejection(&["a"], &["q"], vec![step("t", timer, signal("t")), q()]),
            early("t")
        );
        assert_eq!(
            rejection(&["a"], &["q"], vec![step("s", State, signal("q")), q()]),
            early("q")
        );

        // A state may be read before its step, including by itself.
        let reads_s = step("r", State, signal("s"));
        let s = step("s", State, signal("s"));
        assert_eq!(rejection(&["a"], &["q"], vec![reads_s, s, q()]), None);
    }
}
