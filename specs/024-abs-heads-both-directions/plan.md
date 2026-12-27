# Implementation Plan: Three-Pin Signal Types and Both Directions for Automatic Block Signals

**Branch**: `024-abs-heads-both-directions` | **Date**: 2026-12-25 | **Spec**: [spec.md](spec.md)
**Input**: Feature specification from `/specs/024-abs-heads-both-directions/spec.md`

## Summary

Add four signal types that use three pins, let a saved facility change type, prove that two signal
facilities can share blocks, and let one facility signal both directions.

- **Signal types**: the five types reduce to two lamp sets in `bowties-core`. The four three-pin types
  share one set, so they always write the same configuration. Lamps are named by aspect (stop,
  approach, clear) instead of color.
- **Pins**: the board still owns them. Every reader and writer uses the same lamp set.
- **Both directions**: the policy and diagrams already support it. The real work is signal identity:
  today a signal could take the identity of the one for the other direction, and new IDs can collide.

See [research.md](research.md) for decisions and rejected alternatives.

## Technical Context

**Language/Version**: Rust 2021 (stable), TypeScript in strict mode, Svelte 5  
**Primary Dependencies**: Tauri 2, SvelteKit 2, serde; no new dependencies  
**Storage**: Layout folder YAML (`facilities.yaml`, `channels.yaml`, `manifest.yaml`); manifest version 6 → 7  
**Testing**: `cargo test` for core and the Tauri backend, Vitest, `npm run check`, and bench tests on two Signal LCCs  
**Target Platform**: Windows, macOS and Linux desktop  
**Project Type**: Desktop application with a Rust core library, a Tauri backend and a Svelte frontend  
**Performance Goals**: No new target; a header pick runs one check, not one per lamp  
**Constraints**: Works offline; older layouts open unchanged with no unsaved changes; no new kind of bus message  
**Scale/Scope**: Per Signal LCC: 16 pins, 8 masts, 8 Track Circuits, 32 Logic. The bench layout has 8 signals on two boards

There are no open clarifications.

## Constitution Check

*GATE: passed before Phase 0 and again after Phase 1.*

| Principle | Before | After design |
|---|---|---|
| I. Rust 2021+ | Pass | Pass. Typed enums; a new type must choose a lamp set to compile. |
| II. Cargo | Pass | Pass. No new dependencies. |
| III. Tests | Pass | Pass. Each slice starts with tests at its owning layer. Hardware claims need bench evidence. |
| IV. Protocol correctness | Pass | Pass. `lcc-rs` is unchanged. Mast rules, speeds, Track Circuits and Logic keep their tested recipe. |
| V. UX first | Pass | Pass. One action wires a head, and an unavailable header says why. |
| VI. TCP only | Not affected | Not affected. No transport changes. |
| VII. Events | Pass | Pass. Blocks' detector events are only read. Changes stay reversible as drafts. |

The constitution asks for `cargo fmt` before commits. The repository's current instructions forbid
write-mode formatters unless the user asks, and those are followed here.

## Architecture

### Ownership

| Concern | Owner |
|---|---|
| Signal type, lamp set, lit lamps, channel style | New `bowties-core/src/signaling/lamp_set.rs` |
| Mast values and lamp positions | `signaling/compiler.rs` (`MAST_RECIPE`), `emit.rs` |
| Pins read from a board | `signaling/outputs.rs` |
| Signal identity, new IDs and default names | `signaling/chain.rs` |
| Saved type and run, versions | `layout/facilities.rs`, `layout/manifest.rs` |
| Saved-facility check and editor seed | `facility_check/mod.rs` |
| Pins during an edit, header placement, type change | `stores/blockSignalsEditor.svelte.ts` |
| When to preview and check | `orchestration/blockSignalsEditorOrchestrator.ts` |
| Saving the record and channels together | `orchestration/facilityOrchestrator.ts` |
| Lamp and type names | New `utils/signalTypes.ts`; `effectiveLayoutStore` resolves a claimant's lamp name from its own facility |
| Header label parsing | `utils/signalOutputLabels.ts` |
| Header availability | New `utils/headerPins.ts` |
| Head preview | New `BlockSignals/SignalHeadPreview.svelte` |
| Header buttons | `SignalLcc/PinGrid.svelte`, through optional props |

### Rules to protect

1. **One lamp table.** The writer, board reader, node-read list and field roles use the same lamp set.
2. **Pins are not saved** in the facility or the channel (ADR-0013).
3. **Interpret a board with the record that wrote it.** One reader takes the record and tree from the effective
   layer; callers don't pair them.
4. **A saved signal ID never changes**, all IDs in a facility are unique, and a default name never repeats one
   already used there.
5. **Done uses the backend check.** The frontend words issues but doesn't decide them.
6. **No automatic pins.** A type or board change never fills a lamp.

### ADR changes, written with the code

- **ADR-0013**: the `three-lamp-signal` style, lamp sets, and aspect names for lamps.
- **ADR-0005**: layout version 7, its two new fields, and channels document 3.0.
- **ADR-0012**: the optional `style` on `SetChannelBinding`.

No new ADR is needed (confirmed by `/design`). The identity rule in `aiwiki/seams.md` changes with S7.

## Project Structure

### Documentation (this feature)

```text
specs/024-abs-heads-both-directions/
├── spec.md
├── plan.md              # This file
├── research.md          # Decisions and findings
├── data-model.md        # Saved fields, lamp sets, identity rules
├── quickstart.md        # Automated and bench checks
├── contracts/
│   └── tauri-ipc.md     # Changed IPC payloads
├── checklists/
│   └── requirements.md
├── slices.md            # Created later by /slices
└── evidence/            # Bench results, created during the build
```

### Source Code (repository root)

```text
bowties-core/
├── src/signaling/        # lamp_set.rs (new), chain, compiler, emit, facts, mod, outputs
├── src/layout/           # facilities, channels, manifest, types
├── src/facility_check/   # saved-facility check and editor seed
└── tests/                # block_signals_*, facility_check, profile contract

app/src-tauri/
├── src/signaling/        # request mapping
├── src/reread/           # lamp names in results
├── src/commands/         # facility_seed
└── profiles/RR-CirKits_Inc._Signal-LCC.profile.yaml

app/src/lib/
├── api/                  # signaling, facilities, facilitySeed, reread
├── stores/               # blockSignalsEditor, channels
├── orchestration/        # blockSignalsEditorOrchestrator, facilityOrchestrator
├── components/BlockSignals/   # Appearance, Wiring, Blocks, SignalHeadPreview (new)
├── components/SignalLcc/      # PinGrid
├── components/Railroad/       # ChannelRow
└── utils/                # signalTypes (new), headerPins (new), pin and warning text

docs/user/railroad.md     # user guide
product/, aiwiki/         # glossary, ADRs, owners, seams
```

**Structure Decision**: Extend the existing core, backend and frontend layers. `lcc-rs` does not change.

## Delivery Order

This was the input for `/design`. The final slices are under [Vertical Slices](#vertical-slices), which
wins where they differ.

| Step | Story | Result | Main proof |
|---|---|---|---|
| 1 | 1 | Lamps named by aspect and one lamp table; no visible change | Existing tests; two-LED edits identical before and after |
| 2 | 1 | Three-LED searchlight: choose, wire each lamp, save, reopen | Compiler, round-trip and editor tests; version 6 layout stays clean |
| 3 | 1 | Header buttons, reasons and combined messages | Store, helper and component tests |
| 4 | 1 | Color, position and color position lights with previews | Identical edits for all four types; **Story 1 bench** |
| 5 | 2 | Change a saved type; checks and re-read cover the third lamp | Store, staging and saved-check tests; **Story 2 bench** |
| 6 | 3 | Shared blocks | Fully and partly overlapping facilities; **Story 3 bench** |
| 7 | 4 | Direction in signal identity, unique IDs | Identity tests for every block edit |
| 8 | 4 | Both directions available in the editor | 16-combination test; **Story 4 bench** |

- Step 1 goes first because it touches most lamp code. Kept separate, it can be reviewed as a change
  with no new behavior.
- Until step 5 lands, the signal type can't be changed on a saved facility.
- Step 7 also fixes an ID collision that one-direction facilities can hit today. It can move earlier.
- Both directions stays disabled until step 7 is complete.
- The user guide changes with steps 4, 5, 6 and 8.

## Test Strategy

| Risk | Test |
|---|---|
| Two-LED output changes during the rename | Compare the full list of edits for a two-block facility before and after |
| Three-pin types drift apart | Compile one input as each type and compare all edits |
| An old layout shows unsaved changes | Load a version 6 layout, seed the editor, choose Done, expect no deltas |
| A pin is read with the wrong lamp set | Unsaved type change: the reading uses the edited record's type |
| A dropped pin stays claimed | Change three to two, then use the pin in a Panel |
| A signal takes the wrong identity | For each block edit, compare ID, name, board and pins for both runs |
| Two signals get one ID | Save eastward, change to westward, add the second direction; also join, reorder, separate |
| Facilities disturb each other | Edit and remove one of two overlapping facilities; the other's edits and placement are unchanged |
| Wrong aspect in either direction | Evaluate the compiled Logic for all 16 occupancy combinations |

New editor tests should seed a saved facility instead of walking every step, because the existing
walks are close to the test timeout.

## Risks

- **Wide rename (step 1)**: about 50 source and test files mention the lamp colors. The compiler finds
  the Rust and TypeScript uses, but not strings in fixtures, so `npm run check` and the full suite
  must both pass.
- **Shared-block surprises (step 6)**: no production change is expected. If one is needed, stop and
  use `architecture-first-fix`.
- **Hardware evidence**: earlier bench work showed one lit lamp per aspect on a mast, but not this
  complete recipe. Automated tests can't replace the bench steps.

## Complexity Tracking

No constitution violations need justification.

## Architecture Assessment

Reviewed 2026-12-25. All eight findings and the slice order were accepted.

### Affected Modules

| Module | Layer | Impact | Notes |
|---|---|---|---|
| `signaling/lamp_set.rs` | Core | New | Signal type to lamps, lit lamps and channel style |
| `signaling/compiler.rs`, `emit.rs` | Core | Modified | Recipe takes lit lamps from the lamp set; scope check allows both directions |
| `signaling/outputs.rs`, `facility_check/mod.rs` | Core | Modified | One layer-matched reader of a signal's lamps |
| `signaling/chain.rs` | Core | Modified | Identity by run and block; unique IDs and default names |
| `signaling/mod.rs`, `facts.rs`, `profile/types.rs` | Core | Modified | Lamp map replaces red/green fields; profile appearance map deleted |
| `layout/facilities.rs`, `channels.rs`, `manifest.rs` | Core | Modified | `signalType`, `run`, optional `style` on `SetChannelBinding`, versions |
| `app/src-tauri` signaling, reread, facility_seed | Backend | Modified | Payload mapping only |
| `blockSignalsEditor.svelte.ts` | Store | Modified | Pins by lamp, `placeHeader`, hidden pins kept |
| `channels.svelte.ts` | Store | Modified | Rebinding compares style as well as binding |
| `facilityOrchestrator.ts` | Orchestrator | Modified | Saves the style core returns |
| `effectiveLayoutStore.svelte.ts` | Layout facade | Modified | Lamp name of a claimant, from its own facility's type |
| `PinGrid.svelte` | Component | Modified | Optional header buttons; Panel unchanged |
| Appearance, Wiring and Blocks steps | Component | Modified | Types and preview, lamps by set, both directions |
| `SignalHeadPreview.svelte`, `signalTypes.ts`, `headerPins.ts` | Component, utils | New | Preview, display names, header availability |

### Assessment Summary

The feature extends existing modules and adds no IPC command, bus message or `lcc-rs` change. The lamp set
is a deep module: writer, reader, preview and saved style all depend on it, and four types share one set.
The findings close gaps where a rule would have had several owners, and one case that broke SC-006.

### Findings

**F1: Two signals can get the same default name**
- Category: seam (signal identity)
- Affected: `chain.rs`
- Concern: after a change of drawn direction, a new signal's default name can repeat a saved one. This breaks SC-006.
- Decision: include (S7). Add the lowest free number: "B1 East 2".

**F2: Callers must pair a record with a board reading**
- Category: depth, locality
- Affected: `outputs.rs`, `facility_check/mod.rs`
- Concern: a caller that passes the wrong lamp set shows a wrong pin without an error.
- Decision: include (S2). One reader takes the layout and signal, and reads the effective layer only. A mast outside Bowties has no lamp name.

**F3: Two lamp tables**
- Category: duplication
- Affected: Signal LCC profile, `profile/types.rs`, `signaling/mod.rs`, `facts.rs`
- Concern: the profile's appearance map repeats the recipe, and no production frontend code reads it.
- Decision: include (S1). Delete the map and its types; the profile declares supported styles only.

**F4: Type-to-style rule in core and the frontend**
- Category: duplication
- Affected: `blockSignalsEditor.svelte.ts`, `facilityOrchestrator.ts`, `channels.svelte.ts`
- Concern: both frontend modules hard-code the style, and rebinding ignores a style-only change.
- Decision: include. Core returns the style (S2); rebinding covers style (S5).

**F5: Lamp names have no single owner**
- Category: locality
- Affected: `pinOwnerText.ts`, `facilityWarningText.ts`, `wiringIssueText.ts`, Wiring step
- Concern: a conflict can name a lamp of another facility with a different type.
- Decision: include (S4). The layout facade resolves the name from the owning facility's type.

**F6: Header labels already have a parser**
- Category: duplication
- Affected: `signalOutputLabels.ts`, `headerPins.ts`
- Concern: a second parser of `#3 H1-R` could disagree with the first.
- Decision: include (S3). Extend the existing parser with the color position.

**F7: Hardware risk tested late**
- Category: demo-ability, risk order
- Affected: slice order
- Concern: the complete three-lamp recipe has not run on a board.
- Decision: include (S2). Bench one two-block facility as soon as the recipe exists.

**F8: Glossary conflicts and gaps**
- Category: locality of domain terms
- Affected: `product/glossary.md`
- Concern: "head" is on an avoid list, and "signal type", "lamp", "header" and "run" are undefined.
- Decision: include in the slices that introduce them: signal type and lamp (S2), head and header (S3), run (S7).

### Vertical Slices

**S1: Name lamps by aspect and keep one lamp table**
- Type: REFACTOR
- Layers: Component, Store, Orchestrator, API, Backend command, Core
- Blocked by: None
- Test: the full list of edits for a two-block, two-LED facility is the same before and after.
- Acceptance: no visible or saved change. The profile appearance map and its types are gone. All existing tests pass with only the renamed fields updated.

**S2: Build a three-LED searchlight facility**
- Type: HITL
- Layers: Component, Store, Orchestrator, API, Backend command, Core
- Blocked by: S1
- Test: create, wire each lamp, save and reopen. A version 6 layout opens as two-LED, and Done leaves no unsaved changes.
- Acceptance: Stop, Approach and Clear each light one lamp on a two-block bench. The type can't yet be changed on a saved facility.
- Architecture note: establishes the lamp set as the source of recipe, reading and style, and the layer-matched reader. Manifest version 7, facilities version 4.0.

**S3: Wire a head by picking a header**
- Type: AFK
- Layers: Component, Store, Utils
- Blocked by: S2
- Test: picking H1 places every lamp of the head with one check. A blocked header gives its reason as its accessible description.
- Acceptance: FR-008 to FR-010a hold, for two-LED signals too. Panel's pin map is unchanged.

**S4: Offer color, position and color position lights**
- Type: AFK, then bench
- Layers: Component, Utils, Layout facade, Core
- Blocked by: S2, S3
- Test: one input compiled as each three-pin type gives identical edits. A conflict with another facility uses that facility's lamp names.
- Acceptance: Appearance previews all five types, position lights explain the center lamp, and the Story 1 bench passes. User guide updated.

**S5: Change a saved facility's signal type**
- Type: AFK, then bench
- Layers: Component, Store, Orchestrator, API, Backend command, Core
- Blocked by: S2, S4
- Test: two to three pins keeps Stop and Clear. Three to two frees the Approach pin for a Panel. Three to three writes nothing to a board. A style-only change is saved.
- Acceptance: Story 2 bench passes, including the re-read message for the third lamp. User guide updated.

**S6: Prove two facilities sharing blocks**
- Type: HITL (bench)
- Layers: tests across Core, Backend and Orchestrator; no production change expected
- Blocked by: S3, S4
- Test: edit and remove one of two overlapping facilities, with full and partial overlap. The other's edits and Logic placement don't change.
- Acceptance: Story 3 bench table passes. If production code must change, stop and use `architecture-first-fix`. User guide updated.

**S7: Recognize a signal by run and block**
- Type: HITL
- Layers: Core, Backend command, API, Orchestrator, Component (visible in Wiring)
- Blocked by: S2 (shares layout version 7)
- Test: join two blocks, reorder, save, then separate them: two distinct signals result. Identity tests cover every block edit for both runs, and a taken default name gets a number.
- Acceptance: no edit gives two signals one ID or default name. Older records read as `withList`.
- Architecture note: replaces the identity rule in the ABS entry of `aiwiki/seams.md`. If S2 has already been released, raise the layout versions again.

**S8: Signal both directions in one facility**
- Type: AFK, then bench
- Layers: Component, Store, Core
- Blocked by: S7
- Test: the compiled Logic gives the right aspect for all eight signals in all 16 occupancy combinations. Adding and removing the second direction leaves the with-list signals unchanged.
- Acceptance: Story 4 bench passes, and Blocks says opposing movements aren't coordinated. Adds the missing backend test for removing a facility with board Logic. User guide updated.

### Deferred Improvements

None.

### Architecture Decisions

No new ADR. Extend ADR-0013 (S1, S2), ADR-0005 (S2, S7) and ADR-0012 (S5) with the code. In the same work,
correct the stale `node_registry.saved_trees` invariant in ADR-0015, a field that no longer exists.
