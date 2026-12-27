# Implementation Plan: Tower LCC+Q Logic, Proven With APB

**Branch**: `026-tower-apb-logic` | **Date**: 2026-12-27 | **Spec**: [spec.md](spec.md)
**Input**: Feature specification from `/specs/026-tower-apb-logic/spec.md`

## Summary

Add a small automaton engine to `bowties-core`: a Tower-independent automaton that runs by
itself, a generator that turns it into Tower LCC+Q STL, and a strict STL simulator. APB for
one single-track section is the only user. Tests search every reachable state and require
the automaton, the generated program and the spec's state table to agree. A developer example
prints what to type into JMRI, and a bench test on a real Tower closes the feature. There is
no app, IPC, layout file or protocol change.

Decisions and their reasons are in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 2021 (stable)  
**Primary Dependencies**: none added; `bowties-core` standard library use only  
**Storage**: N/A  
**Testing**: `cargo test` in `bowties-core`; manual bench test on a Tower LCC+Q with JMRI  
**Target Platform**: library used by the desktop app; program runs on Tower LCC+Q v1.15  
**Project Type**: library module inside an existing desktop application  
**Performance Goals**: the exhaustive tests stay within a few seconds  
**Constraints**: 16 Logic groups of 255 bytes; 128 `I`, `Q` and `M` bits; 64 timers; 20 ms scan  
**Scale/Scope**: one section of 2 or more blocks; a section fits one statement per group up to
about 24 blocks

## Constitution Check

| Principle | Result |
|---|---|
| I, II. Rust and Cargo | Pass |
| III. Test-driven development | Pass. Exhaustive state search replaces sampling; no `lcc-rs` change |
| IV. Protocol correctness | Pass. No wire behavior changes |
| V. UX first | Not applicable until the in-app feature; no UI here |
| VI. TCP only | Not applicable |
| VII. Event management | Not applicable; events are entered with JMRI |

The constitution asks for `cargo fmt` before commits; the repository instructions forbid
running formatters unasked, and they are followed here.

Re-check after design: unchanged, no violations.

## Project Structure

### Documentation (this feature)

```text
specs/026-tower-apb-logic/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md          # includes the bench scenarios
├── contracts/logic-engine.md
├── bench-record.md        # written during the bench proof
└── tasks.md or slices.md  # next step
```

### Source Code (repository root)

```text
bowties-core/
├── src/
│   ├── lib.rs                 # + pub mod automaton
│   ├── automaton/
│   │   ├── mod.rs
│   │   ├── model.rs           # automaton, validation, direct evaluation
│   │   └── tower/
│   │       ├── mod.rs         # board limits
│   │       ├── generator.rs   # automaton → STL groups and addresses
│   │       └── simulator.rs   # STL text → behavior, independent of the above
│   └── signaling/apb.rs       # Section → automaton
├── examples/tower_apb.rs      # prints the JMRI entry sheet
└── tests/tower_apb.rs         # spec scenarios and exhaustive agreement
```

**Structure Decision**: dependencies point one way. `signaling/apb.rs` and `automaton/tower/`
both depend on `automaton/model.rs`, and neither depends on the other.

## Delivery Order

Replaced by the vertical slices in [Architecture Assessment](#architecture-assessment), which
put a first Tower check early.

## Documentation to update during the build

- A new ADR (next number 0021): the automaton as the shared form for targets. The
  [direction](layout-logic-direction.md) asks for it with this step. See
  [Architecture Decisions](#architecture-decisions) for what it must say.
- `aiwiki/owners.md`: the new modules.

## Complexity Tracking

No violations.

## Architecture Assessment

Assessed 2026-12-27; decisions agreed the same day.

### Affected Modules

| Module | Layer | Impact | Notes |
|--------|-------|--------|-------|
| `bowties-core/src/automaton/model` | Backend domain | New | Describes and runs an automaton; knows nothing of APB or STL |
| `bowties-core/src/automaton/tower` | Backend domain | New | Board limits, addresses, program text, simulator |
| `bowties-core/src/signaling/apb` | Backend domain | New | Turns a section into an automaton |
| `bowties-core/src/signaling/mod.rs` | Backend domain | Touched | `pub mod apb`; correct the stale "preview-only" header |
| `bowties-core/src/lib.rs` | Backend domain | Touched | `pub mod automaton` |

### Assessment Summary

Dependencies point one way, nothing reaches `lcc-rs` or the app, and no ADR conflicts. The
feature adds no Contributor or Consumer to a seam in `aiwiki/seams.md`, so no audit date
changed.

ADR-0020 invariant audit (this feature picks no Signal LCC slot):

| Invariant | Status | Evidence |
|---|---|---|
| Every Logic slot Bowties writes comes from `plan_logic_placement` | OK | `signaling/compiler.rs:711` is its only production caller |
| A group is consecutive slots, `Group` then `Last (Single)` | OK | `signaling/compiler.rs:1343`, `:1438`, `:1515` |
| Nothing is placed on a board with bad unowned Logic | OK | `signaling/logic_placement.rs:133`, `:151` |
| `logicPlacement` never names a missing facility | OK | `layout/facilities.rs:491-498`, test at `:1580` |
| Recorded masts and Track Circuits are never re-picked | OK | `signaling/compiler.rs:19`, `:381` |

### Findings

**F1: The shared form assumed the Tower's scan**
- Category: locality
- Affected: automaton, Tower target
- Concern: a future target would inherit 20 ms timing, and behavior could differ by rate.
- Decision: include. The caller chooses the rate, delays are durations, APB results do not
  depend on the rate, and target limits are reported by the target (FR-016, R2).

**F2: A redundant APB rule cost program space**
- Category: depth
- Affected: APB
- Concern: `free` equals `release`; the separate `all clear` condition is not needed.
- Decision: include. The condition step kind goes too, as nothing else uses it.

**F3: Section identified blocks by name**
- Category: duplication
- Affected: APB
- Concern: signaling keys blocks and occupancy events by `block_id`.
- Decision: include. Use block IDs, and `TravelDirection` for the direction outputs.

**F4: An input not heard from read as clear**
- Category: seam
- Affected: automaton, APB, Tower program
- Concern: a silent detector released the section, against "unknown means safe".
- Decision: include. Inputs mean "block clear" (FR-015, R9). Best effort on a Tower, which
  remembers inputs across restarts.

**F5: "Logic" meant three things**
- Category: locality
- Affected: glossary, new modules
- Decision: include. The shared form is the **automaton** (R10).

**F6: Expected bench results had no owner**
- Category: duplication
- Affected: entry sheet example
- Decision: include. Scenarios are defined once in the example and printed with results.

**F7: A false output meant "go ahead"**
- Category: seam
- Affected: APB, Tower program
- Concern: an output no program has set read as not held.
- Decision: include. Publish "permitted" outputs (FR-004, R11).

### Vertical Slices

**S1: A through train, end to end**
- Type: AFK
- Layers: `bowties-core` domain, developer example
- Blocked by: None
- Test: eastbound and westbound trains give the spec's held results in both the automaton
  and the simulated program
- Acceptance: `cargo run --example tower_apb` prints a three-block program, its addresses
  and which events to enter

**S2: First Tower check**
- Type: HITL
- Layers: bench
- Blocked by: S1
- Test: the printed program on a real Tower
- Acceptance: it compiles; one train sets the held events as printed; input learning time is
  recorded, as is what the Tower uses for a detector that is off

**S3: Unknown means held**
- Type: AFK
- Layers: `bowties-core` domain
- Blocked by: S1
- Test: restarts, silent detectors and ambiguous entries hold both ways; exhaustive
  agreement of automaton, program and state table for 2 to 4 blocks; evaluating again with
  no time passed changes nothing
- Acceptance: User Story 2 scenarios pass; SC-001 to SC-003 hold; a one-block section is
  rejected

**S4: Any section length**
- Type: AFK
- Layers: `bowties-core` domain, developer example
- Blocked by: S1
- Test: a split program agrees with the automaton; an oversized one is refused
- Acceptance: the example prints programs across several groups, or says which limit was
  exceeded and by how much

**S5: Full bench proof**
- Type: HITL
- Layers: developer example, bench
- Blocked by: S2, S3, S4
- Test: every scenario in [quickstart.md](quickstart.md)
- Acceptance: the sheet prints expected results for each scenario, and `bench-record.md`
  records what the Tower did

S3 and S4 may run before S2 if the Tower is not available, at the risk of rework.

### Deferred Improvements

None proposed as issues.

### Architecture Decisions

ADR-0021, written during the build, records:

- the automaton as the shared form for targets, and that STL is only an output;
- evaluation rate is not part of an automaton's meaning;
- false is the restrictive reading of every input and published output;
- ADR-0020 covers only Signal LCC `Logic`;
- open for later specs: rate-dependent behavior such as blinking (preferably explicit
  timers), how an event-driven target learns when a timer is due, a real "unknown" input
  value, and the saved map from names to addresses and events;
- open for the later signal feature: what a Signal LCC assumes before it has heard either
  permission event, to be tested on the bench.

