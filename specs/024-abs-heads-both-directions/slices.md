# Slices: Three-Pin Signal Types and Both Directions for Automatic Block Signals

Branch: 024-abs-heads-both-directions
Generated: 2026-12-25
Status: 10/10 slices complete

Source: [plan.md](plan.md) (Architecture Assessment), [spec.md](spec.md), [data-model.md](data-model.md), [contracts/tauri-ipc.md](contracts/tauri-ipc.md). Bench steps are in [quickstart.md](quickstart.md).

## Architecture

### Before

```mermaid
flowchart LR
    Steps[Editor steps<br/>one display, one direction] --> Store[Editor store<br/>red and green pins, hard-coded style]
    Store --> Check[Editor orchestrator<br/>preview and check]
    Check --> Chain[chain.rs<br/>identity by block]
    Chain --> Compiler[compiler.rs, emit.rs<br/>red/green mast recipe]
    Compiler --> Edits[Board edits]
    Profile[Signal LCC profile<br/>second appearance table] --> Check
    Board[Board tree] --> Reader[outputs.rs<br/>red/green pin reader]
    Reader --> Surfaces[Cards, pin maps, re-read results]
    Store --> Done[facilityOrchestrator<br/>hard-coded style]
    Done --> Record[Facility record and channels]
```

### After

```mermaid
flowchart LR
    Steps[Editor steps<br/>five types, both directions] --> Store[Editor store<br/>pins by lamp, header placement]
    Store --> Check[Editor orchestrator<br/>preview and check]
    Check --> Chain[chain.rs<br/>identity by run and block]
    Chain --> Compiler[compiler.rs, emit.rs<br/>mast recipe]
    LampSet[lamp_set.rs<br/>type to lamps, lit lamps, style] --> Compiler
    LampSet --> Reader[outputs.rs<br/>one layer-matched reader]
    LampSet -->|style and lamps in responses| Check
    Compiler --> Edits[Board edits]
    Layer[Record and board tree<br/>from the same layer] --> Reader
    Reader --> Facade[Layout facade<br/>lamp name from the owning facility's type]
    Facade --> Surfaces[Cards, pin maps, re-read results]
    Store --> Done[facilityOrchestrator<br/>saves the style core returns]
    Done --> Record[Facility record with type and run,<br/>channels with style]
```

### Patterns

- **One lamp table**: `lamp_set.rs` maps each signal type to its lamps, the lamps each aspect lights, and the channel style. The writer, reader, node-read list, field roles and preview all use it.
- **Lamps named by aspect**: code uses stop, approach and clear. "Red" or "Horizontal row" is display text, looked up from the type of the facility that owns the lamp.
- **Layer-matched reading**: one reader takes the layout and the signal, then gets both the record and the board tree from the effective layer. Callers never pair them.
- **The board owns pins**: pins are never saved in a facility or channel, and Bowties never picks one the modeler didn't choose.
- **Identity by run and block**: a signal is recognized by whether it runs with or against the block list, and by the block it protects. Saved IDs never change.

### Module Changes

| Module | Today | After |
|---|---|---|
| `signaling/lamp_set.rs` | Does not exist | Owns type to lamps, lit lamps and channel style |
| `signaling/compiler.rs`, `emit.rs` | Red/green recipe; one direction only | Take lit lamps from the lamp set; accept both directions |
| `signaling/outputs.rs`, `facility_check/mod.rs` | Red/green pin reader | One layer-matched reader for any lamp set |
| `signaling/chain.rs` | Matches saved signals by block | Matches by run and block; unique IDs and default names |
| `signaling/mod.rs`, `facts.rs`, `profile/types.rs` | Red/green fields; profile appearance map | Pins by lamp; the profile declares supported styles only |
| `layout/facilities.rs`, `channels.rs`, `manifest.rs` | No type or run; manifest 6 | `signalType`, `run`, optional `style` on `SetChannelBinding`; manifest 7 |
| `app/src-tauri` signaling, reread, facility_seed | Red/green payloads | Payloads by lamp; mapping only |
| `blockSignalsEditor.svelte.ts` | Red/green pins, hard-coded style | Pins by lamp, `placeHeader`, hidden pins kept during an edit |
| `channels.svelte.ts` | Rebinding compares the binding | Compares style as well |
| `facilityOrchestrator.ts` | Hard-codes the style | Saves the style core returns |
| `effectiveLayoutStore.svelte.ts` | Names a claimant's part | Also names its lamp, from the owning facility's type |
| `signalOutputLabels.ts` | Parses pin labels | Also gives the color position on a header |
| `PinGrid.svelte` | Pin map | Optional header buttons; Panel unchanged |
| Appearance, Wiring and Blocks steps | One display, two lamps, one direction | Five types with previews, lamps by set, both directions |
| `SignalHeadPreview.svelte`, `signalTypes.ts`, `headerPins.ts` | Do not exist | Preview, display names, header availability |

### Behavior Summary

| Slice | User-visible change | Demoable? |
|---|---|---|
| S1: Name lamps by aspect and keep one lamp table | Invariant preserved: two-LED facilities look, save and configure boards as before | No (REFACTOR) |
| S2: Build a three-LED searchlight facility | Create, wire, save and reopen a facility with red, yellow and green LEDs | Yes |
| S3: Wire a head by picking a header | One click on H1 to H4 places the whole head | Yes |
| S4: Offer color, position and color position lights | Choose any of five types, with a preview and the right lamp names | Yes |
| S5: Change a saved facility's signal type | Convert saved signals and keep their names, boards and matching pins | Yes |
| S6: Prove two facilities sharing blocks | Run the complete layout with Eastward, Westward and Panel facilities | Yes |
| S7: Recognize a signal by run and block | Block edits never merge two signals or swap their names or wiring | Yes |
| S8: Signal both directions in one facility | List blocks once and get a signal at each end of every block | Yes |

---

## Roadmap

| # | Slice title | Label | Blocked by | Status |
|---|---|---|---|---|
| S1 | Name lamps by aspect and keep one lamp table | REFACTOR | None | done |
| S2 | Build a three-LED searchlight facility | HITL (bench) | S1 | done |
| F1 | Keep Wiring up to date when a check starts early | BUGFIX | S2 | done |
| S3 | Wire a head by picking a header | AFK | S2 + F1 | done |
| S4 | Offer color, position and color position lights | AFK, then bench | S2 + S3 | done |
| S5 | Change a saved facility's signal type | AFK, then bench | S2 + S4 | done |
| F2 | Name every signal facility that uses a block | BUGFIX | S5 | done |
| S6 | Prove two facilities sharing blocks | HITL (bench) | F2 | done |
| S7 | Recognize a signal by run and block | HITL | S2 | done |
| S8 | Signal both directions in one facility | AFK, then bench | S7 | done |

F1 is a bug found while validating S2. It comes before S3 because both change what Wiring does.

S4 waits for S3 because the Story 1 bench and the user guide use headers.

### S1: Name lamps by aspect and keep one lamp table [REFACTOR]

**Intent**: Invariant preserved: two-LED facilities look, save and configure boards exactly as before.
**Boundary**: Component → Store → Orchestrator → API → Backend command → Core
**Blocked by**: None
**Status**: done (validated by the user in the app, 2026-12-26)
**Complexity**: large (wide rename, no new behavior)
**User stories**: groundwork for US1

**Acceptance criteria**:
- [x] A two-block, two-LED facility produces the same full list of board edits before and after
- [x] Wiring, the facility card, channels panel, node overview and re-read messages still say "Red" and "Green"
- [x] Existing layouts open with no unsaved changes

**Left to S2**: `SignalType`, the third lamp, the preview's `lampSet`, `outputHosts[].styles`, and taking the style from the type. Nothing in S1 would read them.

**Tasks**:
- [x] S1-T1: Invariant test: the full ordered edit list of a two-block, two-LED facility is pinned as literal paths and values, passes before the rename and is not edited by it
- [x] S1-T2: Core: add `signaling/lamp_set.rs` (`SignalLamp` stop/clear/unused, lamp order, lamps lit per aspect, channel style, `LampPins`); the recipe, emit, board reader, node-read list and field roles all read it
- [x] S1-T3: Core: `SignalWiring`, `SignalBindingSelection`, `SavedSignalWiring` carry `pins` by lamp; `signalBoardPins` becomes an ordered `{ lamp, pin }[]`
- [x] S1-T4: Core and profile: delete `signalAppearances` from the Signal LCC profile, with `SignalAppearanceMap`, `SignalDriver`, `SignalAppearanceSet` and `SignalAppearance`; the profile declares the supported style only
- [x] S1-T5: Backend: `signaling`, `reread` and `facility_seed` payloads follow; JSON tests pin the new shapes
- [x] S1-T6: Frontend: API types, editor store, orchestrator, facade and components use lamps by aspect; one `utils/signalTypes.ts` owns the names "Red" and "Green" in place of three copies
- [x] S1-T7: Docs: ADR-0013 extension (one lamp table, replaces the 2026-11-08 profile appearance map); `aiwiki/owners.md`, `seams.md`
- [x] S1-T8: Validate: complete test runner green, `npm run check` 0 errors, no old lamp field names or duplicate lamp-name tables left

### S2: Build a three-LED searchlight facility [HITL]

**Intent**: The modeler creates a facility with red, yellow and green LEDs, wires each lamp, saves and reopens it.
**Boundary**: Component → Store → Orchestrator → API → Backend command → Core
**Blocked by**: S1
**Status**: done (decisions approved and behavior validated by the user, 2026-12-26)
**Complexity**: large
**User stories**: US1

**Acceptance criteria**:
- [x] Appearance offers a searchlight with two or three LEDs, and a new facility starts with two
- [x] On a two-block bench, Stop, Approach and Clear each light only their own lamp
- [x] Done is blocked while a lamp has no pin, and Bowties never fills one by itself
- [x] Reopening the layout restores the type and all three pins, and the card's diagram and the channels panel are correct
- [x] Done on a new facility shows unsaved changes in the Save toolbar and the close prompt, and Discard removes it
- [x] The third lamp's pin shows as in use in the pin maps of other facilities and the Panel
- [x] Removing the facility frees all its pins, including the third lamp's
- [x] A layout from the previous release opens as two-LED with the same pins, and Done without a change leaves nothing to save
- [x] The signal type can't be changed on an existing facility yet. A facility exists from Done, not from Save
- [x] Wiring no longer shows the "Its saved setting was" message

**Architecture note** *(HITL, new pattern)*: Makes the lamp set the only source for writing, reading and channel style, and adds the layer-matched reader, so a wrong lamp set can't be paired with a board. Raises the manifest to version 7, the facilities document to 4.0 and the channels document to 3.0, because an older Bowties would read a three-pin facility as two-LED.

**Decisions** *(approved 2026-12-26)*:
- **D1**: One core reader takes the layout, facility and signal, and reads the effective layer only. The function that accepts a tree and a lamp set is private. Pin claimants use the same reader, and a mast outside Bowties has no lamp name.
- **D2**: `savedPin` and the "Its saved setting was" message (Spec 022 S8e) are removed. Nothing else used the saved layer's pins. The node overview and the configuration field still show the old value after a re-read.
- **D3**: The preview returns the lamp sets of all types. The editor looks up the chosen type, so it never shows one type with another type's lamps.
- **D4**: The editor store allows a type change only in create mode. The optional `style` on `SetChannelBinding`, and rebinding by style, stay in S5.
- **D5**: `channels.yaml` rises from 2.0 to 3.0, because ADR-0005 raises the affected document with the manifest. An edit must also raise the version of a document that already has one.
- **D6**: The binding kind `signalLccRgOutputs` becomes `signalLccOutputs`, because it names only the board and serves both lamp sets. Layouts with the old name still open, and the next write of `channels.yaml` uses the new one. The style `two-driver-rg-signal` keeps its name.

**From S1**:
- `LampSet::TwoLed` is named directly in `compiler.rs`, `outputs.rs`, `signaling/mod.rs` and `facility_check/mod.rs`. Each of these must take the set from the facility's signal type.
- `lamp_color` in `facility_check/mod.rs` puts "red" or "green" in the can't-check detail text. It needs a word for the Approach lamp.
- `SIGNAL_LAMPS` and `lampName` in `utils/signalTypes.ts` cover only two lamps. The editor and the Wiring step loop over the list, so the change stays in one place. Some fixed texts in `wiringText.ts` still say "a red and a green pin".

**Tasks**:
- [x] S2-T1: Core integration test: a two-block, three-LED facility compiles, saves, reopens and compiles again with the same type, pins and edits. Approach writes only the Approach pin
- [x] S2-T2: Core: `SignalType` on the facility settings and the three-lamp set. The compiler, emit stage, field roles, scope and preview check use the facility's type; field roles go by rule and position; issue texts name the right lamps
- [x] S2-T3: Core: the signal lamp reader (D1). The saved check, edit seed, card pins, node-read list and pin claimants use it; `savedPin` is removed (D2)
- [x] S2-T4: Core: manifest 7, facilities 4.0, channels 3.0 (D5). A version 6 layout opens as two-LED with no unsaved changes
- [x] S2-T5: Profile, core and backend: the Signal LCC declares `three-lamp-signal`, hosts list all their styles, preview returns `lampSets` (D3), and compose returns the `style`
- [x] S2-T6: Frontend: API types, lamp names by type, and the editor store and orchestrator use the chosen type's lamps; new channels take the style from compose; the type is fixed after create (D4)
- [x] S2-T6a: Rename the binding kind in core, backend, profile and frontend (D6). A layout saved with the old name opens with no unsaved changes and saves with the new name
- [x] S2-T7: Components: Appearance offers two or three LEDs, Wiring shows each lamp, the channels panel and warnings name the third lamp, and the saved-pin message is gone (D2)
- [x] S2-T8: UI integration test: create, wire, Done, reopen and remove a three-LED facility; the third pin is in use elsewhere and then free; Save toolbar and Discard behave
- [x] S2-T9: Docs: ADR-0013, ADR-0005, glossary (signal type, lamp), user guide, `aiwiki`, stale ADR-0015 invariant
- [x] S2-T10: Validate: complete test runner, `npm run check`, running-app check, two-block bench test

**Validation (2026-12-26)**: The complete test runner passes (Vitest 2,451, app backend 217, bowties-core 831, `lcc-rs` all) and `npm run check` reports 0 errors. The user validated the behavior in the running app and on the bench. Signal 10 stayed dark at Clear because of a fault the user confirmed on pin 1 (H1-G) of that Signal LCC; the monitor log showed the correct aspect commands, and the board held the correct pins. Pins are picked one at a time; picking by header is S3.

### F1: Keep Wiring up to date when a check starts early [BUGFIX]

**Intent**: Wiring always shows the signals of the current blocks, however quickly the modeler opens it after an edit.
**Boundary**: Orchestrator
**Blocked by**: S2
**Status**: done (Option A, approved by the user: checks depend on previews, in the orchestrator; validated by the user in the app, 2026-12-26). Until the new preview arrives, Wiring still shows the old signals.

**Acceptance criteria**:
- [x] Opening Wiring before a pending preview arrives still shows the new signals once it does, with the correct wired count and the step marked as needing work
- [x] The wiring check runs again against the new preview, and a check started against the old one is ignored
- [x] A late reply to an older preview or check is still ignored, including after Cancel, Done, or opening another facility
- [x] A regression test in `blockSignalsEditorOrchestrator.test.ts` covers the race, and fails without the fix

**Cause**: In `blockSignalsEditorOrchestrator.ts`, `refreshPreview` and `refreshCheck` both advance `requestGeneration`. `navigate('wiring')` calls `refreshCheck`, which runs when every signal in the *old* preview is wired. That makes the pending preview look out of date, so it is discarded. The bug predates S2.

**Effect**: Confirmed on 2026-12-26 with a throwaway test: a wired one-block facility gains a second block, and Wiring opens before the preview arrives. The editor then has 2 blocks but 1 signal, says 1 of 1 wired, and marks Wiring complete. Done stays disabled with no reason shown. Reopening Wiring doesn't help, but any edit that refreshes the preview does. Not yet reproduced in the running app.

**To reproduce in the app**: In `previewBlockSignals` (`app/src/lib/api/signaling.ts`), temporarily add `await new Promise((r) => setTimeout(r, 5000));` before the `return`. Edit a fully wired facility and let it load. Add a block, open Wiring within 5 seconds, and wait. Remove the line afterwards.

**Recommended direction**: Give previews and checks separate generations, and run the check again when a preview is accepted. `finish`, `cancel` and starting another facility must still make both out of date.

### S3: Wire a head by picking a header [AFK]

**Intent**: One click on H1 to H4 places all the lamps of a head.
**Boundary**: Component → Store → Utils
**Blocked by**: S2 + F1
**Status**: done (validated by the user in the app, 2026-12-26)
**Complexity**: medium
**User stories**: US1

**Acceptance criteria**:
- [x] Picking H1 fills the red, yellow and green lamps from that header and leaves its lunar pin free; for two LEDs it fills only red and green
- [x] The result is the same as placing each lamp by hand, and one lamp can then be moved without changing the others
- [x] Picking another header frees the pins the head no longer uses
- [x] An unavailable header says what holds its pins, and the reason can be reached by keyboard and read by a screen reader
- [x] A pin the header would not use never makes it unavailable
- [x] Lamps of one head with no pin share one message, and each conflict keeps its own
- [x] A short hint says that a pin places one lamp and a header places the whole head
- [x] Lamps still appear under "Head 1" with the full pin legend, and the Panel's pin map is unchanged

**Choices where the spec is silent**:
- Missing pins are one attention item per head, so they count as one to resolve.
- A blocked header's reason is the button's accessible description, shown as a tooltip on hover or keyboard focus. (Changed 2026-12-27 from lines under the pin map, which read as errors when several headers were taken.)
- Only a pin held by another signal, another facility or something outside Bowties blocks a header. Pins of the same signal never do, including contested and mixed ones.
- The header the head is already on shows as pressed, and picking it again changes nothing.
- A header without every pin the lamps need has no button.

**Tasks**:
- [x] S3-T1: Utils: `signalOutputLabels.ts` also gives the color position; new `headerPins.ts` gives each header's pins by lamp and words why a header is blocked
- [x] S3-T2: Store and orchestrator: `placeHeader` places every lamp with one check and refuses a pin of another signal
- [x] S3-T3: Store and wording: one missing-pins item per head
- [x] S3-T4: Components: `PinGrid` optional header buttons; Wiring places a head by header, with reason and hint (integration test through `WiringStep`)
- [x] S3-T5: Docs: glossary (head, header), `aiwiki/owners.md`
- [x] S3-T6: Validate: complete test runner, `npm run check`, running-app check

**Validation (2026-12-26)**: Vitest 2,481 passed and 1 timed out under full load (`RailroadPanel.integration.test.ts`, which passes 17/17 alone); `npm run check` reports 0 errors. No Rust changed, so the Rust tests were not run. The user then validated the behavior in the running app.

### S4: Offer color, position and color position lights [AFK]

**Intent**: The modeler chooses any of the five signal types and sees its preview and its own lamp names. Ends with the Story 1 bench.
**Boundary**: Component → Utils → Layout facade → Core
**Blocked by**: S2 + S3
**Status**: done (validated by the user, 2026-12-26)
**Complexity**: medium
**User stories**: US1

**Acceptance criteria**:
- [x] Appearance previews Stop, Approach and Clear for all five types
- [x] Position lights explain that the center lamp is wired to stay lit and uses no pin
- [x] The four three-pin types give identical board configuration for the same pins
- [x] A conflict with another facility uses that facility's lamp names in Wiring, in the signal and Panel pin maps, and in card warnings
- [x] The Story 1 bench passes: every type lights exactly the lamps listed for each aspect
- [x] The user guide describes the signal types and picking a header

**Drawing reference**: `specs/proposals/signaling-ux/signaling-facilities-storyboard.html`, the Appearance page and `headAppearance` drawing code. The storyboard isn't updated for this feature, so the spec wins where they differ. Use its colors, lamp positions, type descriptions and drawing labels.

**Choices where the spec is silent**:
- In sentences, color lamps read as "red lamp", position light lamps as "horizontal row", and color position light lamps as "red pair". Lists share the noun: "horizontal, diagonal and vertical rows".
- The center-lamp explanation appears on Appearance and on Wiring.
- Core already accepts all five types. The frontend words "Can't check" for a lamp from the part and lamp it receives, so core doesn't name colors.

**Tasks**:
- [x] S4-T1: UI integration test: choose a position light, see the three previews and the center-lamp explanation; in another facility, a conflict with it uses its row names
- [x] S4-T2: Utils: `signalTypes.ts` names lamps by type and lamp; missing-pin, duplicate, mixed-lamp and field-role wording take the type
- [x] S4-T3: Layout facade: a claimant's lamp and a card warning's lamp are named from the owning facility's type, in the signal and Panel pin maps and on cards
- [x] S4-T4: Core and utils: the "Can't check" lamp message names no color, and the card words it from the facility's type
- [x] S4-T5: Components: `SignalHeadPreview.svelte`; Appearance offers all five types with previews; Wiring shows type lamp names and the center-lamp explanation
- [x] S4-T6: Docs: user guide, `aiwiki/owners.md`, `seams.md`
- [x] S4-T7: Validate: complete test runner, `npm run check`, running-app check
- [x] S4-T8: Story 1 bench (user)

**Validation (2026-12-26)**: The complete test runner passes (4,040 tests, 0 failed) and `npm run check` reports 0 errors. An earlier run exited 1, and tests in `RailroadPanel.integration.test.ts` have timed out under full load while passing alone. The user then validated the slice.

### S5: Change a saved facility's signal type [AFK]

**Intent**: The modeler converts saved signals to another type without rebuilding them. Ends with the Story 2 bench.
**From S4**: The layout facade names a claimant's lamp from the *saved* type. While an edit has a new type that isn't saved, the edited facility's own claims must be named from the editor's type.
**Boundary**: Component → Store → Orchestrator → API → Backend command → Core
**Blocked by**: S2 + S4
**Status**: done (validated by the user, 2026-12-26)
**Complexity**: medium
**User stories**: US2

**Acceptance criteria**:
- [x] Changing two LEDs to three pins keeps names, blocks, boards, and the red and green pins, and Done waits for the Approach lamp
- [x] Changing three pins to two LEDs frees the Approach pins, and a Panel can then use them
- [x] Changing between three-pin types writes nothing to a board, and the new type is still saved
- [x] Switching type and back within one edit restores the earlier pins
- [x] A type change shows in the Save toolbar and the close prompt, and Discard restores the old type
- [x] After an outside change to a third-lamp pin, a re-read names the signal and lamp wherever red and green are reported: node overview, node list, channel row, field marker, facility card and Wiring
- [x] Changes made offline wait in Pending Changes, and the facility card shows which boards are waiting
- [x] The Story 2 bench passes, and the user guide describes changing the type

**From the pre-implementation check**:
- Core already writes 0 to unused appearance slots, so three to two pins frees the Approach pin, and the three-pin types compile to the same edits.
- The editor drops the pick of a lamp the new type lacks. It must keep it for this edit, and seating, the check and Done must ignore it.
- Saving rebinds a channel without its style (S2 D4 left `style` on `SetChannelBinding` to this slice).

**Tasks**:
- [x] S5-T1: UI integration test: edit a saved two-LED facility to three LEDs; red and green keep their pins, Done waits for yellow, the change is unsaved and Discard restores the type and channel style
- [x] S5-T2: Core: `SetChannelBinding` takes an optional `style`; without it the channel keeps its style
- [x] S5-T3: Store and orchestrator: rebinding compares and saves the style core returns, and undoing it restores the old style
- [x] S5-T4: Store and components: the type can change during an edit; hidden picks return when switching back and hold no pin meanwhile
- [x] S5-T5: Tests for re-read and card surfaces with the third lamp, three-pin to three-pin board writes, and waiting boards
- [x] S5-T6: Docs: user guide, ADR-0012 and ADR-0013 extensions, `aiwiki`
- [x] S5-T7: Validate: complete test runner, `npm run check`, running-app check
- [x] S5-T8: Story 2 bench (user)

**Validation (2026-12-26)**: The complete test runner had 4,047 passes and 2 failures, both 5-second timeouts in `RailroadPanel.integration.test.ts`, which passes 18/18 alone. `npm run check` reports 0 errors. The user then validated the slice.

### F2: Name every signal facility that uses a block [BUGFIX]

**Intent**: The Panel's Blocks step names all the signal facilities that use a block.
**Boundary**: Component → Layout facade
**Blocked by**: S5
**Status**: done (Option A, approved by the user; validated by the user, 2026-12-26)

**Acceptance criteria**:
- [x] A block in two signal facilities names both, in the block list and under the blocks on the panel
- [x] A facility is named once, and only for blocks it lists. Panels are not named
- [x] "Used by" in the channels panel is unchanged

**Cause**: `detectedBlocks` in `effectiveLayoutStore.svelte.ts` keeps the first signal facility per block, with its own scan separate from the one behind "Used by". The bug predates this spec (Spec 021). The user confirmed it in the running app on 2026-12-26.

**Tasks**:
- [x] F2-T1: Facade and Panel components: one block-use derivation feeds "Used by" and the block list, which lists every signal facility
- [x] F2-T2: Docs and validate: `aiwiki`, tests, `npm run check`

**Validation (2026-12-26)**: Vitest had 2,523 passes and 2 failures, both 5-second timeouts in `RailroadPanel.integration.test.ts`, which passes 18/18 alone. `npm run check` reports 0 errors. No Rust changed.

### S6: Prove two facilities sharing blocks [HITL]

**Intent**: The modeler runs the complete four-block layout with Eastward, Westward and Panel facilities.
**Boundary**: Tests across Core → Backend → Orchestrator, plus the bench; no production change expected
**Blocked by**: F2
**Status**: done (validated by the user, 2026-12-26)

**Decided 2026-12-26**: F2 fixes the Panel block list first. Default names unique across the layout are built in S7. The H1-G fault was the LED simulator board, since replaced.

**Acceptance criteria**:
- [x] Eight header picks wire all eight signals, and the saved layout uses 28 pins with four free and no conflicts
- [x] All five rows of the bench table match for the eight signals, and only the occupied block's LED is lit
- [x] With two blocks occupied, each facility's signals follow only their own direction
- [x] Editing or removing one signal facility leaves the other, the Panel, the blocks and the detectors working
- [x] The same independence holds when two facilities share only some blocks
- [x] The user guide describes the two-facility setup

**Architecture note** *(HITL, bench evidence)*: Tests the finding that nothing claims a block exclusively. If production code must change, stop and use `architecture-first-fix` instead of patching it here.

**Tasks**:
- [x] S6-T1: Backend integration test: two facilities, eastward and westward, on the same four blocks plus a Panel. Eight header picks use 28 pins with no conflicts, and each signal's Logic follows only its own direction
- [x] S6-T2: Backend: editing or removing one facility leaves the other's and the Panel's board values unchanged, with full and partial block overlap
- [x] S6-T3: Orchestrator: removing one facility leaves the other facility, the Panel, the blocks and the detector channels
- [x] S6-T4: Docs: user guide two-facility setup and the shared-board Logic correction; quickstart Panel LEDs on lunar pins
- [x] S6-T5: Validate: complete test runner, `npm run check`
- [x] S6-T6: Story 3 bench (user)

**Automated checks (2026-12-26)**: The complete test runner passes (Vitest 2,526, bowties-core 832, app backend 219, `lcc-rs` 477) and `npm run check` reports 0 errors. An earlier run in the same state had one Vitest failure that was not captured. The two-facility tests needed no production change. The user then validated the slice, including the bench.

### S7: Recognize a signal by run and block [HITL]

**Intent**: Block edits never merge two signals or swap their names or wiring.
**Boundary**: Core → Backend command → API → Orchestrator → Component
**Blocked by**: S2
**Status**: done (decisions approved 2026-12-26; validated by the user, 2026-12-27)
**Complexity**: large
**User stories**: groundwork for US4

**Acceptance criteria**:
- [x] Join two blocks, reorder, save, then separate them: Wiring shows two distinct signals, and the saved one keeps its name, board and pins
- [x] After a reorder, join, separate, add or remove, each remaining signal keeps its own name, board and pins on the card, in the channels panel and in Wiring
- [x] A new signal whose default name is taken anywhere in the layout, including by another facility, gets a number, such as "B1 East 2"; saved and typed names don't change
- [x] Changing between eastward and westward changes only the drawing
- [x] Facilities saved before this slice open with the same signals and no unsaved changes

**Architecture note** *(HITL, seam change)*: Changes signal identity from block alone to run plus block, and replaces that rule in the Automatic Block Signals entry of `aiwiki/seams.md`. Names, wiring, channels, masts and Logic are all keyed by this ID. `run` shares layout version 7 with S2; if S2 has already been released, raise the versions again.

**Decisions** *(approved 2026-12-26)*:
- **D1**: When saved signals are joined, the one at the joined block's entrance survives: take the group's blocks in the run's travel order and use the first with an unclaimed saved signal of that run.
- **D2**: Core takes the layout's facts (saved signals, their boards, block names, names in use) as a separate typed input, gathered by one function. `savedSignals` and `signalBoards` leave the request. Preview, compose and the saved check pass it, so preview and compose can't disagree on names.
- **D3**: A saved signal whose entrance block was removed from a joined group stays with the rest of that group. This is a second matching pass, over the saved record's joined blocks, after all protected-block matches.
- **D4**: Turned-off boundaries on the track diagram say only "off". The frontend no longer predicts default names.
- **D5**: A default name is taken if any saved signal or signal channel in the layout has it, or a typed or default name in this request does.

**Tasks**:
- [x] S7-T1: Core integration test: join, reorder, save and separate two blocks leaves two signals with distinct IDs; the saved one keeps its name and pins
- [x] S7-T2: Core: `run` on saved identity and `SignalRecord` (missing reads `withList`, always written); match by run and block (D1, D3); new IDs from the run, numbered when taken
- [x] S7-T3: Core and backend: layout facts input (D2) and layout-wide unique default names (D5)
- [x] S7-T4: Frontend: `run` reaches the saved record through Done; ghost labels say "off" (D4)
- [x] S7-T5: Docs: ADR-0012 extension, glossary (run), `aiwiki/seams.md`, `owners.md`, data-model and contracts
- [x] S7-T6: Validate: complete test runner, `npm run check`, running-app check

**Automated checks (2026-12-26)**: The complete test runner passes (exit 0; Vitest 2,531, app backend 223, bowties-core and `lcc-rs` all) and `npm run check` reports 0 errors. The user then validated the slice in the running app (2026-12-27).

### S8: Signal both directions in one facility [AFK]

**Intent**: The modeler lists blocks once and gets a signal at each end of every block. Ends with the Story 4 bench.
**Boundary**: Component → Store → Core
**Blocked by**: S7
**Status**: done (validated by the user, 2026-12-27)
**Complexity**: medium
**User stories**: US4
**From S7**: Core already matches saved signals by run and block, numbers colliding IDs and default names across both runs, and saves `run` through Done. What remains for both directions is the three blocks in research section 9, the editor choice, and the bench.

**Acceptance criteria**:
- [x] Blocks offers One direction (the default) or Both directions, and says that opposing movements are not coordinated
- [x] B1 to B4 gives eight signals, shown in the editor and on the card, with the correct aspect in all 16 occupancy combinations
- [x] Adding the second direction to a saved facility leaves its signals unchanged, and only the new ones need wiring
- [x] Returning to One direction removes only the signals that run against the block list and frees their pins
- [x] No block edit gives a signal the name, board or pins of one for the other direction
- [x] Changing between eastward and westward changes only the drawing, with both directions shown
- [x] Adding or removing a direction shows in the Save toolbar and the close prompt, and Discard restores it
- [x] Removing the facility resets its masts and Logic and frees all its pins
- [x] The Story 4 bench passes, and the user guide describes both directions

**Tasks**:
- [x] S8-T1: Core integration test: B1 to B4 with both directions compiles eight signals, each following the next signal in its own direction, correct in all 16 occupancy combinations; the direction scope check is removed
- [x] S8-T2: Core: on a saved facility, adding the second direction leaves the existing signals' board settings unchanged, returning to one direction removes only the against-list signals, and eastward or westward writes the same board settings
- [x] S8-T3: Store and components: Both directions can be chosen on Blocks, which says opposing movements are not coordinated; the `movements` out-of-scope entry and its issue code are removed
- [x] S8-T4: UI integration test: add the second direction to a saved facility (only new signals need wiring, unsaved, Discard restores), return to one direction (pins free), and remove the facility
- [x] S8-T5: Docs: user guide, `product/user-experience/bowties-model.md`, ADR-0013 or ADR-0012 note, `aiwiki`
- [x] S8-T6: Validate: complete test runner, `npm run check`, running-app check
- [x] S8-T7: Story 4 bench (user)

**Automated checks (2026-12-27)**: The complete test runner passes (exit 0; Vitest 2,534, bowties-core 848, app backend 225, `lcc-rs` 477) and `npm run check` reports 0 errors. Core needed only the removal of the direction scope check. A fix was needed in the editor store: after switching to one direction and moving a pin, switching back could give two signals the same pin. The user then validated the slice, including the Story 4 bench (2026-12-27).

<!-- Session: 2026-12-25 — Completed S1, validated by the user 2026-12-26. Next: S2 (HITL: present the architecture and decisions before tasking). -->

<!-- Session: 2026-12-26 — Completed S2, validated by the user, and committed. Next: F1 (run it with /bugfix), then S3 (AFK). -->

<!-- Session: 2026-12-26 — Completed F1 and S3, validated by the user. Next: S4 (AFK, then bench). -->

<!-- Session: 2026-12-26 — Completed S4, validated by the user, and committed. Next: S5 (AFK, then bench). -->

<!-- Session: 2026-12-26 — Completed S5, validated by the user, and committed. Next: S6 (HITL, bench). -->

<!-- Session: 2026-12-26 — Completed F2 and S6, validated by the user, and committed. Next: S7 (HITL). -->

<!-- Session: 2026-12-27 — Completed S7, validated by the user, and committed. Next: S8 (AFK, then bench). -->

<!-- Session: 2026-12-27 — Completed S8, validated by the user, and committed. All slices are done. -->
