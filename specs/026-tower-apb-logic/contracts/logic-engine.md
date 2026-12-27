# Contract: `bowties-core` automaton engine

This feature has no IPC, HTTP or file format. Its contract is the library surface below.
Names may be adjusted during TDD; the responsibilities and guarantees may not.

```rust
// automaton/model.rs
Automaton::new(inputs, outputs, steps) -> Result<Automaton, AutomatonError>
AutomatonRun::new(&Automaton)                   // start-up: everything false
AutomatonRun::set_input(name, bool)
AutomatonRun::evaluate(elapsed)                 // one evaluation; the caller chooses the rate
AutomatonRun::output(name) -> bool

// signaling/apb.rs
apb_automaton(&Section) -> Result<Automaton, ApbError>   // TooFewBlocks, DuplicateBlock

// automaton/tower/generator.rs
generate(&Automaton) -> Result<TowerProgram, GenerateError>   // DoesNotFit, UnsupportedDelay
generate_within(&Automaton, group_bytes) -> ...               // smaller budget per Logic group

// automaton/tower/simulator.rs
TowerSim::load(&[group_text]) -> Result<TowerSim, StlError>
TowerSim::set_input(address, bool)
TowerSim::advance(duration)                     // whole 20 ms Tower scans
TowerSim::output(address) -> bool
```

## Guarantees

- The automaton holds no scan period, address, event ID or STL.
- For the APB automaton, evaluating again with the same inputs and no time passed changes
  nothing, so results do not depend on how often it is evaluated.
- APB's permission outputs are named by `TravelDirection`. False means held.
- `generate` is deterministic: the same automaton gives the same text.
- Logic groups are filled in order with whole statements, one per automaton step. A
  statement longer than a group, or more than 16 groups, is `DoesNotFit`.
- Generated text assigns every `M` and `Q` it uses with `=` on every scan (FR-009).
- Generated text holds no names or comments (FR-010).
- `GenerateError` is an enum, so that "the Tower can't express this" can be added when an
  automaton first needs more than STL offers.
- `DoesNotFit` says which limit was exceeded and by how much. No partial program is returned.
- `TowerSim` shares no evaluation code with `Automaton` or the generator. It rejects unknown
  instructions, unbalanced parentheses, nesting deeper than 7, assignment to an input, and a
  group over 255 bytes.

## Program text

One instruction per line, separated by `\n`. A group always ends after a complete statement.
The three-block APB program (`I0.0`–`I0.2` true when clear; `M0.0` eastward, `M0.1`
westward, `M0.2` free):

```text
A I0.0
A I0.1
A I0.2
L W#2#5
SD T0
A(
O M0.0
O(
A M0.2
AN I0.0
A I0.1
A I0.2
)
)
AN T0
= M0.0
A(
O M0.1
O(
A M0.2
AN I0.2
A I0.0
A I0.1
)
)
AN T0
= M0.1
A T0
= M0.2
O M0.2
O M0.0
= Q0.0
O M0.2
O M0.1
= Q0.1
```

The text shows the shape. It has not been compiled on a Tower.

## Entry sheet (`cargo run --example tower_apb`)

Arguments: the number of blocks (default 3) and, for the bench split test, a smaller byte
budget per group.

Prints: each Logic group's text; each input's address, block, and which detector event goes
in True (**clear**) and False (**occupied**); each output's address and meaning; a note that
unused Logic groups must be empty; and the bench scenarios with the permission events the
simulator expects at each step. The scenarios are defined once, in the example.
