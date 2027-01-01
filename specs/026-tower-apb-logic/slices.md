# Slices: Tower LCC+Q Logic, Proven With APB

Branch: 026-tower-apb-logic
Generated: 2026-12-27
Status: 6/6 slices complete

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
| `bowties-core/examples/tower_apb` | Does not exist | Prints the JMRI entry sheet |
| `tools/tower-bench` | Does not exist | Loads a program into a real Tower, runs the bench scenarios and compares them with the simulator |
| `lcc-rs/src/protocol/memory_config` | Reboot and factory reset commands have each other's codes | Each builds the right command |

No app, IPC or layout file change. The only `lcc-rs` change is the reset command fix (S5). No seam in `aiwiki/seams.md` gains a Contributor or Consumer.

### Behavior Summary

| Slice | User-visible change | Demoable? |
|---|---|---|
| S1: A through train, end to end | A developer prints an APB program that holds the opposing direction | Yes |
| S2: First Tower check | The program runs on a real Tower and reacts to real detectors | Yes |
| S3: Unknown means held | Neither direction is permitted when the direction can't be known | Yes |
| S4: Any section length | A program prints for any section length, or says why it won't fit | Yes |
| S5: Bench runner | A developer runs the bench scenarios on a Tower with one command | Yes |
| S6: Full bench proof | A real Tower is shown to behave as the simulator predicts | Yes |

---

## Roadmap

| # | Slice title | Label | Blocked by | Status |
|---|---|---|---|---|
| S1 | A through train, end to end | AFK | None | done |
| S2 | First Tower check | HITL | S1 | done |
| S3 | Unknown means held | AFK | S1 | done |
| S4 | Any section length | AFK | S1 | done |
| S5 | Bench runner | AFK | S2, S3, S4 | done |
| S6 | Full bench proof | HITL | S5 | done |

S3 and S4 may run before S2 if the Tower is not available, at the risk of rework.

### Bench setup (S2 and S6)

The bench is the four-block, two-direction ABS layout on real nodes. The Tower only listens to events, so no wiring changes and the ABS signals keep working. They do not react to the permissions yet. Testing has two passes:

1. **Faked occupancy**: made-up event IDs in the Tower's Logic Inputs, sent from JMRI, for exact control of awkward cases. Nothing answers for them after a reboot, so each block reads occupied until its clear event is sent.
2. **Real detectors**: each block detector's own clear and occupied events, with real trains. Only this pass shows what the Tower learns at start-up.

All four detectors are wired to the Tower itself (Port I/O lines 1 to 4), so they always restart with it. A silent detector can only be tested with faked events, as S2 did.

From S5, the runner replaces JMRI for the bench. It has its own GridConnect serial adapter, separate from JMRI's, so JMRI can stay open as an independent monitor.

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
- [x] S1-T7: Validate: `bowties-core` tests pass, the example runs, ADR-0022 and `aiwiki/owners.md` updated

### S2: First Tower check [HITL]

**Intent**: The printed four-block program runs on a real Tower.
**Boundary**: bench → `bench-record.md`
**Blocked by**: S1
**Status**: done
**Complexity**: small
**User stories**: US3 (from spec.md)

**Acceptance criteria**:
- [x] The Tower compiles the program with no errors
- [x] With faked occupancy, a train each way produces the permission events the spec's state table predicts (the sheet prints scenarios only from S5), as seen in the JMRI monitor
- [x] With one real detector's events (block 1), occupying and clearing its block changes the permissions as expected; a train through real blocks is left to S5
- [x] What the Tower uses for a detector that is silent at start-up is recorded: the block's remembered state (accepted as best effort)
- [x] The record shows how long the Tower takes to learn its inputs, and whether the 5-second release delay is enough

**Architecture note**: First proof that our reading of STL matches the board. A difference here can change the generator, the simulator or the approach.

**Tasks**:
- [x] S2-T1: Write the procedure and expected results to [bench-record.md](bench-record.md) before the bench run
- [x] S2-T2: Enter the four-block program, reboot, confirm no syntax errors
- [x] S2-T3: Faked occupancy: start-up, then a train each way
- [x] S2-T4: Real detector on block 1: occupy, clear and restart
- [x] S2-T5: Record input learning time and judge the 5-second release delay
- [x] S2-T6: Validate: every difference from the expected results is recorded, and resolved or raised before S5

### S3: Unknown means held [AFK]

**Intent**: Whenever the direction can't be known, neither direction is permitted.
**Boundary**: `bowties-core`
**Blocked by**: S1
**Status**: done
**Complexity**: small
**User stories**: US1, US2 (from spec.md)

**Acceptance criteria**:
- [x] After a restart with a block occupied, neither direction is permitted until the section has been clear for the release delay
- [x] After a restart with the section clear, both are permitted once the delay passes, with no action
- [x] A detector that has never reported keeps both not permitted
- [x] Both end blocks occupied together, or a middle block first, permits neither
- [x] Following, backing out, reversing inside and brief detection drops behave as User Story 1 says
- [x] For 2, 3 and 4 blocks, the automaton, the program and the spec's state table agree in every reachable state
- [x] Results do not depend on how often the logic is evaluated
- [x] A one-block section, or one that lists a block twice, is rejected

**Tasks**:
- [x] S3-T1: Integration test `bowties-core/tests/apb_state_table.rs`: the spec's state table as an independent reference, checked against the automaton and the program from every reachable state for 2, 3 and 4 blocks
- [x] S3-T2: Same file: scripted User Story 1 cases, restart and silent-detector cases, evaluation rate and rejected sections
- [x] S3-T3: Fix whatever the tests show is wrong
- [x] S3-T4: Validate: deliberately broken APB logic fails the tests, `bowties-core` tests pass, `aiwiki/owners.md` updated

### S4: Any section length [AFK]

**Intent**: A developer gets a program for any section length, or a clear reason why it won't fit.
**Boundary**: `bowties-core` → developer example
**Blocked by**: S1
**Status**: done
**Complexity**: small
**User stories**: US3 (from spec.md)

**Acceptance criteria**:
- [x] A long section (today 6 blocks or more does not fit) prints as several Logic groups, each within 255 bytes and ending on a complete statement
- [x] A split program behaves the same as the automaton
- [x] A program that does not fit names the limit and the excess, and prints no partial program
- [x] A smaller per-group budget can force a short section's program into two groups, as bench scenario 10 needs

**Tasks**:
- [x] S4-T1: Integration test `bowties-core/tests/apb_state_table.rs`: the program for an 8-block section and a program split by a small budget agree with the automaton and the state table
- [x] S4-T2: `automaton/tower/generator.rs`: fill Logic groups with whole statements in order; `generate_within` takes a smaller budget; refuse a statement longer than a group or more than 16 groups
- [x] S4-T3: `examples/tower_apb.rs`: optional group budget argument; the limit named in words
- [x] S4-T4: Validate: `bowties-core` tests pass, the example runs, `aiwiki/owners.md` and the engine contract updated

### S5: Bench runner [AFK]

**Intent**: A developer runs the bench scenarios on a real Tower with one command and gets a pass or fail for each.
**Boundary**: `lcc-rs` (reset fix) → `tools/tower-bench`
**Blocked by**: S2, S3, S4
**Status**: done
**Complexity**: large
**User stories**: US3 (from spec.md)

**Acceptance criteria**:
- [x] Every scenario in [quickstart.md](quickstart.md) is defined once, and its expected results come from the simulator
- [x] The runner takes its connection and the Tower's field addresses from a saved layout folder
- [x] It loads the program and input events into the Tower, reads them back, reboots it and reports any syntax error
- [x] Before its first write it saves the values it will replace, and one command puts them back
- [x] It sends the faked occupancy events, watches the permission events, and asks the Tower for its output state when nothing should have changed
- [x] A release 4 to 5 s after the section clears passes; an early, late, missing or extra event fails and is named
- [x] When a step needs hands (trains, bus power) it says what to do, then carries on when it sees the result on the bus
- [x] Each run leaves a timestamped log and a results table
- [x] All of this is tested against a simulated Tower, with no hardware
- [x] The reboot command sends `0xA9` and the factory reset sends `0xAA` with the node ID

**Architecture note**: A developer tool beside `tools/cdi-probe`, so nothing for the bench ships in the app. It uses `bowties-core` for the program, the simulator and the layout files, and `lcc-rs` for the bus. It never sends a factory reset.

One judge checks every scenario, faked or real: it records what happened on the bus with times, replays the same inputs and restarts through the simulator, and compares the permissions. So real trains need no script.

**Tasks**:
- [x] S5-T1: `lcc-rs` `memory_config.rs`: reboot is `0xA9`, factory reset is `0xAA` with the node ID
- [x] S5-T2: `tools/tower-bench` `timeline.rs`: record of a run, and the judge that replays it through the simulator
- [x] S5-T3: `scenario.rs`: the quickstart scenarios for any number of blocks
- [x] S5-T4: `layout.rs`: connection, field addresses, faked and detector events from a layout folder
- [x] S5-T5: `bus.rs`, `record.rs` and `program.rs`: load, read back, reboot, syntax result, backup and restore, against a simulated Tower
- [x] S5-T6: `runner.rs` and `trains.rs`: scripted scenarios, and prompts that wait for the bus
- [x] S5-T7: `report.rs`, `commands.rs`, `cli.rs` and `main.rs`: log, results table and commands; `README.md`
- [x] S5-T8: Validate: `lcc-rs`, `bowties-core` and `tower-bench` tests pass, `aiwiki/owners.md`, quickstart and bench record updated

### S6: Full bench proof [HITL]

**Intent**: A real Tower is shown to behave as the simulator predicts.
**Boundary**: bench runner → bench → `bench-record.md`
**Blocked by**: S5
**Status**: done

**Acceptance criteria**:
- [x] The record shows what the Tower did for each scenario on the four-block layout
- [x] The record shows compile success, input learning time, how long the out-of-date output announcement lasts, memory bits after a reboot and a power cut, and whether a saved input value is restored
- [x] Every difference from the simulator is resolved, or the approach is reconsidered, before later work starts

**Architecture note**: This is the gate for the later signal and in-app features.

<!-- Session: 2026-12-27 — Completed S1 (validated by the developer). Next: S2 (HITL, needs the Tower); S3 or S4 may go first. One Logic group holds up to 5 blocks, so the four-block bench program needs no split. -->
<!-- Session: 2026-12-27 — Completed S2 on the Tower (bench-record.md). Accepted: start-up holding is best effort because the Tower remembers inputs, and the release delay is about 5 s (4 to 5 s). No code or generator change. Next: S3 or S4 (AFK). -->
<!-- Session: 2026-12-27 — Completed S3: tests only (tests/apb_state_table.rs); the APB logic from S1 already met every criterion. Next: S4 (AFK). Its "split program behaves the same" check can reuse the Board harness in that file. -->
<!-- Session: 2026-12-27 — Completed S4 (validated by the developer): programs split over Logic groups (6 blocks is the first to need two). Next: S5 (HITL, needs the Tower). For scenario 10, `-- 4 150` splits the four-block program into two groups. -->
<!-- Session: 2026-12-27 — Merged main (Spec 025); the automaton ADR is now 0022. Split S5: the bench runner first (S5), then the bench proof (S6). Next: S5. -->
<!-- Session: 2026-12-27 — Completed S5 against a simulated Tower only; no real adapter opened yet. Next: S6 (HITL, needs the Tower). Start with `check`, which only reads. To confirm on the board: it answers Identify Producers with Valid or Invalid, reports Build Successful after a reboot, and how it reacts to Update Complete. -->
<!-- Session: 2026-12-28 — S6 on the Tower: `run` 11 of 11, `trains` T2, 8a and 8c passed (bench-record.md). Fixed: the runner did not make its output folder. Next: repeat `trains --only T1,8b`, then `restore`. -->
<!-- Session: 2027-01-01 — Completed S6: T1 and 8b passed, settings restored. All slices done. Next: feature-finish. -->
