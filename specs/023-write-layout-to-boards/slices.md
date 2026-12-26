# Slices: Write Layout to Boards

Branch: 023-write-layout-to-boards
Generated: 2026-12-24
Status: 6/6 slices complete

Slice IDs match the Architecture Assessment in [plan.md](plan.md), with three additions. S4 was split from the plan's S2 (finding F1) when the roadmap was reviewed. S5 (finding F10) was added after S4 was tried in the running app. S6 was added after S2 was tried in the running app. The roadmap lists the slices in build order: S1, S4, S5, S2, S6, S3. References to "slice 1", "slice 2" and "slice 3" in the other feature documents mean S1, S2 and S3; the TCS status field work they place in slice 2 is S4.

## Architecture

### Before

```mermaid
flowchart LR
    FirstRead[First read] --> SeqA[own read sequence]
    Reread[Re-read] --> SeqB[own read sequence]
    SeqA --> Stage[read_config_stage]
    SeqB --> Stage
    Stage --> Captured[LayoutState<br/>captured layer]
    Save[Save] --> Writer[sync::writer<br/>Pending Changes only]
    Sync[Sync to Bus] --> Writer
    Writer --> Port[MemoryPort<br/>failures as text]
    Port --> Bus[(Boards)]
    Unused[write_config_value<br/>no caller] --> Bus
    Restart[Board rediscovered] --> SyncOrch[syncSessionOrchestrator<br/>builds a session automatically]
```

### After

```mermaid
flowchart LR
    Menu[Tools item<br/>only with BOWTIES_ADVANCED=1] --> Orch[boardWriteOrchestrator]
    Orch --> Store[boardWriteStore<br/>phase and results]
    Store --> Dialog[BoardWriteDialog]
    Dialog -->|intent| Orch
    Orch --> IPC[commands/board_write]
    IPC --> Flow[board_write workflow]
    Layout[LayoutState] -->|read lock only| Flow
    Flow --> Read[one 'read this board' entry]
    FirstRead[First read] --> Read
    Reread[Re-read] --> Read
    Read -->|read buffer| Compare[board_compare<br/>pure]
    Compare --> Last[LastComparison<br/>in AppState]
    Last --> Fields[write_board_fields]
    subgraph Writer[sync::writer]
        Fields --> Step[shared conversion and write step]
        Pending[Pending Change entry points] --> Step
    end
    Save[Save] --> Pending
    Sync[Sync to Bus] --> Pending
    Step --> Port[MemoryPort<br/>typed failures] --> Bus[(Boards)]
    Store -->|isOpen| SyncOrch[syncSessionOrchestrator<br/>no automatic session while open]
```

### Patterns

- **Read-only access to the layout**: both halves of the command take only a read lock on `LayoutState`, so they cannot change the layout, its Pending Changes or its files.
- **Pure comparison**: `board_compare` holds every rule about which fields and values can be compared. It is tested without a bus.
- **One writer, two entry points**: `write_board_fields` shares the conversion and write step with the Pending Change entry points in `sync::writer`.
- **The backend keeps the comparison**: only differences that were shown can be written. The frontend never sends configuration values.
- **The owner holds back its own workflow**: `syncSessionOrchestrator` checks `boardWriteStore.isOpen` itself, before any session work. The route does not decide.

### Module Changes

| Module | Today | After |
|---|---|---|
| `bowties-core` `board_compare` | Does not exist | Finds writable fields, layout values and differences |
| `bowties-core` `field_codec` | Converts between bytes and values | Also decides whether a board already holds a value |
| `bowties-core` `sync::writer` | Writes Pending Changes; recognises a refusal by its text | Also writes field differences; uses typed failures |
| Backend `board_write` | Does not exist | Identity check, read, compare, write, Update Complete |
| `commands/board_write.rs` | Does not exist | IPC boundary |
| `commands/cdi.rs`, `reread/mod.rs` | Each runs its own board-read sequence | Share one "read this board" entry; `write_config_value` is deleted |
| `commands/sync_panel.rs` | Update Complete is part of `apply_write_effects` | Update Complete is a shared step; `LivePort` returns typed failures |
| `menu.rs`, `lib.rs` | Fixed Tools menu | Optional Tools item, set at launch |
| `profile/loader.rs` | Add board picker lists every bundled profile | Picker lists only profiles with a bundled CDI |
| Bundled TCS profiles | Do not exist | Mark live status fields read-only, and as not part of the layout |
| `bowties-core` layout capture and re-read comparison | Cover every field with a value | Leave out live status fields |
| `boardWriteOrchestrator` | Does not exist | Start check, runs, cancel |
| `boardWriteStore` | Does not exist | Phase and results; reset with the layout |
| `syncSessionOrchestrator` | Builds a session when boards are rediscovered | Builds none while the dialog is open |
| `BoardWriteDialog` | Does not exist | Renders and emits intent, on the shared Dialog shell |

### Behavior Summary

| Slice | User-visible change | Demoable? |
|---|---|---|
| S1: See which boards can be compared | A hidden command lists each layout board as ready, skipped or not read | Yes |
| S4: Protect the TCS live status fields | Status fields on three TCS boards are read-only in the editor | Yes |
| S5: Keep live status values out of the layout | Re-reading a board no longer leaves unsaved changes for its Status fields | Yes |
| S2: See what differs | Each ready board shows its differences from the layout | Yes |
| S6: Show every board's progress | While comparing, every board being read is listed with its own progress, as on first connect | Yes |
| S3: Overwrite the boards | One button makes the boards match the layout | Yes |

---

## Roadmap

| # | Slice title | Label | Blocked by | Status |
|---|---|---|---|---|
| S1 | See which boards can be compared | HITL | None | done |
| S4 | Protect the TCS live status fields | AFK | None | done |
| S5 | Keep live status values out of the layout | HITL | S4 | done |
| S2 | See what differs | AFK | S1 + S4 + S5 | done |
| S6 | Show every board's progress | AFK | S2 | done |
| S3 | Overwrite the boards | HITL | S6 | done |

### S1: See which boards can be compared [HITL]

**Intent**: The hidden command opens a dialog that lists every layout board as ready, skipped or not read, with a reason unless it is ready.
**Boundary**: Menu → Route → Component → Orchestrator → Store → API → Command → Backend workflow
**Blocked by**: None
**Status**: done
**Complexity**: large
**User stories**: US3, and US1 scenario 5
**Plan findings**: F2, F7

**Acceptance criteria**:
- [x] The Tools item exists only when `BOWTIES_ADVANCED` is exactly `1`. It is enabled only with a layout open and a connection.
- [x] With unsaved changes, the command does not start and asks the tester to save or discard them. It also does not start during another configuration read.
- [x] The dialog shows the layout name and lists every layout board by its usual name.
- [x] Placeholder, partly captured and offline boards are skipped, each with its own reason. So are boards whose manufacturer, model or version is different or unknown.
- [x] A board whose identity cannot be obtained is "not read", and the other boards still get results. A board unplugged after it was identified may still show as ready, because its identity is kept until Bowties disconnects; S2 reports it as not read.
- [x] If a board restarts while the dialog is open, no sync session is built, the Sync Panel stays closed and Pending Changes are kept. Sync to Bus still works after the dialog closes.
- [x] Closing or switching layouts leaves no old results behind.
- [x] Running the command and closing the dialog adds nothing to the Save toolbar, triggers no unsaved-changes prompt and leaves the layout files identical.

**Architecture note** *(HITL, new seam)*: Sets the IPC shape, the store phases and the rule that `syncSessionOrchestrator` itself holds back automatic sessions. S2 and S3 build on all three. No configuration is read in this slice.

**Decisions** *(reviewed with the product owner, 2026-12-24)*: The identity collected after connecting is used as it is, and `lcc-rs` is unchanged. The sync hold-back is the single check in F2. Both limits are listed in the spec under "Possible future enhancements".

**Tasks**:
- [x] S1-T1: Integration tests: a backend workflow test gives every layout board a result, and a dialog test shows those results to the tester
- [x] S1-T2: Backend `board_write`: classify each layout board as ready, skipped or not read, with only a read lock on `LayoutState`
- [x] S1-T3: Command `compare_layout_to_boards`: read guard, cancel, and failed results
- [x] S1-T4: Menu: optional Tools item, menu event and `canWriteLayoutToBoards`
- [x] S1-T5: API and store: phases, results, and reset with the layout
- [x] S1-T6: Orchestrator: start check, run, cancel, compare again and close
- [x] S1-T7: `syncSessionOrchestrator`: no automatic run starts while the dialog is open
- [x] S1-T8: `BoardWriteDialog`, and route wiring for the dialog and menu
- [x] S1-T9: Validate: Rust and frontend suites, type check, and `aiwiki/` updates

**Result** (2026-12-24): All suites pass (2382 frontend, 190 backend, 787 `bowties-core`, 465 `lcc-rs`) and the type check has 0 errors. Every dialog state was checked in a browser with sample data, including a 30-board list that scrolls with the buttons in view. There was no mockup to compare with.

**Bench check**: on 2026-12-24 the user confirmed that S1 works as expected in the running app.

### S4: Protect the TCS live status fields [AFK]

**Intent**: Track Voltage, Temperature and the other Status fields on the TCS LT-50, CS-105 and B-106 become read-only in the editor.
**Boundary**: Bundled profiles → `bowties-core` profile path resolver → Profile loader → existing editor and Add board picker
**Blocked by**: None
**Status**: done
**Complexity**: small
**Plan findings**: F1

This slice affects every user, not only those in advanced mode.

**Acceptance criteria**:
- [x] Every Status field on the three boards is read-only, both on a live board and in a layout opened offline.
- [x] Their other fields can still be edited.
- [x] The three boards do not appear in the Add board picker, and every board offered today still does.
- [x] A bundled profile that lacks a CDI by mistake fails a test.

**Decision** *(confirmed by the product owner, 2026-12-24)*: Having a profile and offering a board as a placeholder are separate decisions. Bundling a CDI is what offers the board, so the picker lists only profiles that have one. This replaces the rejection of that filter in ADR-0009.

**Limit**: Status fields are listed by name, from LT-50 2.4, CS-105 2.2.1 and B-106 1.0. A field that is new or renamed in other firmware stays editable until it is added to the profile.

**Tasks**:
- [x] S4-T1: Contract test: with each bundled TCS profile, every Status field in the board's tree is read-only and no other field is
- [x] S4-T2: Resolver: a field whose name contains `/` ("S/N", "DCC B/W (10 sec)") can be named by a profile
- [x] S4-T3: Profile loader: the picker lists only profiles with a bundled CDI, and the bundle test names the profiles that intentionally have none
- [x] S4-T4: Bundled profiles for the LT-50, CS-105 and B-106
- [x] S4-T5: Validate: Rust suites, ADR-0009 and `aiwiki/` updates

**Result** (2026-12-24): 191 backend and 791 `bowties-core` tests pass. The profiles name all 14 LT-50, 22 CS-105 and 10 B-106 Status fields, checked against the boards' real CDIs. No frontend code changed, so its suite was not run.

**Bench check**: on 2026-12-24 the user's LT-50 showed its Status fields as read-only, with their values, in the running app. Still to check: a layout opened offline, and the Add board picker.

### S5: Keep live status values out of the layout [HITL]

**Intent**: Values a board only reports, such as Track Voltage, are shown live but are no longer saved in the layout, so re-reading a board does not leave unsaved changes for them.
**Boundary**: Bundled profiles → `bowties-core` (profile, capture, re-read comparison) → Backend re-read, save and layout open → Store → Component
**Blocked by**: S4
**Status**: done
**Complexity**: large
**Plan findings**: F10

This slice affects every user, not only those in advanced mode. It covers every field in the Status segment of the LT-50, CS-105 and B-106, including Mfg. Date, S/N and Software Version.

**Acceptance criteria**:
- [x] Re-reading a board on which only Status values changed leaves nothing to save and shows no change markers.
- [x] After that re-read, the Status segment shows the values just read.
- [x] If a setting changed as well, only the setting is listed as a change.
- [x] Saving writes no Status values to the layout files.
- [x] In a layout opened offline, each Status field says that its value is live and is not saved in the layout.
- [x] A board with no saved Status values does not count as partly captured.
- [x] A layout that already holds Status values opens without unsaved changes and does not show the old values. They are removed the next time the layout is saved, including for boards that are offline.
- [x] A change in one segment shows a badge on that segment only, even when another segment starts at the same address.
- [x] Live values disappear when Bowties disconnects or the board stops responding.
- [x] Other read-only fields are saved and compared as before. Signal setup still works offline, because the Signal-LCC mast Link Address stays in the layout.

**Decision** *(product owner, 2026-12-24)*: "Read-only" and "not part of the layout" are separate facts, and the profile states each one. Leaving out every read-only field was rejected because signal setup needs the saved Link Address. Saving the values without counting them as changes was rejected because old readings would look current.

**Build first: the segment badge fix (done 2026-12-24).** It gets its own regression test and commit, and does not wait for the design review. `getSegmentPendingState` in `configSidebarPresenter.ts` finds a segment by its start address (`origin`) alone, but segments in different memory spaces can share one. On the LT-50, Macros and Status both start at 0, so Status shows the badge state of Macros. The CS-105 (WiFi Settings, Macros, Status) and B-106 (Status, Utilities) are affected too. Match on memory space and start address.

**Architecture note** *(HITL, changed seam)*: Adds a second kind of field mark to the profile, and one rule in `bowties-core` for which fields belong to the layout, used by capture, re-read, save and layout open. Review how the profile states the mark, and how fresh live values reach the editor without entering the saved or captured layers (ADR-0015).

**Decisions** *(reviewed with the product owner, 2026-12-24)*:
- **D1, the mark**: one `fieldAccess` entry states both facts (`readOnly`, `excludedFromLayout`) and may name a whole segment or group. Excluded without read-only, or a misspelled key, is a parse error. A device refusal (0x1083) never sets the exclusion.
- **D2, live values**: they are held by the board's `LiveNodeProxy` and joined to the layout tree only in `get_node_tree`. `LayoutState` never holds them, and `effective_config_tree` never returns them.
- **D3, the rule**: one projection module in `bowties-core` is the only source of layout values, for capture, comparison, dirty detection, save, open and offline display. S2 uses it too. Fields with no mark belong to the layout, so boards without a profile behave as before.
- **D4, not responding**: the proxy clears a board's live values when the board is marked as not responding.

**Expected**: connecting does not read saved boards, so Status fields stay empty after opening a layout until the board is re-read. If a board's marks cannot be known at save (no CDI or profile), its saved file is copied unchanged.

**Tasks**:
- [x] S5-T1: Integration tests: a Status-only re-read leaves nothing to save and serves the new values; a save writes no Status values
- [x] S5-T2: Profile mark in `bowties-core`, and one `Status` entry in each TCS profile
- [x] S5-T3: Projection module: values and missing fields from a tree, cleanup of a saved snapshot, and merge that skips excluded fields; capture uses it
- [x] S5-T4: `LayoutState` splits live values off on entry, and dirty detection and the re-read comparison use the projection
- [x] S5-T5: `LiveNodeProxy` holds live values; first read, re-read and `get_node_tree` use it
- [x] S5-T6: Save, layout open and offline display drop old Status values
- [x] S5-T7: `TreeLeafRow` says that the value is live and not saved, both offline and before a read
- [x] S5-T8: Check whether a Pending Change staged on a Status field before S4 can still be discarded
- [x] S5-T9: Refactor, then validate: Rust and frontend suites, type check, browser check of the field text, ADR-0015, ADR-0009, `aiwiki/`, glossary and backlog updates

**Result** (2026-12-24): All suites pass (2392 frontend, 202 backend, 803 `bowties-core`, 465 `lcc-rs`) and the type check has 0 errors. The field was checked in a browser with sample data: offline, connected but not read, and read. There was no mockup to compare with. The Tauri commands that call the tested functions have no automated tests of their own.

**S5-T8**: a change staged on a Status field before S4 can still be discarded with Revert on the field. Its planned value is no longer shown as if it were a reading.

**Bench check**: on 2026-12-24 the user tested this with their LT-50 in the running app and confirmed that it works. After a re-read, the only change listed was the edited User Description; no Status values were listed.

### S2: See what differs [AFK]

**Intent**: Each ready board is read, and its differences from the layout are listed.
**Boundary**: Component → Orchestrator → Store → API → Command → Backend workflow → `bowties-core`
**Blocked by**: S1 + S4 + S5
**Status**: done
**Complexity**: large
**User stories**: US1
**Plan findings**: F3

**Acceptance criteria**:
- [x] After two fields are changed in JMRI, exactly those two are listed, each with its board value and layout value.
- [x] If every compared board matches, the dialog says so.
- [x] A field with a waiting Pending Change is compared with its planned value.
- [x] Read-only fields, action fields and fields excluded from the layout are never listed. Both sides of the comparison use `LayoutValues` (S5).
- [x] Rounded decimals and text cut to fit are not listed when the board already holds what a write would store.
- [x] Fields with no usable saved value, including misaddressed values from older layouts, are counted as not comparable.
- [x] A board unplugged during reading is "not read", and the others still have results.
- [x] Progress is visible within 1 second, and Cancel stops the reading.
- [x] After a finished or cancelled comparison, the Save toolbar, close prompt, Pending Changes and file hashes are unchanged.
- [x] First read and Re-read Configuration behave as before, since they now share the board-read code.

**Adjusted when tasked** (2026-12-24):
- The backend keeps no comparison yet. `LastComparison` moves to S3, its only reader.
- Each difference also carries the field's type, so that the dialog can show event IDs in dotted form and empty text as "(empty)". Decimals are shown in full, because rounding could make two different values look the same.
- All boards are checked first and then the ready ones are read, so progress counts only the boards being read.
- An integer fits its field if it fits as a signed or an unsigned number of that size.

**Tasks**:
- [x] S2-T1: Integration tests: a workflow test lists exactly the changed fields and leaves the layout unchanged, and a dialog test shows them to the tester
- [x] S2-T2: `field_codec`: the rule for whether a board already holds a value
- [x] S2-T3: `board_compare`: writable fields, layout values, differences and the not-comparable count
- [x] S2-T4: One "read this board" entry, used by first read and re-read
- [x] S2-T5: `board_write` workflow and command: read the ready boards, compare, report progress, cancel, and "not read"
- [x] S2-T6: API, store and orchestrator: compared boards and progress
- [x] S2-T7: `BoardWriteDialog`: progress, difference counts, expandable differences, not-comparable counts, and the "everything matches" message
- [x] S2-T8: Refactor, then validate: Rust and frontend suites, type check, browser check of the dialog, `aiwiki/`, glossary and IPC contract updates

**Result** (2026-12-24): All suites pass (2427 frontend, 209 backend, 809 `bowties-core`, 465 `lcc-rs`) and the type check passes. The dialog was checked in a browser with sample data: progress, expanded differences, long text, an 80-row table that scrolls with the buttons in view, a narrow window, and "everything matches". There was no mockup to compare with. The adapter that reads a real board (`LiveBoards::read_board`) has no automated test of its own.

A board with fields that could not be compared says "No differences" instead of "Matches", so that the dialog never claims more than it checked.

**Bench check**: on 2026-12-24 the user tried this in the running app and confirmed that it works as expected.

### S6: Show every board's progress [AFK]

**Intent**: While comparing, the dialog lists every board being read with its own progress, using the same list as the dialog shown when a new layout is first connected.
**Boundary**: Component → Store → API → Command → Backend workflow
**Blocked by**: S2
**Status**: done
**Complexity**: small
**User stories**: US1

**Approved approach** (user, 2026-12-24): share the board list, not the whole first-connect dialog. That dialog also covers node discovery and building the event catalog, and is not on the shared Dialog shell. The comparison keeps its progress and results in one window.

**Acceptance criteria**:
- [x] Once the boards have been checked, every board to be read is listed as Waiting. Each then shows a percentage while it is read, and ends as ✓ or Failed.
- [x] A board that fails is marked Failed right away, while the others are still being read.
- [x] Skipped boards, and boards that did not answer the identity request, appear only in the results.
- [x] Cancel and the results work as before.
- [x] The first-connect dialog looks and behaves as before.

**Tasks**:
- [x] S6-T1: Integration test: the comparison dialog lists every board and its state as progress events arrive
- [x] S6-T2: Backend: progress says which boards will be read, how far the current one is, and how each one ended
- [x] S6-T3: API and store: per-board progress
- [x] S6-T4: Extract the list from `DiscoveryProgressModal` and use it in both dialogs
- [x] S6-T5: Validate: suites, type check, browser check of both dialogs, `aiwiki/` and IPC contract updates

**Result** (2026-12-24): All frontend (2430) and backend (209) tests pass, and the type check has 0 errors. `bowties-core` and `lcc-rs` were not changed. Both dialogs were checked in a browser with sample data: every board state, a long name, and a 25-board list that scrolls with Cancel in view. The first-connect list had no tests, so one was written before the list was extracted.

**Bench check**: on 2026-12-24 the user tried this in the running app and confirmed that it works correctly.

### S3: Overwrite the boards [HITL]

**Intent**: One button sends the listed differences to the boards, shows the results and offers Compare again.
**Boundary**: Component → Orchestrator → Store → API → Command → Backend workflow → `bowties-core`
**Blocked by**: S6
**Status**: done
**Complexity**: large
**User stories**: US2
**Plan findings**: F4, F6
**Moved here from S2**: the backend keeps the last comparison (`LastComparison`, research R10).
**Already in place from S2 and S6**: the `board-write-progress` event has a `writing` stage and reports each board's start, progress and end. `NodeProgressList` can show the writing progress. Each difference already holds its space, address, type and layout value, which is what a write needs.

**Acceptance criteria**:
- [x] The button names the action and the board count ("Overwrite 3 boards"). The dialog warns that current values will be lost, and nothing is written before the button is pressed.
- [x] Only the listed differences are written, and nothing is written if a different layout is now open.
- [x] Progress shows the current board and how far it has got. Results show written and failed counts, with failure messages.
- [x] A permanently refused field does not stop the board's other fields. Any other failure ends that board, and the run moves to the next.
- [x] Each board that accepted a write gets exactly one Update Complete, after its last write.
- [ ] Switching from layout A to B and back leaves every compared field holding A's value. Compare again shows no differences, and both layouts' files are unchanged.
- [ ] A written Pending Change stays waiting, and the next Sync to Bus clears it as already applied.
- [ ] Save and Sync to Bus behave as before, including their read-only marks and "Not written" messages.

**Architecture note** *(HITL, changed seam)*: Adds a second entry point to the single configuration writer, and changes `MemoryPort`, which Save and Sync to Bus also use, to return typed failures. Review the typed failure and the `prepare_write` change before the overwrite is built on them.

**Decisions** *(reviewed with the product owner, 2026-12-24)*:
- **D1, typed failures**: `write_memory` returns one of three outcomes defined by the writer: read-only, refused (any other permanent refusal) or other. `lcc-rs` says what an error code means. Failure messages do not change.
- **D2, delayed write replies**: `lcc-rs` misread the result when a board acknowledges a write first and answers later. It took the error code from the address bytes, and could count a late read reply as a successful write. Fixed in its own commit before this slice, because Save and Sync to Bus are affected too. The unused older write path in `lcc-rs` is deleted.
- **D3, one field definition**: the shared write step takes a resolved field (space, address, type, size, value). Save and Sync to Bus resolve theirs from the CDI, and the overwrite uses the definition it compared with. A Pending Change without a space or address fails with a message instead of being written to space 0, address 0.

A field that cannot be sent at all (board gone, value does not convert) is not a refusal, so it ends that board.

**Tasks**:
- [x] S3-T0: Delayed write replies in `lcc-rs` (D2), in its own commit
- [x] S3-T1: Integration tests: a workflow test writes exactly the listed differences and leaves the layout unchanged, and a dialog test overwrites and shows the results
- [x] S3-T2: `lcc-rs` classifies refusals; `MemoryPort` returns typed failures (D1)
- [x] S3-T3: Shared write step takes a resolved field; `FieldDifference` carries its size (D3)
- [x] S3-T4: `write_board_fields`: progress, permanent refusals continue, any other failure ends the board
- [x] S3-T5: `LastComparison` in `AppState`, the write workflow and `write_layout_to_boards`: same-layout check, read guard, one Update Complete for each written board through a shared step
- [x] S3-T6: Delete `write_config_value`, its frontend wrapper and what only they used
- [x] S3-T7: API, store and orchestrator: writing and written phases
- [x] S3-T8: `BoardWriteDialog`: warning, "Overwrite N boards", writing progress, results and Compare again
- [x] S3-T9: Refactor, then validate: all suites, type check, browser check of the dialog, `aiwiki/`, glossary, IPC contract, R6, R14 and data model updates

**Result** (2026-12-24): All suites pass (2424 frontend, 214 backend, 815 `bowties-core`, 471 `lcc-rs`) and the type check has 0 errors. The dialog was checked in a browser with sample data: the warning and button, writing progress, mixed results, and a 40-row table that scrolls with the warning and buttons in view. There was no mockup to compare with. The command itself, and the adapter that reaches the real boards, have no automated tests of their own.

Beyond the plan, the unused `send_update_complete` command and the frontend's unused value encoder were deleted together with `write_config_value`.

**Bench check** (2026-12-24, accepted by the user with some checks not run): layouts were switched on two Signal LCCs and a Tower LCC+Q. The trace shows one Update Complete for each written board, after its last write. Two findings:

- **Tower LCC+Q**: the board takes writes to its 16 Tx Link Addresses and 3 Syntax Messages without an error, but does not keep them. Its profile now marks them read-only, and they are still saved in the layout.
- **Signals without yellow**: after a factory reset the boards have new link addresses, but an older layout's Track Circuits hold copies of the old ones. The mast addresses are read-only, so the comparison said "Matches". Deferred, and listed in the [spec](spec.md#possible-future-enhancements) as required before release.

The boards were switched from Demo to New Signal Tests and back. The aspects were then correct, and after the profile change a comparison with Demo showed no differences. Re-reading the Tower brought its current Syntax Messages into the layout.

Not checked on real boards: that both layouts' files stay unchanged, that a written Pending Change is cleared by the next Sync to Bus, Save and Sync to Bus as before, and losing a board or the connection partway. The matching criteria stay unticked. Steps are in [quickstart.md](quickstart.md) under "Bench checks, slice 3".

<!-- Session: 2026-12-24 — Completed S1, S4 (S4 bench check partly done). Added S5. Next: S5 (HITL). -->
<!-- Session: 2026-12-24 — Completed S5 (bench check done). Next: S2 (AFK). -->
<!-- Session: 2026-12-24 — Between slices, two fixes found while checking S5, both confirmed by the user in the running app: fields are looked up by memory space and address, and empty text shows as "(empty)" in the re-read table. A Restore button for changes to unmanaged fields was considered and not added, to protect the mismatch Restore that facilities and channels use. Next: S2 (AFK). -->
<!-- Session: 2026-12-24 — Completed S2 (bench check done). Added and completed S6 (bench check done). Next: S3 (HITL). -->
<!-- Session: 2026-12-24 — Built S3; D2 committed separately (4ad138c). S3 accepted after a partial bench check. Next: /feature-finish. -->
