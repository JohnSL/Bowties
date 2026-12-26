# Implementation Plan: Write Layout to Boards

**Branch**: `023-write-layout-to-boards` | **Date**: 2026-12-24 | **Spec**: [spec.md](spec.md)
**Input**: [Feature specification](spec.md)

## Summary

A hidden, experimental Tools command that makes the boards on the bus match the open layout. It is for the maintainer's own testing, so the plan spends effort only on protecting layout files and writing correct values. Everything else that was cut is listed in the [spec](spec.md#possible-future-enhancements).

**Compare** (slices 1 and 2) checks that each board has the same manufacturer, model and version as in the layout, reads its configuration into a buffer, and compares it with the layout values in one pure function.

**Overwrite** (slice 3) sends the differences through a new entry point in the existing configuration writer, one board at a time, and offers a fresh comparison.

The design rests on four choices from [research.md](research.md):

- Neither half changes `LayoutState` or the layout files (R1, R7).
- Matching manufacturer, model and software version establishes that the field definitions match (R3). No CDI is downloaded.
- A saved value is used only when both its path and its address match the field (R2). This protects against values captured before the recent field-address fix.
- The backend keeps the comparison; the frontend never sends values (R10).

## Technical Context

**Language/Version**: Rust 2021 (`bowties-core`, `app/src-tauri`); TypeScript strict; Svelte 5, SvelteKit 2
**Primary Dependencies**: Existing `bowties-core`, `lcc-rs`, Tauri 2 and serde. No new dependency.
**Storage**: None. The layout is only read.
**Testing**: Rust unit tests in `bowties-core` with the writer's `FakePort`; Tauri workflow tests with fake reads; Vitest for the store, orchestrator and dialog; bench checks in [quickstart.md](quickstart.md)
**Target Platform**: The existing Windows, macOS and Linux desktop app
**Project Type**: Desktop frontend, Tauri backend and Rust domain library
**Performance Goals**: Progress is visible within 1 s of starting. Comparing values already read takes under 100 ms per board. Total time is set by the bus: one full configuration read per board, per comparison.
**Constraints**: The layout is never changed. One configuration run at a time. No second write path. No Pending Changes created. No command visible without `BOWTIES_ADVANCED=1`.
**Scale/Scope**: A handful to a few dozen boards, each with up to about 3,000 fields

No NEEDS CLARIFICATION remains.

## Constitution Check

*Evaluated before research and again after the design.*

| Principle / gate | Before research | After design |
|---|---|---|
| I. Rust 2021+, typed errors | Pass | Pass. Board and run results are enums; reasons are text for now. |
| II. Cargo environment | Pass | Pass. No new crate or dependency. |
| III. TDD | Pass, required in build | Pass. The comparison, equality rule and writer entry point are testable without a bus. |
| IV. Protocol correctness | Pass | Pass. There is no new kind of message. `lcc-rs` gets a fix for delayed write replies (R14). |
| V. UX first | Pass | Pass for an experimental tool: preview before writing, a button that states the action, and a reason for every layout board left out. |
| VI. TCP-only | Pass | Pass. Transports are untouched. The principle is older than the transports already shipped. |
| VII. Event management | Pass | Pass. Changes are previewed and confirmed. Event IDs are compared in canonical form. |
| ADR-0001 (one writer) | At risk: its entry points take Pending Changes | Pass. `write_board_fields` lives in the same module and shares its write step (R6). |
| ADR-0002 (backend owns layout data) | Pass | Pass. The frontend sends no configuration data (R10). |
| ADR-0012 (layout data is written only by Save) | At risk: existing read paths record board data | Pass. Both halves take only a read lock (R1, R7). |
| ADR-0015 (a confirmed write updates the layout state) | At risk | Exception while experimental (F5). |
| ADR-0004 (after a re-read, the node is authoritative for unmanaged fields) | To check | Pass. The rule covers accepting re-read values into the layout; this command does not do that. |
| ADR-0016 (one configuration read at a time) | Pass | Pass. Both runs hold the existing guard (R9). Holding it for a write is an exception (F5). |

**ADR-0004**: not an exception. That rule decides what happens to the *layout* when a re-read finds a different value on a board, and re-read is unchanged. This command goes the other way, on an explicit user action, as Sync to Bus already does. It does write fields that have no Pending Change, which nothing else does. That is recorded as an [exception](#adr-exceptions), not as a change to the ADRs.

**Formatting gate**: the constitution asks for `cargo fmt`; the repository instructions forbid running it unless asked. The repository instructions are followed.

The exceptions are accepted for an experimental, hidden command, so Complexity Tracking is empty.

## Project Structure

### Documentation (this feature)

```text
specs/023-write-layout-to-boards/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/tauri-ipc.md
├── checklists/requirements.md
└── slices.md            # created later by /slices
```

### Source Code (repository root)

```text
bowties-core/src/
├── field_codec.rs                 # + "board already holds this value" rule (R4)
├── board_compare/mod.rs           # NEW: writable fields, layout values, differences (R2, R5)
└── sync/writer.rs                 # + write_board_fields; prepare_write takes a field target (R6)

app/src-tauri/src/
├── board_write/mod.rs             # NEW: compare and write workflows
├── commands/board_write.rs        # NEW: IPC boundary
├── commands/cdi.rs                # one "read this board" entry (F3); write_config_value deleted (F6)
├── commands/sync_panel.rs         # typed LivePort failures (F4); Update Complete step extracted (R7)
├── profile/loader.rs              # picker lists only profiles with a bundled CDI (F1)
├── reread/mod.rs                  # uses the shared read entry (F3)
├── menu.rs                        # optional Tools item
├── lib.rs                         # reads BOWTIES_ADVANCED; menu event; menu state; commands
└── state.rs                       # + last comparison

app/src-tauri/profiles/             # NEW: LT-50, CS-105 and B-106 status fields read-only (F1)

app/src/
├── routes/+page.svelte                               # mounts the dialog, wires the menu
└── lib/
    ├── api/boardWrite.ts                             # NEW
    ├── api/config.ts                                 # writeConfigValue deleted (F6)
    ├── stores/boardWrite.svelte.ts                   # NEW: phase and results
    ├── orchestration/boardWriteOrchestrator.ts       # NEW: start check, runs, cancel
    ├── orchestration/syncSessionOrchestrator.svelte.ts # no automatic session while the dialog is open (F2)
    ├── orchestration/menuListeners.ts                # + event binding
    ├── orchestration/layoutLifecycleOrchestrator.ts  # + store reset
    ├── utils/menuEnableState.ts                      # + item
    └── components/BoardWrite/BoardWriteDialog.svelte # NEW, on the Dialog shell (ADR-0014)
```

**Structure Decision**: Pure rules go in `bowties-core`, bus sequencing in the backend module, and frontend sequencing in an orchestrator. The dialog only renders and emits intent. This follows `product/architecture/code-placement-and-ownership.md` and mirrors the re-read feature (spec 022).

## Delivery

Three slices, defined under [Vertical Slices](#vertical-slices): see which boards can be compared, see what differs, and overwrite the boards.

## Verification

| Behaviour | Where it is tested |
|---|---|
| Approximate decimals, cut text and unterminated full-length strings (FR-007) | `field_codec` unit tests |
| Planned over saved value; path and address must agree; read-only and action fields excluded (FR-005, FR-006) | `board_compare` unit tests |
| Neither half changes `LayoutState::revision`, Pending Changes or files (FR-020) | Backend workflow test |
| Different or missing manufacturer, model or version is skipped; an unread board is not written (FR-008, FR-009) | Backend workflow test |
| A refused field does not stop the board; any other failure does (FR-016) | `write_board_fields` tests with `FakePort` |
| Nothing is written when the layout has changed (FR-014) | Backend workflow test |
| Menu item absent unless the variable is `1` (FR-001) | Unit test of the parsing rule |
| Start check, phases and button text (FR-003, FR-013) | Orchestrator, store and component tests |
| No automatic sync session is built while the dialog is open (FR-020) | `syncSessionOrchestrator` test |
| TCS status fields are read-only, and those boards are not in the Add board picker | Profile and loader tests |

## Risks

| Risk | Response |
|---|---|
| Development firmware changes its CDI but keeps its version, so values could go to the wrong addresses | Accepted (R3). The preview shows every difference before anything is written. |
| A board's firmware is updated while Bowties stays connected, so its old version still matches and values could go to the wrong addresses | Accepted while experimental (R3). Reconnecting after the update avoids it. |
| Some boards change a field by themselves, so a difference always returns | Known TCS status fields are read-only (F1). Quickstart slice 2, step 1 finds others. |
| Closing the layout or disconnecting during a run | Left to the tester. The layout cannot be damaged, because nothing is written to it. |

## Documentation when the work lands

- No ADR changes (F5).
- `aiwiki/owners.md`, `flows.md` and `seams.md`: new modules, the workflow, `write_board_fields` as a contributor to the writer seam, and a pointer to the ADR exceptions so that a later audit does not report them as drift.
- `product/glossary.md`: Layout value and Difference.
- Possible future enhancements: the list stays in the spec. An issue was proposed at `/feature-finish` and declined by the product owner (2026-12-25), because the command may never be released.
- No end-user documentation.

## Architecture Assessment

**Date**: 2026-12-24 | **Audit tables**: [invariant-audit.md](invariant-audit.md)

### Affected Modules

| Module | Layer | Impact | Notes |
|---|---|---|---|
| `board_compare` | `bowties-core` | New | Pure comparison: writable fields, layout values, differences |
| `field_codec` | `bowties-core` | Modified | Owns the "board already holds this value" rule |
| `sync::writer` | `bowties-core` | Modified | Second entry point sharing the conversion and write step; typed write failures |
| `board_write` | Backend | New | Identity check, read, compare, write, Update Complete. Read lock on `LayoutState` only |
| `commands/board_write.rs` | Backend | New | IPC boundary |
| Config read stage | Backend | Modified | One "read this board" entry for first read, re-read and compare |
| `commands/sync_panel.rs` | Backend | Modified | Typed failures from `LivePort`; Update Complete step extracted |
| `profile/loader.rs` | Backend | Modified | The Add board picker lists only profiles that have a bundled CDI |
| Bundled TCS profiles | Backend resource | New | Mark live status fields read-only |
| `boardWriteOrchestrator` | Orchestrator | New | Start check, runs, cancel |
| `boardWriteStore` | Store | New | Phase and results; a registered `LayoutScopedParticipant` |
| `syncSessionOrchestrator` | Orchestrator | Modified | No automatic sync session while the dialog is open |
| `BoardWriteDialog` | Component | New | Renders and emits intent only |

### Assessment Summary

The placement is sound: the pure rules, the bus workflow and the frontend sequencing each have one owner. The comparison is a deep module, because all rules about which values are comparable sit behind one function. Read-only access to `LayoutState` makes FR-020 a matter of structure.

The assessment found one correctness problem (F1), one way in which the layout could still change (F2), and several places to share code instead of copying it. The work is split into three slices so that the whole path, from menu to boards, is proved before the long reads are added.

### Findings

**F1: Live status fields would be overwritten**
- Category: seam
- Affected: bundled profiles, `board_compare`, `profile/loader.rs`
- Concern: the TCS LT-50, CS-105 and B-106 expose a "Status" segment in space 1 (Track Voltage, Track Current, Track Status, Temperature and more) as ordinary writable fields. Layouts store old values for them. Overwrite would send those values, and SC-002 could not hold. How the boards respond to such a write is unknown.
- Decision: include. Bundle one small profile per board that marks every Status leaf read-only through the existing `fieldAccess`. The editor then shows those fields as read-only too.
- Constraint: the Add board picker lists every bundled profile, and adding a placeholder needs a bundled CDI. The picker must list only profiles that have one, so that these three do not appear there. ADR-0009 had rejected this filter; the product owner confirmed it on 2026-12-24 and the ADR is extended to match. A test names the profiles that intentionally have no CDI, so a CDI left out by mistake still fails.
- Rejected: asking the board whether the space is read-only (a new kind of bus message, and TCS support is unknown); writing the fields and accepting failures (unsafe until tested).

**F2: Keeping the Sync Panel closed does not protect the layout**
- Category: locality
- Affected: `syncSessionOrchestrator`, `boardWriteStore`
- Concern: the automatic trigger builds a sync session before it opens the panel. Building one can clear Pending Changes and rewrite layout files, which breaks FR-020.
- Decision: include. The orchestrator checks `boardWriteStore.isOpen` when the delayed trigger fires, before any match or session work. The route does not decide. A trigger skipped this way is not replayed; Sync to Bus remains available.
- Accepted limit (S1 review, 2026-12-24): a run already under way when the dialog opens is not stopped. It is listed in the spec under "Possible future enhancements".

**F3: Third copy of the board-read sequence**
- Category: duplication / depth
- Affected: `commands/cdi.rs`, `reread/mod.rs`, `board_write`
- Concern: first read and re-read each extract elements, build a read plan and run the read stage. Compare would do so a third time.
- Decision: include. One entry hides the sequence and returns the read buffer; all three use it. Moving the read stage out of `commands/cdi.rs` is out of scope.

**F4: Write failures are told apart by their text**
- Category: seam
- Affected: `MemoryPort`, `LivePort`, `sync::writer`
- Concern: `lcc-rs` returns a typed refusal, the port flattens it to text, and the writer searches that text for "1083". FR-016 depends on the difference.
- Decision: include. `write_memory` returns a typed failure. Only a permanent refusal moves on to the next field; a temporary one, or any other failure, ends the board. Save and Sync to Bus keep their current behaviour.

**F5: The feature departs from three ADR rules**
- Category: ADR
- Affected: ADR-0001, ADR-0015, ADR-0016
- Decision: the ADRs stay as they are, and this experimental feature is an exception to them. See "ADR exceptions" below. Settling them is required before the feature becomes public.

**F6: An unused command bypasses the one writer**
- Category: debt
- Affected: `write_config_value` in `commands/cdi.rs`, `writeConfigValue` in `api/config.ts`
- Decision: include. Delete both, the test mock, and any helper that is left without a caller.

**F7: Board names resolved in the backend**
- Category: duplication
- Affected: IPC contract
- Decision: include. Results and progress carry only `nodeKey`; the dialog resolves names with `resolveNodeName`.

**F8: Layouts saved by 0.4.2 or earlier can hold cut-off or garbled text**
- Category: correctness
- Concern: the path and address rule does not detect these, so an overwrite would send the damaged text.
- Decision: no code and no user documentation while the feature is experimental. Listed in the spec as something to settle before it becomes public.

**F9: Boards with action elements are always "partly captured"**
- Category: debt
- Affected: `layout/capture.rs`
- Concern: an action has no value, and the capture counts it as missing. This command would always skip such a board. No CDI in the test layouts has one.
- Decision: defer. Listed in the spec as something to settle before the feature becomes public.

**F10: Live status values are saved as if they were settings**
- Category: seam
- Affected: bundled profiles, `layout/capture.rs`, both `reread` modules, the configuration editor
- Concern: re-reading compares every field with the layout. A changed Track Voltage therefore becomes an unsaved change, in a field that F1 makes read-only. Found on 2026-12-24 when S4 was tried on an LT-50.
- Decision: include, as slice S5 in [slices.md](slices.md), before S2. The profile marks these fields as not part of the layout. They are shown live and are never saved or compared.
- Rejected: leaving out every read-only field (signal setup needs the saved Signal-LCC Link Address); saving the values without counting them as changes (old readings would look current).

### ADR exceptions

These hold only while the command is hidden and experimental. They are not precedents.

| ADR | Rule | What this feature does |
|---|---|---|
| ADR-0001 | The writer sends Pending Changes | Writes fields that have no Pending Change, through a second entry point in the same writer |
| ADR-0015 | A confirmed write updates the saved and captured layers together | Updates neither |
| ADR-0015 | Layout data is held only in `LayoutState` | `LastComparison` holds copies of layout values until it is used or replaced |
| ADR-0016 | The configuration read guard covers a read | The guard is also held while writing |

### Vertical Slices

**S1: See which boards can be compared**
- Type: HITL
- Intent: the hidden command opens a dialog that lists every layout board as ready, or skipped with the reason.
- Layers: menu, route, component, orchestrator, store, API, command, backend workflow
- Blocked by: None
- Includes: F2, F7
- Test: a backend workflow test covers each skip reason; frontend tests cover the start check, and that no sync session is built while the dialog is open.
- Acceptance: with `BOWTIES_ADVANCED=1`, an offline board, a placeholder and a board with different firmware are each skipped with the right reason, and the other boards are ready. Without the variable, the menu item does not exist. With unsaved changes, the command does not start.
- Architecture note: this slice fixes the seams the other two build on: the IPC shape, the store phases, and who holds back the sync session. The identity check uses the existing SNIP request. No configuration is read.

**S2: See what differs**
- Type: AFK
- Intent: each ready board is read, and its differences from the layout are listed.
- Layers: component, orchestrator, store, API, command, backend workflow, `bowties-core`, bundled profiles
- Blocked by: S1
- Includes: F1, F3
- Test: pure tests of the comparison and the equality rule; a workflow test showing that the layout revision, Pending Changes and files are unchanged.
- Acceptance: after two fields are changed in JMRI, exactly those two are listed, with both values. TCS status fields are never listed. The three TCS boards do not appear in the Add board picker. Progress is shown and Cancel works. The layout's file hashes are unchanged.

**S3: Overwrite the boards**
- Type: HITL
- Intent: one button sends the listed differences to the boards, shows the results and offers Compare again.
- Layers: component, orchestrator, store, API, command, backend workflow, `bowties-core`
- Blocked by: S2
- Includes: F4, F6
- Test: `write_board_fields` tests with `FakePort` (permanent refusal continues, any other failure ends the board); a workflow test for the same-layout check and one Update Complete per written board. Existing writer tests pass with their expectations unchanged.
- Acceptance: switching the boards from layout A to layout B and back leaves every compared field holding A's value, Compare again reports no differences, and the files of both layouts are unchanged.
- Architecture note: this slice widens the one configuration writer and changes the `MemoryPort` interface that Save and Sync to Bus also use. Review the typed failure and the `prepare_write` change before building on them.

### Deferred Improvements

No separate issues. F5, F8 and F9 are in the spec under [Possible future enhancements](spec.md#possible-future-enhancements), which `/feature-finish` proposes as one `kind/idea` issue.

### Architecture Decisions

No ADR is created or changed.
