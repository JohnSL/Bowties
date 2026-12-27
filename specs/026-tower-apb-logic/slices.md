# Slices: Tower LCC+Q Logic, Proven With APB

Branch: 026-tower-apb-logic
Generated: 2026-12-27
Status: 1/5 slices complete

## Architecture

### Before

```mermaid
flowchart LR
    Sig[signaling<br/>Signal LCC compiler] --> Lcc[Signal LCC boards]
    Tower[Tower LCC+Q]
    Dev[Developer] -->|hand-written STL in JMRI| Tower
```

### After

```mermaid
flowchart LR
    Apb[signaling/apb<br/>Section to automaton] --> Model[automaton/model<br/>describe, validate, run]
    Gen[automaton/tower/generator<br/>STL groups and addresses] --> Model
    Sim[automaton/tower/simulator<br/>STL text to behavior]
    Ex[examples/tower_apb<br/>JMRI entry sheet] --> Apb
    Ex --> Gen
    Ex --> Sim
    Ex -->|developer pastes in JMRI| Tower[Tower LCC+Q]
    Det[Block detector events] --> Tower
    Tower --> Perm[Permission events<br/>seen in JMRI monitor]
```

### Patterns

- **Automaton as the shared form** — logic is described once, apart from any target. It can run by itself, and STL is only an output.
- **One-way dependencies** — APB and the Tower target both depend on the automaton, never on each other.
- **Independent simulator** — the simulator reads STL from the manual's rules and shares no evaluation code with the automaton or the generator.
- **False is restrictive** — inputs mean "block clear" and outputs mean "direction permitted", so anything not yet known holds.

### Module Changes

| Module | Today | After |
|---|---|---|
| `bowties-core/src/automaton/model` | Does not exist | Describes, validates and runs an automaton |
| `bowties-core/src/automaton/tower` | Does not exist | Board limits, addresses, program text, simulator |
| `bowties-core/src/signaling/apb` | Does not exist | Turns a section into an automaton |
| `bowties-core/examples/tower_apb` | Does not exist | Prints the JMRI entry sheet and bench scenarios |

No app, IPC, layout file or protocol change. No seam in `aiwiki/seams.md` gains a Contributor or Consumer.

### Behavior Summary

| Slice | User-visible change | Demoable? |
|---|---|---|
| S1: A through train, end to end | A developer prints an APB program that holds the opposing direction | Yes |
| S2: First Tower check | The program runs on a real Tower and reacts to real detectors | Yes |
| S3: Unknown means held | Neither direction is permitted when the direction can't be known | Yes |
| S4: Any section length | A program prints for any section length, or says why it won't fit | Yes |
| S5: Full bench proof | A real Tower is shown to behave as the simulator predicts | Yes |

---

## Roadmap

| # | Slice title | Label | Blocked by | Status |
|---|---|---|---|---|
| S1 | A through train, end to end | AFK | None | done |
| S2 | First Tower check | HITL | S1 | sketched |
| S3 | Unknown means held | AFK | S1 | sketched |
| S4 | Any section length | AFK | S1 | sketched |
| S5 | Full bench proof | HITL | S2, S3, S4 | sketched |

S3 and S4 may run before S2 if the Tower is not available, at the risk of rework.

### Bench setup (S2 and S5)

The bench is the four-block, two-direction ABS layout on real nodes. The Tower only listens to events, so no wiring changes and the ABS signals keep working. They do not react to the permissions yet. Testing has two passes:

1. **Faked occupancy**: made-up event IDs in the Tower's Logic Inputs, sent from JMRI, for exact control of awkward cases. Nothing answers for them after a reboot, so each block reads occupied until its clear event is sent.
2. **Real detectors**: each block detector's own clear and occupied events, with real trains. Only this pass shows what the Tower learns at start-up.

### S1: A through train, end to end [AFK]

**Intent**: A developer prints an APB program and sees that it holds the opposing direction for a train each way.
**Boundary**: `bowties-core` (automaton, APB, Tower generator and simulator) → developer example
**Blocked by**: None
**Status**: done
**Complexity**: large
**User stories**: US1, US3 (from spec.md)

**Acceptance criteria**:
- [x] `cargo run --example tower_apb` prints the program text for a three-block section, or the number of blocks asked for when it fits one Logic group
- [x] The sheet gives each input's address and block, both output addresses, and which detector event goes in True (clear) and False (occupied)
- [x] Both directions start out not permitted
- [x] Once the section has been clear for the release delay, both directions are permitted
- [x] An eastbound train leaves only eastward permitted until the section clears and the delay passes; a westbound train does the reverse
- [x] The automaton and the simulated program give the same results for both trains

**Tasks**:
- [x] S1-T1: Integration test `bowties-core/tests/tower_apb.rs`: a train each way through a three-block section, in the automaton
- [x] S1-T2: `automaton/model.rs`: ordered steps, validation, direct evaluation
- [x] S1-T3: `signaling/apb.rs`: `Section` to automaton
- [x] S1-T4: `automaton/tower/simulator.rs`: strict STL simulator, written from research R4 without the generator
- [x] S1-T5: `automaton/tower/generator.rs` and `mod.rs`: board limits, addresses, one Logic group; extend the integration test so the program agrees with the automaton
- [x] S1-T6: `examples/tower_apb.rs`: entry sheet with a block count argument
- [x] S1-T7: Validate: `bowties-core` tests pass, the example runs, ADR-0021 and `aiwiki/owners.md` updated

### S2: First Tower check [HITL]

**Intent**: The printed four-block program runs on a real Tower.
**Boundary**: bench → `bench-record.md`
**Blocked by**: S1
**Status**: sketched

**Acceptance criteria**:
- [ ] The Tower compiles the program with no errors
- [ ] With faked occupancy, a train each way produces the permission events the spec's state table predicts (the sheet prints scenarios only from S5), as seen in the JMRI monitor
- [ ] With the real detector events, one train produces the same permission events
- [ ] With one detector's node off and the Tower rebooted, both directions stay not permitted
- [ ] The record shows how long the Tower takes to learn its inputs, and whether the 5-second release delay is enough

**Architecture note**: First proof that our reading of STL matches the board. A difference here can change the generator, the simulator or the approach.

### S3: Unknown means held [AFK]

**Intent**: Whenever the direction can't be known, neither direction is permitted.
**Boundary**: `bowties-core`
**Blocked by**: S1
**Status**: sketched

**Acceptance criteria**:
- [ ] After a restart with a block occupied, neither direction is permitted until the section has been clear for the release delay
- [ ] After a restart with the section clear, both are permitted once the delay passes, with no action
- [ ] A detector that never reports keeps both not permitted
- [ ] Both end blocks occupied together, or a middle block first, permits neither
- [ ] Following, backing out, reversing inside and brief detection drops behave as User Story 1 says
- [ ] For 2, 3 and 4 blocks, the automaton, the program and the spec's state table agree in every reachable state
- [ ] Results do not depend on how often the logic is evaluated
- [ ] A one-block section, or one that lists a block twice, is rejected

### S4: Any section length [AFK]

**Intent**: A developer gets a program for any section length, or a clear reason why it won't fit.
**Boundary**: `bowties-core` → developer example
**Blocked by**: S1
**Status**: sketched

**Acceptance criteria**:
- [ ] A long section (today 6 blocks or more does not fit) prints as several Logic groups, each within 255 bytes and ending on a complete statement
- [ ] A split program behaves the same as the automaton
- [ ] A program that does not fit names the limit and the excess, and prints no partial program
- [ ] A smaller per-group budget can force a short section's program into two groups, as bench scenario 10 needs

### S5: Full bench proof [HITL]

**Intent**: A real Tower is shown to behave as the simulator predicts.
**Boundary**: developer example → bench → `bench-record.md`
**Blocked by**: S2, S3, S4
**Status**: sketched

**Acceptance criteria**:
- [ ] The sheet prints every scenario in [quickstart.md](quickstart.md), with expected results, for the number of blocks asked for
- [ ] The record shows what the Tower did for each scenario on the four-block layout
- [ ] The record shows compile success, input learning time, how long the out-of-date output announcement lasts, memory bits after a reboot and a power cut, and whether a saved input value is restored
- [ ] Every difference from the simulator is resolved, or the approach is reconsidered, before later work starts

**Architecture note**: This is the gate for the later signal and in-app features.

<!-- Session: 2026-12-27 — Completed S1 (validated by the developer). Next: S2 (HITL, needs the Tower); S3 or S4 may go first. One Logic group holds up to 5 blocks, so the four-block bench program needs no split. -->
