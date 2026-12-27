# Research: Tower LCC+Q Logic, Proven With APB

Sources: Tower LCC+Q manual rev-d (`docs/ref/TowerLCC+Q-manual-d.pdf`, for firmware 1.10),
the bundled v1.15 CDI (`app/src-tauri/profiles/RR-CirKits_Inc._Tower-LCC+Q.cdi.xml`), and the
[proposal](tower-stl-logic-proposal.md), including its 2026-12-26 bench test.

## R1. Where the code goes

**Decision**: a new `bowties-core/src/automaton/` module for the automaton and the Tower
target. APB goes in `bowties-core/src/signaling/apb.rs` and builds an automaton.

**Rationale**: facilities produce the automaton and targets consume it
([direction](layout-logic-direction.md)). `automaton/` knows nothing about APB, and APB knows
nothing about STL. Nothing here is protocol behavior, so none of it goes in `lcc-rs`.

**Alternatives**: APB inside `automaton/` (mixes signaling policy into the shared engine); a new
crate (no second consumer yet).

## R2. How the model evaluates

**Decision**: an automaton is an **ordered list of steps**. Each step assigns one name, and
later steps see the new value. A step that reads a stored state before assigning it sees the
value from the previous evaluation. Every stored value starts false.

The caller chooses how often to evaluate and passes the time elapsed; delays are durations.
The Tower's 20 ms scan belongs to the Tower target. APB settles in one evaluation, so its
results do not depend on the rate (checked for 2 to 5 blocks during design; to be asserted
by test).

**Rationale**: this is deterministic, needs nothing Tower-specific, and translates one to one
into STL statements. It runs directly on a computer as it stands.

**Alternatives**: update all states together from the previous scan. The generator would then
need a shadow memory bit for each state, which costs program space the board is short of.

## R3. Expression form

**Decision**: expressions are `signal`, `not signal`, `all of (...)` and `any of (...)`. A
negation applies only to a signal name.

**Rationale**: APB needs nothing else (FR-006), and no negated-group code has to be generated
or simulated.

## R4. STL subset

**Decision**: the generator emits only `A`, `AN`, `O`, `ON`, `A(`, `O(`, `)`, `=`,
`L W#2#n` and `SD`. The simulator accepts exactly this subset and rejects anything else with
an error.

**Rationale**: these are enough, and they leave out what FR-009 excludes. A strict simulator
can't silently misread an instruction. It never uses a bare `O` (AND before OR), so operator
precedence is always explicit in parentheses.

Facts relied on:

| Fact | Source |
|---|---|
| The whole program runs every 20 ms | Manual 6.5.2 |
| `L W#t#v` loads a time; base 0 is 10 ms, so base 2 is 1 s | Manual 6.5.8 (`W#0#10` = 100 ms, `W#2#10` = 10 s) |
| `SD`: the timer bit is true once its input has stayed true for the time, and drops with the input | Manual 6.5.9 |
| At most 7 nested parentheses | Manual 6.3.3 |
| Inputs cannot be assigned; outputs send events only on change | Manual 6.2.2, 6.5.2 |

The simulator is written from these rules, not from the generator. Only the bench proof can
show that both read them correctly.

## R5. Fitting the board

**Decision**: a program is split between statements only, filling Logic groups in order. A
single statement longer than one group, or a program needing more than 16 groups, is reported
as not fitting. Nothing is truncated.

| Limit | Value | Source |
|---|---|---|
| Logic groups | 16 | CDI |
| Bytes per group, including line breaks | 255 (a 256-byte string less its terminator) | CDI |
| Inputs, outputs, memory bits | 128 each | Manual 6.2.2, 6.5.7 |
| Timers | 64 | Manual 6.5.8 |

**Alternatives**: splitting a long statement with extra memory bits. A statement only
outgrows a group at about 30 blocks, so this waits for a real need (YAGNI).

**To confirm on the bench**: that groups run in order as one program, and that the CDI field
accepts 255 characters. A three-block program may fit in one group, so the bench also runs it
deliberately split over two.

**Size**: with `free` set directly from the release timer, the three-block program is well
under one group (the proposal's version was 253 characters).

## R6. Release delay

**Decision**: a fixed 5 seconds, written as `L W#2#5`. The generator accepts whole seconds
from 1 to 999 and rejects other values.

**Rationale**: the spec fixes the delay and lets the bench raise it. Other time bases have no
use yet.

## R7. Proving agreement (SC-001 to SC-003)

**Decision**: an exhaustive search, not random testing. From start-up, apply every
combination of block inputs, each held for one 20 ms step, for the delay less one step, or
for the full delay. Follow every new combined state until none are left. At each step compare three
things:

1. the model,
2. the simulated program,
3. a small table in the test that restates the spec's states and transitions.

Run it for sections of 2, 3 and 4 blocks, and for a split program. A restart is a fresh start
of all three with any inputs.

**Rationale**: the state space is small because timers stop counting at their delay. The
third checker matters because the model and program could agree and both be wrong about APB.

**Alternatives**: `proptest` (samples rather than covers, and adds a dependency to
`bowties-core`).

## R8. Getting the program to a developer (FR-013, SC-006)

**Decision**: a Cargo example, `bowties-core/examples/tower_apb.rs`, that prints an entry
sheet: the text for each Logic group, what each input and output address means, and which
events to enter.

- Input events are the block detectors' own events, which the developer copies across in
  JMRI: clear as True and occupied as False (R9).
- Output events can stay as the board's factory values, which are already distinct for each
  output.

**Rationale**: no app work is in scope, and the example adds nothing to the shipped app.

**Alternatives**: a binary in `bowties-core` or a Tauri command (both ship something no
modeler uses yet).

## R9. Input meaning

**Decision**: each APB input means **block clear**.

**Rationale**: the Tower and the automaton hold only true or false, and both start false.
With "occupied" inputs, a detector that never answers reads as clear and the section is
released. With "clear" inputs it reads as occupied, so both directions stay held. The
release delay alone only covers a slow answer.

**Bench result (2026-12-27)**: the Tower restores saved input values, so this holds only
until a block has first been reported. After that, a detector silent at start-up counts as
its last state. **Accepted**: holding at start-up is best effort, as it would be in JMRI.
See [bench-record.md](bench-record.md#differences).

**Left for the computer target**: a real "unknown" value, if it needs to tell unknown from
occupied.

## R10. The name "automaton"

**Decision**: the shared, target-independent description is an **automaton**. "Logic" stays
for what the boards call their settings (Signal LCC `Logic`, Tower Logic groups).

**Alternatives**: "logic model" (a third meaning of "Logic"), "state machine" (suggests one
current state), "control model" (close to CTC's control point), "rule model" (mast rules),
"behavior model" (Behavior Templates).

## R11. Output meaning

**Decision**: the published outputs are **Eastward permitted** and **Westward permitted**.

**Rationale**: false is what an output is before any program has set it, so false must be the
restrictive value, as for inputs (R9). A Tower with an empty program, or one that never ran,
then reads as not permitted when asked.

**Limit**: this does not fix stale values. The Tower appears to save outputs through a power
cut and announce them before the program corrects them.

**Not adopted**: publishing "direction established". With the direction unknown, neither is
established, so signals reacting to it would not be restricted.
