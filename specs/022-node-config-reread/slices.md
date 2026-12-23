# Slices: Re-Read Node Configuration

Branch: 022-node-config-reread
Generated: 2026-12-13
Status: 12/15 slices complete

Slice IDs match the Architecture Assessment in [plan.md](plan.md). The roadmap lists them in build order: S3 comes before S2, so the captured layer contract and the meaning of `capturedAt` are settled before the read stage is split.

## Architecture

### Before

```mermaid
flowchart LR
    Sidebar[NodeEntry row<br/>click toggles expansion] --> Route[Config route<br/>SegmentView only]
    FirstRead[First-read acquisition] --> ReadAll[read_all_config_values<br/>reads + mutates proxy/state]
    ReadAll --> Captured[LayoutState captured layer<br/>mixed contract:<br/>config_tree_mut falls through to saved]
    Captured --> Effective[effective_config_tree<br/>captured over saved + Pending Changes]
    Save[Save] -->|capturedAt = save time<br/>from proxy data| Disk[(nodes/key.yaml)]
    Editors[ABS / Panel editor startEdit<br/>record to compile input<br/>frontend only] --> Compose[compose_from_layout<br/>proposal workflow]
    Catalog[Bowtie catalog] --> Overlay[private Pending Change overlay]
```

### After

```mermaid
flowchart LR
    Entry[Overview button] --> Elig[rereadEligibility util]
    Elig --> Orch[nodeRereadOrchestrator<br/>one at a time, cancel]
    Orch --> Store[nodeRereadStore<br/>session state]
    Orch --> IPC[reread_node_config]
    IPC --> Guard[single-flight config-read guard]
    Guard --> ReadStage[read stage<br/>no state change]
    ReadStage --> Reconcile[reconcile_reread<br/>pure, core]
    Expect[managed_field_expectations<br/>style contracts + compile_saved_facility] --> Reconcile
    Usage[event usage over effective trees] --> Reconcile
    Usage --> Catalog[Bowtie catalog]
    Reconcile -->|changes| Captured[captured layer<br/>actual, unsaved]
    Reconcile -->|no changes| NodeFile[single-node journaled write<br/>capturedAt]
    Captured --> Effective[effective_config_tree]
    Effective --> Mismatch[derive_mismatches<br/>derived, never stored]
    Expect --> Mismatch
    Mismatch --> Facade[effectiveLayoutStore.mismatchesFor*]
    Facade --> Views[NodeOverview / NodeEntry marker /<br/>FacilityCard / ChannelRow]
    Views --> Resolve[mismatchResolutionOrchestrator<br/>Restore = config drafts]
    Save[Save] -->|commit captured,<br/>capturedAt = read time| Disk[(nodes/key.yaml)]
    Discard[Discard] -->|drop captured| Captured
```

### Patterns

- **Captured layer contract**: a node's values form a two-by-two grid of actual or planned, saved or unsaved. The captured layer is the "actual, unsaved" cell. A confirmed write updates saved and captured together, Save commits captured, and Discard drops it. There is no new layer.
- **Read stage and commit stage**: the read collects the whole tree with no side effects. Nothing is applied unless every element read succeeded.
- **Pure reconciler**: `reconcile_reread` takes the previous snapshot, the fresh leaves, the expectations, the waiting Pending Changes and the event usage. It returns the classified changes, the Pending Change dispositions and the bowtie effects. It is table-tested.
- **Derived mismatches (ADR-0004)**: expectations are compared with `effective_config_tree` on demand. Nothing is stored. Views read them only through the `$lib/layout` facade.
- **One compile owner per saved facility**: `compile_saved_facility` maps a facility record and its bindings to the values it produces. The editors and the expectations both use it.
- **One eligibility rule**: a pure util with reason codes drives the overview button's enabled state and tooltip.

### UI conventions (all slices)

Spec 022 has no mockups, so every UI slice and every worker brief carries this visual contract:
- Buttons use the shared Fluent `Button` (`app/src/lib/components/Dialog/Button.svelte`), never a bare `<button>`. The main action on a view uses `appearance="primary"`; Cancel, Retry and dismiss actions use `secondary`; inline link-like actions use `subtle`.
- Colours, type and spacing come from the Fluent tokens (`Dialog/tokens.css`, loaded app-wide), not hard-coded values, where a token exists.
- The running-app check for a UI slice confirms that every interactive control looks interactive: fill or border, hover state, disabled state.

### Module Changes

| Module | Today | After |
|---|---|---|
| `LayoutState` captured layer | Mixed contract; `config_tree_mut` falls through to saved | Actual, unsaved values; commit on Save, drop on Discard |
| Save snapshot building (`layout_capture.rs`) | Built from proxy data; `capturedAt` = save time | Built from LayoutState, captured over saved; `capturedAt` = read time |
| `read_all_config_values` | Reads and mutates in one pass; unannotated trees | Read stage + commit stage; one annotated tree build |
| `AppState` config read | Shared cancel flag | Single-flight guard |
| `bowties-core` `reread/` | — | Pure `reconcile_reread` |
| `managed_fields` (core) | — | Expectations, `derive_mismatches`, managed-field summary |
| `compile_saved_facility` (core) | Mapping exists only in the frontend editors | Core owner; editors' `startEdit` uses it |
| Event usage helper (core) | Catalog's private overlay | Shared helper over effective trees |
| Single-node journaled write | — | Writes `capturedAt` for a re-read with no changes |
| `nodeRereadOrchestrator` / `mismatchResolutionOrchestrator` | — | Start and cancel, one at a time / Restore and change-the-setup |
| `nodeReread`, `mismatches`, `configWriteActivity` stores | — | Session state, derived cache, write activity |
| `effectiveLayoutStore` / `effectiveNodeStore` | — | `mismatchesFor*`, `hasUnsavedEditsForNode`, `capturedChanges` bucket |
| `configSidebarStore` / `NodeEntry` | Row click toggles expansion | Row click selects (expands, never collapses); chevron toggles |
| Config route | Always SegmentView | NodeOverview when a node is selected with no segment |

### Behavior Summary

| Slice | User-visible change | Demoable? |
|---|---|---|
| S1: Select a node and see its overview | Row click selects without collapsing; overview shows identity and last-read time | Yes |
| S3: Captured layer contract | Invariant preserved: Save, Discard, Sync behave as before; `capturedAt` is the read time | No (REFACTOR) |
| S2: Re-read an unchanged node, with cancel and failure | Re-read button, row progress, "No changes", cancel/failure with Retry | Yes |
| S4: Accept outside changes | Outside changes listed and taken in as unsaved; Save keeps, Discard restores | Yes |
| S5: Re-read guards and tidier results | Re-read and Sync Apply never overlap; unsaved edits block; cancel is silent; no Retry or value count | Yes |
| S6: Channel mismatches | "Doesn't match the board" on overview, row, ChannelRow; survives reopen | Yes |
| S7: Resolve channel mismatches and document the rule | Restore, unbind, leave; user docs | Yes |
| S8: Facility mismatches | Drifted facility fields shown on FacilityCard; Restore or Edit facility | Yes |
| S8b: Editors survive a pin clash | A board with a pin clash keeps its pin map in both editors; boards use their display names | Yes |
| S8c: The editor shows the card's warnings | Every facility warning on the card also shows in its editor; Done says which board values it puts back | Yes |
| S9: CDI change | Firmware change reported; added/removed fields; conflicts | Yes |
| S10: Catalog reads event usage from effective trees | Invariant preserved: catalog identical | No (REFACTOR) |
| S11: Bowtie effects and orphan names | Summary reports bowtie effects; orphaned names removed with the re-read | Yes |

---

## Roadmap

| # | Slice title | Label | Blocked by | Status |
|---|---|---|---|---|
| S1 | Select a node and see its overview | AFK | None | done |
| S3 | Captured layer contract | REFACTOR | None | done |
| S2 | Re-read an unchanged node, with cancel and failure | HITL | S1, S3 | done |
| S4 | Accept outside changes | AFK | S2, S3 | done |
| S5 | Re-read guards and tidier results | AFK | S4 | done |
| S6 | Channel mismatches | HITL | S4 | done |
| S7 | Resolve channel mismatches and document the rule | AFK | S6 | done |
| S8 | Facility mismatches | HITL | S6 | done |
| S8b | Editors survive a pin clash | AFK | S8 | done |
| S8c | The editor shows the card's warnings | HITL | S8b | done |
| S8d | One pin map presentation | HITL | S8c | done |
| S8e | Signal lamps follow the board | HITL | S8d | done |
| S9 | CDI change | AFK | S4, S6 | sketched |
| S10 | Catalog reads event usage from the effective trees | REFACTOR | None | sketched |
| S11 | Bowtie effects and orphan names | AFK | S4, S10 | sketched |

### S1: Select a node and see its overview [AFK]

**Intent**: Clicking a node row selects it without collapsing it, and the editor area shows that node's overview.
**Boundary**: Route → Component → Store (+ Orchestrator writers for the saved-snapshot store)
**Blocked by**: None
**Status**: done
**Complexity**: M · **User stories**: US5, FR-029 (identity part), FR-030

**Acceptance criteria**:
- [x] Clicking an expanded node row selects it and it stays expanded.
- [x] Clicking a collapsed node row selects it and expands it.
- [x] Clicking the chevron toggles expansion. Left and Right arrows collapse and expand, and double-click toggles (net change relative to the state before the gesture).
- [x] With a node selected and no segment selected, the editor area shows the node overview: name, manufacturer, model, hardware and software versions, Node ID, and the saved "last read" time (`capturedAt`).
- [x] Selecting a segment still shows the element cards exactly as before.

**Re-cut notes (2026-12-13)**:
- The live configuration screen is `app/src/routes/+page.svelte`. Nothing navigates to `routes/config/+page.svelte`, so the plan's route target is corrected. The overview goes in the root route's selection-aware else-chain, beside the unread-node CTA and the placeholder pane. The unread-node CTA keeps precedence for unread nodes.
- **D1 (approved: B)**: the saved "last read" time comes from a new `layoutNodeSnapshotsStore` (a registered `LayoutScopedParticipant`), read through `effectiveNodeStore.savedReadAt(key)` in `$lib/layout`. It is filled only with whole copies the backend returned: the open workflow (`offlineLayoutOrchestrator`) and the save workflow (`saveLayoutOrchestrator`). It replaces the route-local `currentLayoutSnapshots` and its `afterReset` clears. `resetForNewLayout` clears it, and `resetForFreshLiveSession` keeps it, because disconnect rehydrates from it. It holds only the saved time; until Save, an unsaved re-read time belongs to the re-read summary (S2/S4). S2's IPC result should return the persisted `capturedAt` so the store is replaced from a backend value.
- The managed-fields list (the rest of FR-029) lands with S6/S8.

**Tasks**:
- [x] T1 Integration test (route): with a layout open, clicking an expanded node row keeps it expanded and the editor area shows NodeOverview with identity and the saved "last read" time. Selecting a segment shows SegmentView. (`app/src/routes/page.route.test.ts`)
- [x] T2 Store: `configSidebarStore.selectNode(nodeId)` selects, expands if collapsed, never collapses, and clears segment and card deck. `toggleNodeExpanded` changes expansion only. Add `setNodeExpanded(nodeId, expanded)` for the arrow keys. (`app/src/lib/stores/configSidebar.ts` + test)
- [x] T3 Component: the `NodeEntry` row emits `select` on click. A separate chevron control emits `toggle`. ArrowLeft/ArrowRight emit collapse/expand, and double-click toggles relative to the state before the gesture. `ConfigSidebar` wires them to the store and loads segments on first expansion. (`NodeEntry.svelte`, `ConfigSidebar.svelte` + tests)
- [x] T4 Store + facade: new `layoutNodeSnapshotsStore` (whole-copy replace, per-key lookup, lifecycle participant) registered in `layoutScopedParticipants`, plus `effectiveNodeStore.savedReadAt(key)`. (`app/src/lib/stores/layoutNodeSnapshots.svelte.ts`, `layoutLifecycleOrchestrator.ts`, `effectiveNodeStore.svelte.ts` + tests)
- [x] T5 Orchestrators + route: the open and save workflows write the store. The route drops `currentLayoutSnapshots`, and `hasSnapshots` / rehydrate read the store. (`offlineLayoutOrchestrator.ts`, `saveLayoutOrchestrator.ts`, `+page.svelte` + tests)
- [x] T6 Component + route: `NodeOverview` renders identity through the `$lib/layout` facade (name, manufacturer, model, HW/SW version, Node ID) and "last read" from `savedReadAt` ("Not saved in this layout" when null). The root route shows it when a node is selected with no segment. (`app/src/lib/components/NodeOverview/NodeOverview.svelte` + test, `+page.svelte`)
- [x] T7 Validation: frontend Vitest suite (PowerShell), `svelte-check`, the changed-file set matches the slice, and a visual check in the running app.
  - [x] Full frontend Vitest: 157 files and 1949 tests passed (2026-12-13).
  - [x] `svelte-check`: 112 errors, all already present. None fall on lines this slice added or in its new files.
  - [x] The changed-file set matches the slice: the stores, sidebar components, facade, open/save/lifecycle orchestrators, NodeOverview, the root route and their tests, plus one test fixture line in `placeholderLifecycle.integration.test.ts`.
  - [x] Visual check in the running app: the user confirmed it on 2026-12-13. The agent session cannot drive the Tauri window. There is no approved mockup; the reference is the prose in proposal.md "Node overview in the editor area" (identity and last-read part only). Check row select and expand, the chevron, arrows, double-click, and the overview layout and styling beside the editor pane.

**Implementation notes (S1)**:
- Sidebar intents: `select` (row click, Enter or Space), `toggle` (chevron button), `collapse`/`expand` (ArrowLeft/Right) and `setExpanded` (double-click relative to the state before the gesture). `ConfigSidebar` shares `ensureSegmentsLoaded` and `toSegmentInfos`.
- Saved node snapshots now live in `layoutNodeSnapshotsStore`. The route's `currentLayoutSnapshots`, its three open writes, its save write and its two `afterReset` clears are gone. `openOfflineLayoutWithReplay` covers all three open paths.
- For S2: the re-read IPC result should return the persisted `capturedAt`, or the node snapshot, so this store can be replaced from a backend value (D1 follow-up).

### S3: Captured layer contract [REFACTOR]

**Intent**: Invariant preserved: Save, Discard and Sync behave exactly as before. The captured layer now means "values actually on the node, not yet saved", and `capturedAt` records when the node was read.
**Boundary**: Backend domain → Backend command → Store (Dirty Aggregation)
**Blocked by**: None
**Status**: done
**Complexity**: M · **User stories**: FR-030 (read time), R5, R6 groundwork

**Acceptance criteria** *(amended 2026-12-13 by D3: the frontend bucket moves to S4)*:
- [x] Save, Discard, Sync Apply and offline Pending Change save behave exactly as before. The existing suites are green.
- [x] A confirmed write to a node never marks the layout unsaved: `has_unsaved_capture` stays false, with or without a captured tree.
- [x] Opening a saved layout and connecting to its nodes creates no unsaved changes. A first read into a node with no saved tree leaves `has_unsaved_capture` false.
- [x] `has_unsaved_capture` is false after Save. `LayoutState::discard_unsaved_captures` drops only unsaved captured trees and their read time, so those nodes fall back to the saved values.
- [x] After Save, `capturedAt` in `nodes/<key>.yaml` is the time the node was read, not the time of the Save. A node not read this session keeps its previous `capturedAt`.

**HITL decisions (approved 2026-12-13)**:
- **D1 (A)**: `config_tree_mut` is removed. `LayoutState` offers intent-named mutators. `merge_read_values` writes only the captured layer. `apply_confirmed_write` and the read-only mark update the saved tree, the saved snapshot baseline and any captured tree together, which folds in `update_snapshot_config`. `annotate_trees` runs an annotation on every tree layer present.
- **D2 (A)**: the first read writes only the captured layer. It seeds the captured tree from a clone of the saved tree, or builds a fresh one, and records `captured_at`. `has_unsaved_capture` stays derived: the captured tree's leaf values differ by path from the saved tree. Evidence: the first read never runs for saved nodes on open or connect (`offlineLayoutOrchestrator.ts` ~L127-167, `lifecycleTransitionMatrix.ts` ~L81-83, `page.route.test.ts` ~L878).
- **D3 (B)**: S3 delivers only the backend half: the predicate, `discard_unsaved_captures`, the commit on Save, and `capturedAt` as the read time. The frontend `capturedChanges` bucket, the Discard IPC and participant, and the Lifecycle Reset registration land in S4 with their first producer. ADR-0015's Consequences get a dated amendment.

**Tasks**:
- [x] T1 Integration test (core): one table test of the contract over `LayoutState`. It covers a first read into a node with no saved tree and into a saved node, a confirmed write with and without a captured tree (saved tree, baseline and captured tree all updated, and `has_unsaved_capture` false), annotation reaching both layers, Discard dropping only unsaved captures, and the commit on Save clearing the predicate. (`bowties-core/src/layout/state.rs` tests)
- [x] T2 Core: `CapturedNode.captured_at`, `merge_read_values(key, build_tree, values, read_at)`, and `has_unsaved_capture(key)` (compares leaf values only). (`state.rs`)
- [x] T3 Core: `apply_confirmed_write` / `mark_leaf_read_only` over every tree layer present plus the saved baseline, and `annotate_trees(key, f)`. Remove `config_tree_mut` and its fall-through test. (`state.rs`)
- [x] T4 Core: `discard_unsaved_captures()` and `commit_saved_nodes(snapshots)`. The latter replaces saved snapshots and trees with what was written and clears the committed captured trees and read times. (`state.rs`)
- [x] T5 Backend: the read completion calls `merge_read_values`. The `get_node_tree` profile pass and the last-node role and profile passes call `annotate_trees`. `apply_write_effects` calls `apply_confirmed_write` and the read-only mark, and the separate baseline loop goes away. (`app/src-tauri/src/commands/cdi.rs`, `sync_panel.rs`)
- [x] T6 Backend: Save stamps each node's `capturedAt` with the captured read time, falling back to the previous snapshot's `capturedAt`, then to the save time. After the write it calls `commit_saved_nodes`. Assert the read time on `SaveLayoutResult.nodeSnapshots`. (`app/src-tauri/src/commands/layout_capture.rs` + tests)
- [x] T7 Validation: the bowties-core and app Rust suites, the frontend Vitest suite (unchanged surface), and a check that the changed-file set matches the slice.
  - [x] Complete runner (`app/run-all-tests.ps1`), 2026-12-13: 3226 passed, 0 failed (Vitest 1949, bowties-core 667, tauri-backend 149, lcc-rs 461). Both Rust suites were re-run after the comment-only refactor pass and passed.
  - [x] Changed-file set: `bowties-core/src/layout/state.rs`, `app/src-tauri/src/commands/{cdi,sync_panel,layout_capture}.rs`, plus docs (ADR-0015, `aiwiki/seams.md`, this file). No frontend change (D3).
  - [x] No visual check: this REFACTOR slice has no user-visible surface.

**Architecture note** *(REFACTOR with HITL review of the contract)*: This makes the captured layer's contract explicit (ADR-0015 extension). Confirmed writes update saved and captured together. Save builds snapshots from LayoutState, captured over saved. Discard drops unsaved captured values. It also adds a Dirty Aggregation contributor (`capturedChanges`), which needs a Discard participant and a Lifecycle Reset registration in the same slice. Review the contract before build: every later slice depends on it.

**Implementation notes (S3)**:
- `LayoutState` has no `config_tree_mut`. Tree writers are `merge_read_values` (captured only, records `captured_at`), `apply_confirmed_write` / `mark_leaf_read_only` (every layer plus the saved baseline), `annotate_trees` (every layer), `discard_unsaved_captures`, and `commit_saved_nodes`. `set_config_tree` remains for the `get_node_tree` slow path on nodes with no tree.
- `sync_panel.rs` `fold_leaf_and_baseline_updates` pairs each `BaselineUpdate` with its `Commit` by node, space and offset. An unpaired baseline still goes through `update_snapshot_config`.
- Save uses `resolve_node_captured_at(read_at, previous, save_time)`. The `commit_saved_nodes` call and the `merge_read_values` call in `cdi.rs` sit behind `AppHandle` and are covered through the core tests plus the full suites.

**Re-cut note (after S1, 2026-12-13)**: the overview's "last read" time comes from `layoutNodeSnapshotsStore`, which the save workflow fills from `SaveLayoutResult.nodeSnapshots`. Once Save stamps `capturedAt` at the read time, the overview shows it without a frontend change. Cover this with an assertion on the save-result snapshots, not a UI change.

### S2: Re-read an unchanged node, with cancel and failure [HITL]

**Intent**: The overview's Re-read Configuration button reads the whole node, shows progress and the result on the sidebar row, and leaves everything unchanged when the read fails or is cancelled.
**Boundary**: Component → Orchestrator → Store → API → Backend command → Backend domain
**Blocked by**: S1, S3
**Status**: done
**Complexity**: L · **User stories**: US1 (no-change part), US2, US4 (overview button), FR-008, FR-028b, SC-003

**Acceptance criteria** *(first-read criterion amended 2026-12-13 by D1)*:
*(Automated tests and the running-app check, 2026-12-16.)*
- [x] Pressing Re-read Configuration on the overview of an online node shows a progress bar on the row's second line within about 1 second. The node name stays visible and the row height does not change. *(Tests cover the bar and the name; timing and height confirmed in the running app.)*
- [x] For a node nobody changed, the row briefly shows "No changes" and then returns to the model text. The layout stays saved, and only that node's file gets the new "last read" time. The overview shows the new time.
- [x] Cancel from the overview stops the read. The row and overview show "cancelled" with Retry, the node file is byte-for-byte unchanged, and the layout stays saved.
- [x] If the node goes offline or the read times out, the row and overview show the reason with Retry, and the node file is byte-for-byte unchanged.
- [x] Retry starts a fresh full read.
- [x] A node changed in another tool reports "N changed". Nothing is applied yet: the file is unchanged and "last read" does not move.
- [x] A successful first read after connecting to a node behaves as before. A failed or cancelled first read leaves the node unread with the reason and Retry, and changes nothing: no values go into the layout, and a node already in the layout keeps its saved values and "last read" time.
- [x] After reopening the layout, the overview shows the saved "last read" time and no summary.
- [x] *(added 2026-12-14, from the running-app check)* Re-read Configuration is a Fluent primary button; Cancel and Retry are Fluent secondary buttons (see [UI conventions](#ui-conventions-all-slices)).

**HITL decisions (approved 2026-12-13)**:
- **D1 (B, revised)**: only a complete read is ever committed, for both the first read and the re-read. Saving a partial first read was a bug: today the read loop breaks on a batch error but still calls `merge_read_values` with the bytes it got (`cdi.rs` ~L2486, ~L2616). The read stage returns a buffer that is Complete, Failed or Cancelled, and changes no state. "Complete" means every element's bytes arrived: no failed batch, no short reply and no missing chunk. A parse failure does not make a read incomplete, because the tree is built from raw bytes (`cdi.rs` ~L2514). A complete buffer is committed by installing a tree built by one core `build_annotated_tree`, which builds the tree, merges the values and annotates it (F11). Seeding from the saved tree is no longer needed. Save's guard that keeps the previous `Complete` snapshot when the new one is `Partial` (`layout_capture.rs` ~L382-397) is reviewed in the refactor pass: remove it if nothing reaches it, otherwise record it in `aiwiki/architecture-health.md`.
- **D2 (A2)**: a single-flight `ConfigReadGuard` holds one config-read slot. Each read gets a fresh cancel token, released automatically when the read ends. `cancel_config_reading(readId)` cancels only the read with that id. A cancel sent before its read takes the slot is remembered once. The frontend orchestrators create the `readId`. This gets an ADR-0016 extension and an amendment to `tauri-ipc.md`. In S2 the overview button is disabled while the first-read acquisition runs; S5 folds that check into `rereadEligibility`.
- **D3 (B)**: `layout::update_node_captured_at(dir, key, ts)` reads the node file, sets only `capturedAt`, and writes it through the existing journaled `update_node_snapshots`. It needs no new journal operation. The workflow also sets the saved `captured_at` in `LayoutState` and returns the persisted value, which replaces the entry in `layoutNodeSnapshotsStore`. A node not saved in the layout gets the in-memory update only. This gets an ADR-0012 extension, "Read results are not user edits", which also records the existing Sync Apply baseline write.
- **D4 (A)**: `reconcile_reread` lives in `bowties-core/src/reread/` from S2 on. It compares the saved snapshot's leaves with the fresh tree's leaves, by CDI path, through one shared tree-to-path flattener, and returns `values_read`, `changes` and `has_layout_changes`. The DTO has its final contract shape: fields filled by later slices are empty, and every change in S2 is `unmanaged`. Noted for S4: `has_unsaved_capture` compares by address, not by path.

**Tasks**:
- [x] T1 Integration test (route/component, Vitest): with a layout open and the IPC mocked, pressing Re-read on the overview shows progress on the `NodeEntry` second line. The row stays one name line plus one second line. Then it briefly shows "No changes" and returns to the model text, and the overview shows the new "last read" time from the backend result. Cancel shows "cancelled" with Retry. An offline or timeout failure shows the reason with Retry. Retry starts a fresh read. A result with changes shows "N changed", and "last read" does not move. (`app/src/routes/page.route.test.ts` or `NodeOverview` + `NodeEntry` tests)
- [x] T2 Core: `build_annotated_tree` (build, merge, annotate) and a shared tree-to-path leaf flattener, reused by the snapshot builders. (`bowties-core` node tree / profile modules + tests)
- [x] T3 Core: `reread::reconcile_reread(previous, fresh)`, table-tested. (`bowties-core/src/reread/` + tests)
- [x] T4 Core: `layout::update_node_captured_at` (journaled; only `capturedAt` changes) and a `LayoutState` setter for the saved `captured_at`. (`bowties-core/src/layout/mod.rs`, `state.rs` + tests)
- [x] T5 Backend: `ConfigReadGuard` (one slot, cancel by `readId`, a cancel before start is remembered) replaces `config_read_cancel`. `cancel_config_reading(readId)`. (`app/src-tauri/src/state.rs`, `commands/cdi.rs` + tests)
- [x] T6 Backend: split `read_all_config_values` into a read stage that returns a Complete/Failed/Cancelled buffer, plus a first-read commit that runs only on Complete and installs `build_annotated_tree`. A failed or cancelled first read changes nothing, including for a node already in the layout. (`commands/cdi.rs` + tests)
- [x] T7 Backend: the `reread` workflow and the `reread_node_config(nodeId, readId)` IPC. It returns busy and notEligible, plus a read stage that sends `node-reread-progress`. When complete, it reconciles: with no changes it stamps `capturedAt` (D3) and returns it; with changes it reports them and applies nothing. When failed or cancelled it changes nothing. (`app/src-tauri/src/reread/`, `commands/reread.rs`, `lib.rs` + tests)
- [x] T8 Frontend API + first read: `api/reread.ts` (typed IPC and progress listener). `readAllConfigValues` and `cancelConfigReading` carry a `readId`. `configReadOrchestrator` has one failure path. (`app/src/lib/api/*`, `configReadOrchestrator.ts`, `configAcquisitionOrchestrator.svelte.ts` + tests)
- [x] T9 Store + orchestrator: `nodeRereadStore` (per-node session state: reading with progress, succeeded with a timed flash, failed with a reason, cancelled; a lifecycle participant reset on a new layout) and `nodeRereadOrchestrator` (start, cancel, Retry; replaces the `layoutNodeSnapshotsStore` entry from the persisted `capturedAt`). (`app/src/lib/stores/nodeReread.svelte.ts`, `app/src/lib/orchestration/nodeRereadOrchestrator.ts`, `layoutLifecycleOrchestrator.ts` + tests)
- [x] T10 Components + route: the `NodeEntry` second line (progress bar, then result, then model text). `NodeOverview` gets Re-read (disabled offline, for a placeholder, while reading, or during first-read acquisition), Cancel and Retry, and shows the reason when a read fails. The root route wires them. (`NodeEntry.svelte`, `NodeOverview.svelte`, `+page.svelte` + tests)
- [x] T11 Validation: complete runner (`app/run-all-tests.ps1`), `svelte-check` (no new errors), a check that the changed-file set matches the slice, and a visual check in the running app (the row's second line, the overview controls, cancel and failure).
  - [x] Complete runner, 2026-12-13: 3314 passed, 0 failed (Vitest 2007, bowties-core 675, tauri-backend 171, lcc-rs 461).
  - [x] `svelte-check`: 112 errors, all already present. The two in a touched file (`layoutLifecycleOrchestrator.test.ts` ~L420, ~L434) are existing lines shifted by the slice's insertions.
  - [x] Changed-file set matches the slice: core (`node_tree.rs`, `reread/`, `layout/{capture,mod,state}.rs`), backend (`config_read_guard.rs`, `config_read.rs`, `reread/`, `commands/{reread,cdi,mod,sync_panel}.rs`, `state.rs`, `lib.rs`), frontend (`api/{cdi,reread}.ts`, the acquisition, config-read, re-read and lifecycle orchestrators, the `nodeReread` and `layoutNodeSnapshots` stores, `NodeEntry`, `ConfigSidebar`, `NodeOverview`, the root route, and their tests), plus docs. `sync_panel.rs` changed in one test only (moved off `merge_read_values`). No formatter ran.
  - [x] Visual and bench check in the running app: passed (user, 2026-12-16), after the Fluent button fix of 2026-12-14. There is no mockup; the reference is proposal.md "Node overview in the editor area", "Progress on the node button" and "Partial Reads Are Errors". Check the row's second line (progress, then the result, same height), the overview's controls and summary, cancel, an offline failure, and that the node file changes only in `capturedAt`.

**Implementation notes (S2)**:
- D1 as built: the tree builder is `bowties_core::node_tree::build_tree_from_values` (build then merge). Annotation stays in the app's `apply_profile_metadata_to_tree`, which also fills `connector_profile`, so `commit_first_read` builds, annotates and calls `LayoutState::install_read_tree`. `merge_read_values` is gone. The re-read compares unannotated trees, which is enough because the comparison uses values only.
- Save's `Partial` guard stays. A `Partial` snapshot still comes from a node never read this session or from a tree with no values; see `aiwiki/architecture-health.md`.
- The `incomplete` failure reason was dropped. An incomplete read is `readError` (contract amended). Failure reasons are classified from error text (architecture-health entry).
- `cancel()` in the acquisition does nothing when no read is in flight. This is behaviour-neutral: before, the next read reset the flag.
- `RereadResult.complete` carries `nodeSnapshot` (the whole persisted snapshot), and `layoutNodeSnapshotsStore.replaceOne` takes it, keeping the S1 D1 rule.
- The row keeps the result after the flash only for failed or cancelled reads. "No changes" and "N changed" show for 3 s. The overview keeps the last summary until the next read or a layout reset.
- Row height matches only when the node has a model or manufacturer line, because that line is what the status replaces.
- Not covered at route level: the "first-read acquisition running" disabled reason (wired to `configAcquisition.readingRemaining`).
- Running-app check, 2026-12-14: the overview buttons rendered as plain, unstyled buttons. The worker gave them class names without CSS, and nothing in the slice card named a visual standard. Fixed by switching them to the shared Fluent `Button`, and by adding the feature-wide UI conventions above.

**Architecture note** *(HITL: new seam)*: This splits `read_all_config_values` into a read stage with no side effects and a commit stage, and one function builds, merges and annotates the tree for both the first read and re-read (F11). It replaces the shared cancel flag with a single-flight config-read guard (F6, ADR-0016), and adds `reread_node_config`, the `node-reread-progress` event and the single-node journaled `capturedAt` write. Every later slice reuses these shapes.

**Re-cut note (after S3, 2026-12-13)**:
- The first read already writes through `LayoutState::merge_read_values`, which writes captured only and records `captured_at`. When S2 splits the read into a read stage and a commit stage, the read stage builds the annotated tree and returns it with no `LayoutState` write. The first-read commit stays `merge_read_values`. The re-read "no changes" commit updates only the saved snapshot's `captured_at` and writes that node file. It must not leave a captured tree behind.
- The re-read IPC result returns the persisted `capturedAt`, so `layoutNodeSnapshotsStore` is replaced from a backend value (S1 D1 follow-up).
- The `capturedChanges` bucket, its Discard participant and its Lifecycle Reset registration are S4's (D3). S2 adds no dirty bucket.

### S4: Accept outside changes [AFK]

**Intent**: Values changed in another tool are taken into the layout as unsaved changes. Save keeps them and Discard restores the old ones.
**Boundary**: Component → Orchestrator → Store → API → Backend command → Backend domain
**Blocked by**: S2, S3
**Status**: done

**Acceptance criteria**:
- [ ] After a re-read of a node changed in another tool, the row briefly shows "N changed". The overview summary shows how many values were read and lists each changed field with its old and new value and a link to its element card.
- [ ] The element cards show the node's new values.
- [ ] The Save toolbar becomes enabled and counts the change. The unsaved-changes dialog lists it. Closing the layout and closing the window both prompt about it.
- [ ] Save keeps the new values and the new "last read" time. A second Save keeps them too, and reopening the layout shows them.
- [ ] Discard restores the previous values and the previous "last read" time, and the layout is saved again.
- [ ] A saved Pending Change that the node already matches counts as applied.
- [ ] A saved Pending Change whose field the node changed to a third value shows as a conflict in the Sync Panel.
- [ ] After a re-read with changes, the overview's Re-read button is disabled until Save or Discard, with a tooltip saying why.
- [ ] *(moved from S3 by D3)* The new `capturedChanges` Dirty Aggregation bucket is fed from the re-read result. It has a Discard participant that calls the backend `discard_unsaved_captures`, and a Lifecycle Reset registration (`layoutEditParticipants.test.ts` and the registry test cover it).

**Re-cut note (after S2, 2026-12-13)**:
- The changes branch of `apply_reread_read` (`app/src-tauri/src/reread/mod.rs`) is where S4 commits: annotate the fresh tree like `commit_first_read` does (`apply_profile_metadata_to_tree`), then `install_read_tree` with the read time, and return `staged: true`. A complete read is installed whole, so no merge is needed.
- `has_unsaved_capture` compares by space and address; the reconciler compares by path. Align them in S4, or record why address comparison is sufficient while the CDI is unchanged (S9 owns CDI change).
- The frontend already has the summary data: `nodeRereadStore` holds `valuesRead` and a change count, and `RereadOutcomeDto.changes` carries old and new values and an `elementPath`. S4 extends the store result with the change list for the overview and the element-card links.
- The overview's disabled-reason derivation lives in `+page.svelte` today (placeholder, offline, reading, acquisition running). S4 adds "unsaved re-read changes"; S5 moves the whole rule into `rereadEligibility`.

**Re-cut notes (tasking, 2026-12-16)**:
- **Dispositions (R7)** are held on `CapturedNode.dispositions`. `reconcile_reread` takes the node's waiting Config Pending Changes and returns dispositions by the writer's three-way rule (`sync::classifier::classify_sync_row`), with address identity because the CDI is unchanged. Nothing is written to `pending_changes` until Save. A non-empty `dispositions` makes `has_unsaved_capture` true and sets `has_layout_changes`.
- **Sync Panel before Save**: `list_pending_changes` serves `LayoutState::effective_pending_changes()`: saved rows with the captured dispositions overlaid (a Conflict row gets status Conflict and the reason; an AlreadyApplied row gets status AlreadyApplied). Save writes the same effective rows, with AlreadyApplied rows removed (committed and counted, as the writer does), then clears the dispositions. Discard drops them, so the saved rows show again. The writer is unchanged.
- **`has_unsaved_capture` address vs path**: kept by address. While the CDI is unchanged, address and path identify the same field one-to-one; S9 (CDI change) owns the path alignment. Recorded in `aiwiki/architecture-health.md`.
- **Element-card links**: `GroupedChangeDto.elementPath` today is the CDI named path, which card focus cannot use. The backend adds the fresh tree leaf's own `path` (`seg:N/elem:N…`) to each change, and the overview focuses it through `configFocusStore.focusConfigField`.
- **Discard participant is async**: `LayoutEditParticipant.discard` widens to `void | Promise<void>` and `discardLayoutEdits` awaits it. The new IPC is `discard_captured_changes` (contract name), which calls `discard_unsaved_captures` and emits `node-tree-updated` for each dropped node.
- **Toolbar count**: outside changes count toward "other edits" in the Save toolbar (they are not the user's field drafts). The dialog lists them as "N changes read from nodes".

**Implementation notes (S4)**:
- Pending Change dispositions are staged on `CapturedNode.dispositions` and overlaid by `LayoutState::effective_pending_changes()`, which `list_pending_changes` serves. Save writes `pending_changes_to_save()` (AlreadyApplied rows dropped as committed) and then `commit_dispositions()`. The write flow (`current_pending_changes`) and the catalog stay on saved rows.
- `build_annotated_tree` (`config_read.rs`) and `load_profile_inputs` (`commands/cdi.rs`) are shared by the first read and the re-read.
- A re-read of an unsaved node with no tree now stages every leaf as an added change. This is equivalent to a first read.
- The "N changed" summary survives Save as a record of the read. Discard clears it (the `capturedChanges` discard participant calls `nodeRereadStore.clearChangedResults()`).
- The route test checks the Save toolbar count through the Dirty Aggregation seam (`SaveControls` is stubbed in `page.route.test.ts`); `saveControlsPresenter.test.ts` and `UnsavedChangesDialog.test.ts` cover the rendering.
- The T3 RED was not recorded separately: the worker wrote the `LayoutState` tests with the methods, which did not exist before, so the RED was at compile level.

**Tasks**:
- [x] T1 Integration test (route, Vitest, IPC mocked): with a layout open, a re-read that returns staged changes shows "N changed" on the row, the overview lists each change with old and new value and a link that focuses its element card, the Save toolbar becomes enabled and counts it, the Re-read button is disabled with the "unsaved re-read changes" tooltip, and Discard calls `discard_captured_changes` and clears the bucket and the summary list. (`app/src/routes/page.route.test.ts`)
- [x] T2 Core: `reconcile_reread(previous, fresh, waiting)` returns dispositions (AlreadyApplied / Conflict with "changed on the node to X" / none), table-tested; `has_layout_changes` covers dispositions. (`bowties-core/src/reread/mod.rs`)
- [x] T3 Core: `CapturedNode.dispositions`; `install_read_tree` takes them; `has_unsaved_capture` true with dispositions; `effective_pending_changes()`; `discard_unsaved_captures` drops them; a commit step on Save replaces `pending_changes` with the effective rows minus AlreadyApplied and clears dispositions. (`bowties-core/src/layout/state.rs` + tests)
- [x] T4 Backend: the re-read changes branch annotates the fresh tree (as `commit_first_read`), installs it with the read time and dispositions, emits `node-tree-updated`, and returns `staged: true` with the tree leaf path per change and the dispositions. (`app/src-tauri/src/reread/mod.rs`, `config_read.rs` if a shared annotate helper is extracted + tests)
- [x] T5 Backend: `discard_captured_changes` IPC (drops captures, emits `node-tree-updated` per dropped node); `list_pending_changes` serves the effective rows; Save writes the effective rows and commits the dispositions. (`commands/layout_drafts.rs` or a sibling, `commands/sync_panel.rs`, `commands/layout_capture.rs`, `lib.rs` + tests)
- [x] T6 Frontend store + seam: `capturedChangesStore` (per-node change count from a staged re-read; `editCount`; async `discard()` calling `discardCapturedChanges`; cleared on Save; lifecycle participant). Wire it into `dirtyBreakdown`, `isDirty`, the facade, `layoutEditParticipants` (async discard), `layoutDiscardOrchestrator`, `layoutScopedParticipants`, `saveLayoutOrchestrator`, the Save toolbar presenter and `UnsavedChangesDialog`. (`app/src/lib/stores/capturedChanges.svelte.ts`, `effectiveNodeStore.svelte.ts`, `layout/index.ts`, the orchestrators and components + their tests, `dirtyAggregate.integration.test.ts`)
- [x] T7 Frontend orchestrator + UI: `api/reread.ts` types carry the tree path and dispositions; `nodeRereadOrchestrator` records the change list and feeds `capturedChangesStore` when `staged`; `NodeOverview` lists changes (field, old → new, a subtle Fluent link to the card); `+page.svelte` adds the "unsaved re-read changes" disabled reason and wires the link to `configFocusStore`. A re-read summary is cleared by Discard. (`api/reread.ts`, `nodeReread.svelte.ts`, `nodeRereadOrchestrator.ts`, `NodeOverview.svelte`, `+page.svelte` + tests)
- [x] T8 Validation: complete runner (`app/run-all-tests.ps1`), `svelte-check` (no new errors), the changed-file set matches the slice, and a running-app check (summary list and links, Save toolbar, dialog, close prompts, Save then reopen, Discard, Sync Panel applied and conflict).
  - [x] Complete runner, 2026-12-16: 3336 passed, 0 failed (Vitest 2019, bowties-core 681, tauri-backend 175, lcc-rs 461).
  - [x] `svelte-check`: 112 errors, all already present. Two new fixture errors (`changes` missing on a `changed` result in `NodeEntry.test.ts` and `nodeReread.svelte.test.ts`) were fixed.
  - [x] The changed-file set matches the slice: core (`reread/mod.rs`, `layout/{state,pending_changes}.rs`), backend (`reread/mod.rs`, `config_read.rs`, `commands/{cdi,layout_drafts,sync_panel,layout_capture,test_support,mod}.rs`, `lib.rs`), frontend (`capturedChanges` store, `nodeReread` store, `api/{layout,reread}.ts`, `effectiveNodeStore`, the edit-participant, discard, lifecycle, save and re-read orchestrators, `NodeOverview`, `UnsavedChangesDialog`, `saveControlsPresenter`, the root route, and their tests, plus three test fixtures that needed the new IPC stub), and docs. No formatter ran.
  - [x] Running-app check (user, 2026-12-16, led to A1–A5). No mockup; the reference is proposal.md "Node overview in the editor area" and the [UI conventions](#ui-conventions-all-slices).

**Amendment (running-app review, approved 2026-12-16)**: the toolbar showed "Unsaved changes" with no count, changes read from the node had no path markers, and the list was hard to read.
- **A1 Toolbar (1A)**: the toolbar count means "configuration values not yet saved to the layout", so changes read from the node count as configuration changes in the Save toolbar and the unsaved-changes dialog ("1 configuration change"). The `capturedChanges` bucket stays separate in `dirtyBreakdown` for Discard routing. No double counting: re-read is blocked while the node has unsaved edits.
- **A2 Path markers (2A)**: one predicate, "this field has an unsaved value" (a draft, or a change read from the node), feeds the amber unsaved dots on the sidebar node and segment rows and on the group tabs. It replaces the two copies of the draft check in `configSidebarPresenter.ts` and `TreeGroupAccordion.svelte`. `capturedChangesStore` holds which fields changed (space and address), not only how many. The tooltip stays "Unsaved changes".
- **A3 Change list**: the hyperlinked element label is extracted from `Bowtie/ElementEntry.svelte` into a shared `ElementLink`. Each overview row is the link, then Was → Now. The label comes from `buildElementLabel`, and the values from `formatTreeConfigValue` with the leaf's option list, both from the leaf at `treePath`. The list shows the first 10 rows, then "Show all N". The backend sends no display strings.
- **A4 Backlog**: facility, channel and connector edits still show a bare "Unsaved changes" in the toolbar.
- **A5 Field marker (B)**: a field changed by a re-read gets the amber row and "Read from node: saved → read" (tooltip "Changed on the node. Save keeps it; Discard restores saved."), with no Revert button: restoring the board is S7's Restore, and Discard is the way back until then. The saved value joins the per-field layer model as a `saved` layer under the baseline (`fieldChangeLayers` in `$lib/layout`; `configChangesStore` stays unaware of captures). One predicate, `hasUnsavedLayer`, drives the dots and the row.

- [x] A1 Toolbar and dialog count changes read from the node as configuration changes. (`saveControlsPresenter.ts`, `UnsavedChangesDialog.svelte` + tests)
- [x] A2 `capturedChangesStore` keeps the changed fields; `effectiveNodeStore` unsaved-field predicate; sidebar and group-tab dots use it. (`capturedChanges.svelte.ts`, `effectiveNodeStore.svelte.ts`, `nodeRereadOrchestrator.ts`, `configSidebarPresenter.ts`, `TreeGroupAccordion.svelte` + tests)
- [x] A3 `ElementLink` extracted from `ElementEntry`; the overview change list uses it with formatted values and a 10-row cap. (`ElementLink.svelte`, `ElementEntry.svelte`, `NodeOverview.svelte` + tests)
- [x] A5 `capturedChangesStore` keeps each changed field's saved value (`savedValueAt`); `effectiveNodeStore.fieldChangeLayers` / `hasUnsavedLayer`; `hasUnsavedValueAt(nodeKey, leaf)` built on them; `TreeLeafRow` shows the read-from-node marker; the unused `configChangeLayers` facade wrapper was removed. (`capturedChanges.svelte.ts`, `nodeRereadOrchestrator.ts`, `effectiveNodeStore.svelte.ts`, `layout/index.ts`, `TreeLeafRow.svelte` + tests)
- [x] A4 Backlog entry, full runner, `svelte-check`, and the running-app check again.
  - [x] Backlog entry: "Save toolbar: give non-configuration edits a count".
  - [x] Complete runner, 2026-12-16: 3355 passed, 0 failed (Vitest 2038, bowties-core 681, tauri-backend 175, lcc-rs 461). `svelte-check`: 112 errors, all already present.
  - [x] Complete runner after A5, 2026-12-17: 3361 passed, 0 failed (Vitest 2044). `svelte-check`: 112 errors, all already present.
  - [x] Running-app check again (user, 2026-12-19): change list, toolbar count, amber dots, the field-row "Read from node" marker, Save and Discard all pass.
- Amendment notes: `hasUnsavedInChildren` (`$lib/layout`) is now the one walker for the amber dots; the two `hasDraftInChildren` copies are gone (their draft rules were equivalent). Values in the table are formatted by `formatSnapshotValue` (`utils/formatters.ts`) over `formatTreeConfigValue`. The route test no longer asserts `leafFocusRequest`, because the rendered card consumes it; `ElementLink.test.ts` covers the focus call.

### S5: Re-read guards and tidier results [AFK]

**Intent**: A re-read never overlaps a configuration write or a node's unsaved edits, and its results say only what matters.
**Boundary**: Component → Orchestrator → Store → Util
**Blocked by**: S4
**Status**: done

**Re-cut (2026-12-19, user decision)**: the queue and the right-click and Tools entry points are dropped (spec FR-002, FR-005a, Out Of Scope). The overview button stays the only entry point, and only one re-read runs at a time. Re-read all nodes is later work, probably sharing the new-layout read dialog. The UX changes below came from the S4 running-app check.

**Acceptance criteria**:
- [x] One eligibility rule (`rereadEligibility`, a pure util with reason codes) gives the overview button's enabled state and tooltip. It replaces `rereadDisabledReason` in `+page.svelte`. Re-read is disabled for a node that is:
  - offline,
  - a placeholder,
  - being read, or while any other node is being read ("Another node is being read"),
  - during a first-read acquisition,
  - being written by Sync Panel Apply (treat any Apply in progress as blocking if per-node write activity is not available),
  - carrying unsaved edits (FR-024): field edits on its cards, unsaved re-read changes, or unsaved Pending Changes from facility or channel edits ("Save or discard your edits to this node first").
- [x] Saved Pending Changes, including offline changes, do not block a re-read, and neither do unsaved edits to other nodes.
- [x] While a re-read is running, Sync Panel Apply is disabled with the tooltip "Configuration re-read in progress".
- [x] Cancelling a re-read shows no message: the overview and the sidebar row return to their state before the read, and Re-read Configuration is enabled again. The node file is unchanged.
- [x] A failed re-read shows its reason on the overview and the row. There is no Retry button anywhere; Re-read Configuration is enabled again and starts a fresh read.
- [x] Re-read results no longer show how many values were read: "No changes" alone, and the changed-fields table without "Read N values".

**Re-cut note (after S4, 2026-12-16)**: the "unsaved re-read changes" reason is in `+page.svelte` `rereadDisabledReason`, read through `effectiveNodeStore.hasUnsavedRereadChanges`. S5 moves it into `rereadEligibility` with the other reasons. The backend `check_eligibility` already rejects a node with an unsaved capture, including one that holds only dispositions.

**Tasking notes**: `NodeOverview.svelte` (`onRetry`, "Re-read cancelled", "Read N values"), `NodeEntry.svelte` ("Cancelled" second line), `nodeRereadStore` (the `cancelled` status may collapse to clearing the session), `nodeRereadOrchestrator.retry` (remove if unused) and `+page.svelte`. Check whether the first-read failure path (S2: "leaves the node unread with the reason and Retry") shares this Retry before removing it. The `valuesRead` field can stay in the IPC result.

**Complexity**: S. **User stories**: 2 (partial reads), 4 (overview), FR-004, FR-004a, FR-009, FR-024, FR-027.

**Tasks**:
- [x] T1 Integration test (route, Vitest, `page.route.test.ts`): with the overview open, an unsaved field edit on the node disables Re-read with "Save or discard your edits to this node first"; an edit on another node does not. While node A reads, node B's Re-read is disabled with "Another node is being read". Cancelling shows no "cancelled" text and no Retry, and Re-read is enabled again. A no-change result reads "No changes" with no value count.
- [x] T2 Store: `nodeRereadStore` — `start` remembers the node's previous session; `cancel` restores it (or removes the session); the `cancelled` status goes away; `anyReading` getter. (`stores/nodeReread.svelte.ts` + test)
- [x] T3 Seam query: `effectiveNodeStore.hasUnsavedEditsForNode(nodeKey)` — config drafts for the node, unsaved re-read changes, or `pendingChangesStore.unsavedConfigRows` for the node (facility and channel edits). Exposed through `$lib/layout`. (`layout/effectiveNodeStore.svelte.ts`, `layout/index.ts` + test)
- [x] T4 Util: `rereadEligibility(facts) → reason code | null` plus one message per code, pure and table-tested. Codes: placeholder, offline, reading, otherReading, firstRead, writing, unsavedEdits. (`utils/rereadEligibility.ts` + test)
- [x] T5 Route: `+page.svelte` builds the facts (roster, `nodeRereadStore.anyReading`, `configAcquisition.readingRemaining`, `syncPanelStore.isApplying`, `hasUnsavedEditsForNode`) and passes the message to `NodeOverview`; `rereadDisabledReason` goes; `onRetry` goes.
- [x] T6 Components: `NodeOverview` drops Retry, the cancelled text and both value counts ("No changes" alone); `NodeEntry` drops "Cancelled"; `nodeRereadOrchestrator.retry` is removed. `SyncPanel` Apply is disabled while any re-read runs, with the tooltip "Configuration re-read in progress". (`NodeOverview.svelte`, `NodeEntry.svelte`, `nodeRereadOrchestrator.ts`, `SyncPanel.svelte` + tests)
- [x] T7 Validation: complete runner, `svelte-check` (no new errors), changed-file set matches, running-app check (cancel, failure, blocked tooltips, Apply tooltip).
  - [x] Complete runner, 2026-12-19: 3378 passed, 0 failed. `svelte-check`: 112 errors, all already present.
  - [x] Changed-file set matches: `nodeReread` store, `effectiveNodeStore`, new `utils/rereadEligibility.ts`, `+page.svelte`, `NodeOverview`, `NodeEntry`, `nodeRereadOrchestrator` (`retry` removed), `SyncPanel` + tests; `aiwiki/owners.md`, `aiwiki/flows.md`. No formatter ran.
  - [x] Running-app check (user, 2026-12-19): cancel, failure, "No changes", unsaved-edit and other-node tooltips, Apply tooltip all pass.
- Implementation notes: a cancel restores the session from before the read (`start` keeps it as `previous`, never chained), so the row and overview look as they did. `hasUnsavedRereadChanges` was removed; `hasUnsavedEditsForNode` covers it. Facility edits are config drafts, so the unsaved-edits check needs no facility-specific source. "Being written" is any Sync Panel Apply in progress; there is no per-node write tracker yet. `tdd-refactor` was skipped: the production diff is small and was reviewed in the coordinator.


### S6: Channel mismatches [HITL]

**Intent**: A channel field changed to a value its style does not allow shows as a mismatch everywhere it matters, and is still shown after the layout is reopened.
**Boundary**: Component → Store (facade) → API → Backend command → Backend domain (core)
**Blocked by**: S4
**Status**: done

**Acceptance criteria**:
- [ ] A restricted channel field changed to another allowed value is accepted and listed in the summary as a managed field, with no mismatch.
- [ ] A channel field changed to a value that breaks its style rule shows in four places:
  - in the overview's mismatch list,
  - as a marker on the sidebar row that stays after the brief result,
  - as "Doesn't match the board" on the ChannelRow in the Railroad panel,
  - in the row's brief result ("1 mismatch").
- [ ] Any value the element card's restricted picker offers for a channel field is never a mismatch (the backend expectations and the frontend evaluator agree).
- [ ] A hidden field with no expected value that changed is listed as "hidden field changed" and is not a mismatch.
- [ ] A managed field whose Pending Change or draft carries the expected value is not a mismatch.
- [ ] The mismatch is still shown after closing and reopening the layout.
- [ ] The overview's "Managed by Bowties" list names the owning channels for this node's managed fields.
- [ ] Facility Status does not change.

**Architecture note** *(HITL: new seam)*: This creates the managed-field expectations seam. Expectations are derived in core from the Style Constraint Contract (Fixed, Restricted or NotIn; hides have no expectation) and compared with `effective_config_tree`. They are never stored (ADR-0004 extension). Views read mismatches only through `effectiveLayoutStore.mismatchesFor*`, and one owner refreshes them, hung off the draft-sync point plus the lifecycle and `node-tree-updated` events (F9). This adds a backend consumer of the Style Constraint Contract projection beside the frontend evaluator.

**Re-cut note (after S4, 2026-12-19)**: the field row now reads one per-field layer list, `effectiveNodeStore.fieldChangeLayers` (draft → offlinePending → baseline → `saved`), and one rule, `hasUnsavedLayer`. Show a field-level mismatch through that same model or alongside it in `$lib/layout`, not as a second per-field source inside `TreeLeafRow`.

**HITL decisions (approved 2026-12-19)**:
- **D1 (C) One core definition of constraint state.** A core evaluator, a faithful port of `connectorConstraints.ts` (rule combination, deny subtraction, show cancels hide, empty intersection = unrestricted, value-or-label matching, empty-slot behavior), owns what a field's constraint state means. Shared JSON fixtures run in `cargo test` and vitest, so the TS evaluator is a pinned mirror. Expectations read the slot projection (`collect_validity_rules`) selected by the effective `node_mode_selections`, and are attributed to the channel whose `ConnectorInput` binding covers the line (`resolve_connector_input_path_prefix`); lines with no bound channel give no expectation. Combined state maps to Fixed (one allowed), Restricted (several; restore = first of the combined set), NotIn (deny only; no restore); hidden, read-only and show give no expectation. The picker drops denied values; the dead `daughterboard.validityRules` fallback is removed. ADR-0013 gets a dated extension.
- **D2 (B) LayoutState announces its changes.** Mismatches are derived in core over `effective_config_tree`. `LayoutState` carries a revision that every mutator bumps (tested per mutator); one app write helper replaces the raw `layout_state.write()` sites and sends a coalesced `layout-state-changed { revision }`. One frontend owner, `mismatchRefreshOrchestrator`, writes `mismatchesStore` and is the only caller of `getLayoutMismatches` / `getManagedFields`. Its inputs: a debounced push of the complete draft set (config drafts, facility, channel and node-mode selection deltas) through `sync_layout_drafts`, and the `layout-state-changed` event. Push and fetch are serialized, latest wins, and a push never lands after Save or Discard cleared the drafts. It is a `layoutScopedParticipants` member. ADR-0015 and ADR-0004 get dated extensions (the draft push feeds a derived diagnostic; the editing view stays frontend-owned).
- **D3 (B) Field-row status.** `effectiveLayoutStore.mismatchAt(nodeKey, leaf)` is a status read from the same mismatch set, never a `fieldChangeLayers` entry, so the amber dots and Dirty Aggregation ignore it. `TreeLeafRow` shows a separate chip ("Doesn't match the board: expected …", tooltip = the style's explanation) beside the read-from-node chip. No Restore in S6.

**Tasking notes**:
- `sync_drafts` mirrors facility and channel deltas only; node-mode selection deltas must reach the effective view the expectations read (an unsaved daughterboard change otherwise makes the backend and the picker disagree). `active_node_mode_selections` (`commands/cdi.rs`) reads the saved layout from disk and is not the effective view.
- The seams.md entry "Config Draft Backend Mirror (retired)" is stale: `sync_config_drafts` is live. Re-audit it in enrichment.
- The running-app check confirms how the restricted picker shows a current value outside its allowed set.

**Complexity**: L. **User stories**: 3 (mismatches), FR-006, FR-011 to FR-018, FR-029.

**Tasks**:
- [x] T1 Integration test (route, Vitest, IPC mocked, `page.route.test.ts`): with a layout open and `get_layout_mismatches` returning one channel mismatch, the overview lists it (channel, field, node value, expected) and "Managed by Bowties" names the channel; the sidebar row keeps a mismatch marker; the Railroad ChannelRow shows "Doesn't match the board"; the field row shows the mismatch chip and no extra amber dot; the Save toolbar is unchanged. A `layout-state-changed` event refetches, and an empty result clears every surface. A re-read outcome with one mismatch shows "1 mismatch" on the row.
- [x] T2 Core: constraint-state evaluator (port of the TS evaluator) + shared JSON fixtures (replication ordinals, variant replace-base, empty intersection, hide then show, deny-only, label matching, unknown slot) run by `cargo test`; `connectorConstraints.test.ts` runs the same fixtures; the picker drops denied values; the dead fallback goes. (`bowties-core/src/profile/constraint_state.rs` (new), fixture dir under `bowties-core/tests/fixtures/`, `utils/connectorConstraints.ts`, `utils/treeLeafViewState.ts` if the picker filter lives there + tests)
- [x] T3 Core: `managed_field_expectations(layout_state, node_key)` (channel attribution, effective selections, replication instances, Fixed/Restricted/NotIn, hidden flag, restore value), `derive_mismatches` over `effective_config_tree` (a draft or Pending Change carrying the expected value is not a mismatch; any picker-allowed value is never a mismatch), managed-field summary grouped by owner. Table-tested. (`bowties-core/src/managed_fields/` (new), `layout/state.rs` if effective selections are added there)
- [x] T4 Core: `reconcile_reread` takes expectations and sets `group` (Unmanaged / ManagedCompatible / Mismatch) and `hidden` per change. (`bowties-core/src/reread/mod.rs`)
- [x] T5 Core + backend: `LayoutState.revision` bumped by every mutator (per-mutator test); one write helper replaces the raw `layout_state.write()` sites and emits a coalesced `layout-state-changed { revision }` after releasing the lock. (`bowties-core/src/layout/state.rs`, `app/src-tauri/src/state.rs` or a sibling helper, the 7 command/backend files with raw writes + tests)
- [x] T6 Backend: node-mode selection deltas reach the effective view; `get_layout_mismatches` and `get_managed_fields` IPC; the re-read passes expectations to `reconcile_reread` and returns `group` / `hidden`. (`commands/reread.rs` or `reread/mod.rs`, `commands/layout_drafts.rs`, `lib.rs` + tests)
- [x] T7 Frontend API, store, owner, facade: `api/reread.ts` wrappers and `MismatchDto` / `ManagedFieldSummaryDto`; `mismatchesStore`; `mismatchRefreshOrchestrator` (debounced full draft push through a general `syncLayoutDraftsToBackend`, serialized and latest-wins, `layout-state-changed` listener, lifecycle participant); `effectiveLayoutStore.mismatchesForNode` / `mismatchesForChannel` / `mismatchAt`, exported through `$lib/layout`; `nodeRereadStore` result carries the mismatch count. (`api/reread.ts`, `api/layout.ts`, `stores/mismatches.svelte.ts` (new), `orchestration/mismatchRefreshOrchestrator.ts` (new), `facilityOrchestrator.ts` (`syncDraftsForComposition` delegates), `layoutLifecycleOrchestrator.ts`, `layout/effectiveLayoutStore.svelte.ts`, `layout/index.ts`, `stores/nodeReread.svelte.ts`, `nodeRereadOrchestrator.ts` + tests, `facadeBoundary.test.ts`)
- [x] T8 Components: `NodeOverview` mismatch list and "Managed by Bowties" list; `NodeEntry` persistent marker and "1 mismatch" brief result; `ChannelRow` "Doesn't match the board"; `TreeLeafRow` mismatch chip. Fluent tokens and shared `Button` per the UI conventions. (`NodeOverview.svelte`, `NodeEntry.svelte`, `ChannelRow.svelte`, `TreeLeafRow.svelte`, `+page.svelte` / `ChannelsPanel.svelte` wiring + tests)
- [x] T9 Validation: complete runner (`app/run-all-tests.ps1`), `svelte-check` (no new errors), changed-file set matches, running-app check (a BOD-style line changed on the node to a value its style forbids: overview, row marker, ChannelRow, field chip, reopen; an allowed change listed as managed; the picker with an out-of-set value).
  - [x] Complete runner, 2026-12-19: 3472 passed, 0 failed (Vitest 2122, bowties-core 703, tauri-backend 186, lcc-rs 461).
  - [x] `svelte-check`: 112 errors, all already present. The fixture loader's five new `node:*` errors were fixed by loading through `import.meta.glob`.
  - [x] Changed-file set matches the slice:
    - core: `profile/constraint_state.rs`, `managed_fields/`, `layout/state.rs`, `reread/mod.rs`, `lib.rs`, `profile/mod.rs`, `tests/constraint_state_fixtures.rs` and fixtures;
    - backend: `layout_access.rs`, `state.rs`, `lib.rs`, `reread/mod.rs`, `commands/{reread,bowties,cdi,layout_capture,layout_drafts,sync_panel}.rs` (write sites only for the last five), `signaling/mod.rs`;
    - frontend: `api/reread.ts`, `types/connectorProfile.ts`, `utils/connectorConstraints.ts`, the `mismatches` and `nodeReread` stores, the `mismatchRefresh`, `facility`, `layoutLifecycle` and `nodeReread` orchestrators, `effectiveLayoutStore`, `layout/index.ts`, `NodeOverview`, `NodeEntry`, `ConfigSidebar`, `ChannelRow`, `ChannelsPanel`, `TreeLeafRow`, `+page.svelte`, and their tests (plus one `vi.mock` fixture in `facilityDiagramOrchestrator.test.ts`);
    - docs and the IPC contract.
    No formatter ran.
  - [x] Running-app check: passed (user, 2026-12-20), after the silent-repair fix below. No mockup; the reference is the [UI conventions](#ui-conventions-all-slices).
- Implementation notes:
  - **Classification.** The re-read classifies changes from `check_expectations(&expectations, &fresh_tree)`, so it judges value-or-label exactly as the mismatch list does. A managed field missing from the fresh read is a Mismatch.
  - **IPC shape.** `MismatchDto.elementPath` is the tree leaf path (`seg:N/elem:N…`), not the named path S4's change DTO uses.
  - **Revision bumps** are conservative: a no-op mutator call or a `*_mut()` access still bumps, and the refresh owner coalesces.
  - **Write guard.** The write helper is an RAII guard rather than a closure, because two `cdi.rs` sites hold the lock across `.await`.
  - **Managed summaries** load on demand through a store hook (see `aiwiki/architecture-health.md`).
  - **Overview.** The overview's mismatch table reuses `describeChangedField`, and "Managed by Bowties" shows each owner's name, kind and field count.
  - **Marker colour.** Mismatch markers use `--fluent-warningGlyph`, distinct from the amber unsaved dot.
  - **Refactor** removed the dead `DaughterboardView.validityRules` fallback.
  - **Evidence.** Workers wrote some tests together with their code; the RED results for those were recorded by mutation checks.
  - **Running-app finding, 2026-12-19: silent connector repair.** The first running-app check found that a forbidden value read from the node (BOD line, Output Function Steady) showed "1 mismatch" and then cleared. Cause: spec 014's `recomputeConnectorCompatibility` staged the first allowed value as a draft on every tree reload, config read and field edit, and that draft carried the expected value. Fix (user chose option A): the repair, now the private `repairConnectorCompatibility`, runs only on a daughterboard selection change. Every other trigger calls `refreshConnectorCompatibilityWarnings`, which updates warnings and never clears or stages drafts. Accepted consequence: the first capture of a node with a board already selected no longer auto-repairs, and its forbidden values show as mismatches. Runner after the fix: 3475 passed, 0 failed; `svelte-check` 112 (already present).

### S7: Resolve channel mismatches and document the rule [AFK]

**Intent**: A channel mismatch can be fixed with Restore, fixed by unbinding the channel, or left in place. The user docs explain the rule.
**Boundary**: Component → Orchestrator → Store
**Blocked by**: S6
**Status**: done

**Acceptance criteria**:
- [ ] Restore Bowties' values turns the mismatch into a Pending Change in the Sync Panel. After Apply writes it, nothing remains and no clean-up step is needed.
- [ ] Unbinding the channel so Bowties now expects the node's value clears the mismatch.
- [ ] Leaving a mismatch unresolved keeps the warning.
- [ ] Restore is disabled with the tooltip "Configuration re-read in progress" while a re-read is running.
- [ ] The user docs state the governing rule (the layout is authoritative for managed fields, the node for everything else) and explain the overview, the Re-read Configuration button and how to resolve a mismatch.

**Re-cut note (after S6, 2026-12-19)**:
- **Restore value.** `MismatchDto.restoreValue` is the value to stage. It is null for NotIn and fieldMissing, and `resolutions` already says whether Restore applies. Restore stages a config draft at the mismatch's `space` / `offset` (or the leaf at `elementPath`); the debounced draft push then clears the mismatch by itself.
- **"Unbinding the channel".** Today the only styled channels are hardware-owned BOD detector inputs, created by the daughterboard selection. They have no unbind action: "change the setup" means changing the slot's daughterboard selection, which removes the style rules from the projection. Confirm the wording of US3-4 and FR-020 for hardware-owned channels when tasking.
- **Disabled tooltip.** For "Restore disabled while a re-read runs", read `nodeRereadStore.anyReading`, as Sync Panel Apply does.

**Open question (from S6 D3)**: where Restore lives, including on the field row's mismatch chip (S6 shows the chip through `effectiveLayoutStore.mismatchAt` with no Restore). Decide when S7 is tasked.

**Tasking decisions (2026-12-20)**:
- **Restore is a config draft.** Following ADR-0012 (every edit is a draft until Save), Restore stages the expected value through `configEditor.applyEdit` (`editKeyForLeaf`), as a hand edit does. Save promotes it to a Pending Change row (`stageConfigDraftsAsPendingChanges`), the Sync Panel lists it, and Apply writes it with the existing writer. The draft carries the expected value, so `derive_mismatches` stops reporting the mismatch as soon as the debounced draft push lands (S6). The field row shows the usual amber unsaved dot. Discard drops the draft and the mismatch returns. The acceptance criterion "turns the mismatch into a Pending Change" is read as: an unsaved edit, which becomes a Pending Change at Save.
- **One owner.** `mismatchResolutionOrchestrator.restoreMismatch(mismatch)` (new, `app/src/lib/orchestration/`) owns Restore: it refuses while `nodeRereadStore.anyReading` is true, finds the leaf (`elementPath`, or `space` / `offset`), parses `restoreValue` for the leaf's type, and stages the draft. It never runs from tree reloads or config reads (spec 014's repair constraint, S6 finding). It parses `restoreValue` with a shared util, not a new local variant: if leaf-typed parsing is needed, lift the private `toTreeConfigValue` out of `connectorSelectionOrchestrator.ts` into `utils/` and use it from both.
- **Where Restore lives.** The overview's mismatch list has a Restore button on each row that offers `restore`, and the field row's mismatch chip gets a `subtle` Restore. Both call the one orchestrator method. ChannelRow keeps its warning only: the Railroad panel shows no config fields.
- **Disabled while re-reading.** Both Restore buttons read `nodeRereadStore.anyReading`: disabled, with the tooltip "Configuration re-read in progress" (the same rule and string as Sync Panel Apply).
- **Change the setup / leave.** For today's channels (hardware-owned BOD inputs), "change the setup" means changing the connector's daughterboard selection. US3-4 and FR-020 say "unbind the channel", and for these channels that means the selection. The overview row shows this as a hint when `changeSetup` is offered, with no button. A mismatch without `restore` (NotIn, or a missing field) shows only the hint. Leaving a mismatch needs no action: the warning stays (S6 already shows it).

**Complexity**: M. **User stories**: 3 (US3-3, US3-4), 4 (resolutions on the overview), FR-004a, FR-019 to FR-021, SC-005.

**Tasks**:
- [x] T1 Integration test (route, Vitest, IPC mocked, `page.route.test.ts`): with one channel mismatch (`restoreValue` set, `resolutions` includes `restore`), pressing Restore on the overview stages a draft with the expected value: the Save toolbar shows unsaved, the field row shows the amber dot, and after the draft push the refetched (empty) mismatch set clears the overview list, the sidebar marker, the ChannelRow warning and the field chip. While a re-read runs, Restore is disabled with the tooltip "Configuration re-read in progress". A mismatch without `restore` shows no Restore button and shows the change-the-setup hint.
- [x] T2 Util (if needed): lift leaf-typed value parsing (`toTreeConfigValue`) from `connectorSelectionOrchestrator.ts` into `utils/` with unit tests; the connector orchestrator uses it. (`utils/` (an existing value helper file or a new one), `connectorSelectionOrchestrator.ts` + tests)
- [x] T3 Orchestrator: `mismatchResolutionOrchestrator.restoreMismatch(mismatch)`: stages the draft through `configEditor.applyEdit`; no-op while `anyReading`; no-op when the mismatch has no `restore` or its leaf is missing. (`orchestration/mismatchResolutionOrchestrator.ts` (new) + test)
- [x] T4 Components: the `NodeOverview` mismatch row gets a Restore button (`secondary`) and the change-the-setup hint; the `TreeLeafRow` mismatch chip gets a `subtle` Restore; both are disabled with the tooltip while re-reading. They emit or call the one orchestrator method. `mismatchAt` exposes what the chip needs (`resolutions`, `restoreValue`). (`NodeOverview.svelte`, `TreeLeafRow.svelte`, `+page.svelte` wiring, `effectiveLayoutStore.svelte.ts` if `mismatchAt` widens + tests)
- [x] T5 User docs: a section in `docs/user/using.md` covering the governing rule (the layout is authoritative for managed fields, the node for everything else), the node overview, the Re-read Configuration button, and how to resolve a mismatch (Restore then Save and Apply, change the daughterboard selection, or leave it).
- [x] T6 Validation: complete runner (`app/run-all-tests.ps1`), `svelte-check` (no new errors, 112 already present), the changed-file set matches the baseline-relative slice, and a running-app check: a BOD line with a forbidden value; Restore from the overview and from the field chip; Save; Sync Panel lists it; Apply; re-read shows nothing remaining; Restore disabled during a re-read; daughterboard selection change clears the mismatch.
  - [x] Complete runner, 2026-12-20: 3491 passed, 0 failed (Vitest 2141, bowties-core 703, tauri-backend 186, lcc-rs 461).
  - [x] `svelte-check --threshold error`: 0 errors, 2 warnings; no slice file reported.
  - [x] Changed-file set matches the slice:
    - frontend: `utils/editKey.ts` (`parseLeafValue`), `utils/rereadEligibility.ts` (`REREAD_IN_PROGRESS_MESSAGE`), `orchestration/mismatchResolutionOrchestrator.ts` (new), `connectorSelectionOrchestrator.ts` (uses `parseLeafValue`), `layout/effectiveLayoutStore.svelte.ts` (`mismatchAt` widened), `NodeOverview`, `TreeLeafRow`, `SyncPanel` (shared tooltip constant only), `+page.svelte`, and their tests (plus `layout/mismatchFacade.test.ts` for the widened `mismatchAt`);
    - docs: `docs/user/using.md`, ADR-0004 2026-12-20 amendment, `aiwiki/{owners,seams,flows}.md`.
    No formatter ran.
  - [x] Running-app check: passed (user, 2026-12-20), after the font and summary-on-Save fixes below. No mockup; the reference is the [UI conventions](#ui-conventions-all-slices).
- Implementation notes:
  - **Evidence.** B2 (disabled while re-reading, the hint without Restore) was written with B1's code, so it has no recorded RED run. A mutation check (`disabled={false}`, hint removed) failed both NodeOverview tests, and the file was restored byte-identical.
  - **Hint by owner.** The change-the-setup hint shows only for a channel-owned mismatch that offers `changeSetup`. Facility mismatches (S8) get their own wording.
  - **Route test.** `effectiveNodeStore.isDirty` is already true in the S6 overview fixture (one unsaved new node), so the route test asserts unsaved state through `dirtyBreakdown.configChanges`. The Save toolbar, ChannelRow and field row are not rendered in `page.route.test.ts`; their Restore and clearing behavior is covered by the component tests.
  - **No origin.** `PendingChangeOrigin` is facility-only, so Restore stages a draft with no origin, like a hand edit.
  - **Running-app finding, 2026-12-20: font size.** The mismatch section used a larger font, because the overview set the 14px body size on each section and the S6 mismatch section had none. The body size (`--fluent-fontSizeBase300`) is now set once on `.node-overview`, and the per-section copies are gone.
  - **Running-app finding, 2026-12-20: summary after Save.** After Restore and Save, the overview still listed "1 changed on the node" with a value the board no longer had. Discard already cleared the change summary (`layoutEditParticipants.capturedChanges`), but Save did not. User decision: Save and Discard both remove the change summary, and mismatches keep showing while they hold. `saveLayoutOrchestrated` now calls `nodeRereadStore.clearChangedResults()` with `capturedChangesStore.clear()` on success (`saveLayoutOrchestrator.test.ts`, RED then GREEN). FR-028a and the user docs are updated.

### S8: Facility mismatches [HITL]

**Intent**: A facility field drifted on the node shows on the facility card, the overview and the row, and can be restored or the facility edited.
**Boundary**: Orchestrator (editor `startEdit`) → API → Backend command → Backend domain (core)
**Blocked by**: S6
**Status**: done

**Acceptance criteria**:
- [ ] A drifted ABS or Panel field shows on the FacilityCard, in the overview's mismatch list and as the row marker.
- [ ] Restore stages Pending Changes tied to the facility. "Edit facility" opens the facility editor.
- [ ] No "accept the node's value" choice is offered for a facility field.
- [ ] A drifted claimed row or mast still produces the original expectation, so the mismatch does not disappear.
- [ ] A facility that cannot be compiled shows a "can't check" notice on the overview instead of silently showing no mismatches.
- [ ] Opening the ABS and Panel editors shows exactly what it showed before.
- [ ] The overview's "Managed by Bowties" list names the owning facilities.
- [ ] Facility Status does not change.

**Architecture note** *(HITL: new owner)*: This adds `compile_saved_facility` in core as the single owner of the mapping from a facility record and its bindings to the values it produces. It does no allocation or release and detects no outside owners, so drift cannot erase the expectations (F1, F2). The ABS and Panel editors' `startEdit` moves onto it. Storing the produced values was rejected (ADR-0004 extension).

**Re-cut note (after S7, 2026-12-20)**: facility Restore goes through the S7 owner, `mismatchResolutionOrchestrator.restoreMismatch`, which can pass the facility as the draft's `PendingChangeOrigin` (`{ facilityId }`) so the Pending Change is tied to the facility. Do not add a second Restore path. `NodeOverview` shows the change-the-setup hint only for channel owners: add the facility wording ("Edit facility") there. `REREAD_IN_PROGRESS_MESSAGE` (`utils/rereadEligibility.ts`) is the tooltip string to reuse.

**Re-cut at tasking (2026-12-20)**:
- Panels render on `Panel/PanelCard.svelte`, not `FacilityCard`. "Shows on the facility card" means FacilityCard for ABS and PanelCard for Panel.
- Every ABS and Panel compile issue empties all edits, including issues from drift on unrelated slots (an outside Logic slot with an undefined Function, an outside row on a panel pin). F2 covers those as well as drift on the facility's own fields.
- The Panel lamp pin is not stored: it is the row's Lamp Selection (ADR-0013 2026-11-25). See D4.
- Acceptance changes: criterion 4 is narrowed for the lamp pin (D4); criteria 9 and 10 are new (D4, and the pin-clash warning the user added).

**Acceptance criteria (re-cut 2026-12-20; supersedes the list above)**:
- [x] 1. A drifted ABS or Panel field shows on the facility's card (FacilityCard for ABS, PanelCard for Panel), in the overview's mismatch list and as the row marker.
- [x] 2. Restore stages a draft tied to the facility (`origin: { facilityId }`), which Save turns into Pending Changes. "Edit facility" opens the facility's editor.
- [x] 3. No "accept the node's value" choice is offered for a facility field.
- [x] 4. A drifted claimed row or mast still produces the original expectation for every field the facility produces. Drift elsewhere on the board (an outside Logic slot, an outside row) does not hide it.
- [x] 5. A facility that cannot be compiled shows a "can't check" notice on the overview and on its card, instead of silently showing no mismatches.
- [x] 6. Opening the ABS and Panel editors shows exactly what it showed before.
- [x] 7. The overview's "Managed by Bowties" list names the owning facilities.
- [x] 8. Facility Status does not change.
- [x] 9. A Panel lamp's pin belongs to the node. A pin changed outside Bowties is an ordinary change (listed in the summary, shown on the PanelCard, kept by Save), never a mismatch.
- [x] 10. A PanelCard warns when one of its lamp pins clashes with another owner on the board (a mast output, another lamp or an outside Direct Lamp row), whatever made the change. The warning is not a mismatch, does not change Facility Status, and does not affect the facility check.

**HITL decisions (approved 2026-12-20)**:
- **D1 (A) Plan and emit.** `compile_block_signals` and `compile_panel` are split into a plan stage (signal derivation against facts, free-slot pick, `plan_logic_placement`, binding and owner checks, in-use and claimed checks, release and reset; for Panel the row allocator and the `check_lamp` owner checks) and a pure emit stage (typed emit input → `NodeConfigEdit`s). Proposal compile = plan, then emit, then the release edits, so its output is unchanged (parity on the existing compiler fixtures). `compile_saved_facility` runs emit over the saved record, resources, Logic placement and `lampRow` rows. The emit input has no field for slot flags, output owners, Logic Function values or hardware evidence.
  - Legitimate inputs: the record, the bindings, this facility's Logic placement, the block-channel occupancy events, and the mast set-aspect events and Link Address (read and never written at their own path).
  - "Can't check" reasons: a missing occupancy event or block channel; an unread aspect event or Link Address, or a node with no tree; an inconsistent record (a signal without resources or wiring, a group missing from the placement, a lamp not bound to `lampRow`, unsupported scope). Outside owners and slots in use are proposal issues only. A CDI path that does not resolve is `FieldMissing` (S9).
- **D2 (A) One mapping owner.** Core owns the mapping from a saved record and its bindings to compile input. `compile_saved_facility` calls it, and a seed IPC calls it for the editors' `startEdit` after the existing draft sync. The seed reads the full effective view, so the editors show what they show today. Panel `startEdit` becomes async with a stale-response guard. `previewRequestFromRecord` shrinks or goes, and `facilityDiagramOrchestrator` moves onto the same mapping, so no second copy is left.
- **D3 (A) One check result.** One layout-level expectation source returns the channel and facility expectations plus `unchecked: [{ facilityId, name, nodeKeys, reason }]`. `derive_layout_mismatches`, `managed_field_summary` and `reconcile_reread` all read it. `get_layout_mismatches` returns `{ mismatches, unchecked }` under one revision, and `MismatchDto` is unchanged. `mismatchesStore` holds both, and `mismatchRefreshOrchestrator` stays the only caller and writer. Facade: `mismatchesForFacility`, `uncheckedForNode`, `uncheckedForFacility`. An unchecked facility is reported against the nodes its saved inputs name (ABS: the saved resources' nodes and placement boards; Panel: the `lampRow` binding nodes). The card shows the notice too. A Block Indicator produces no config fields and is never unchecked.
- **D4 (B) The lamp pin is a node-read input.** The saved compile declares the paths it reads from the node. No expectation is ever derived from a path it reads, because such an expectation turns into "accept" on Save. The Panel Lamp Selection gets no facility expectation and is left out of the saved compile's pin checks, so one drifted pin cannot empty the panel's other expectations. Lamp On, Lamp Off and Lamp Description keep Fixed expectations. The ABS mast's Lamp Selection comes from the stored `signalLccRgOutputs` outputs and keeps a Fixed expectation. Rejected: an intent view (saved, then Pending Changes, then drafts, without captured), because Save commits the captured pin and the mismatch would vanish; persisting the pin in `lampRow` (reverses ADR-0013, and the user wants pin changes outside Bowties accepted).
- **Pin-clash warning (user addition).** Core computes each Panel's pin clashes from the board's output owners, using the plan stage's owner check (the logic behind `check_lamp`'s DuplicatePin, PinOwnedElsewhere and PinOutsideNotReleased), not a new frontend derivation. The clashes travel in the same check result as `pinClashes: [{ facilityId, entryId, nodeKey, pin, owner }]`, read through `effectiveLayoutStore.pinClashesForFacility`, and are shown on the PanelCard. They are separate from the expectations, so the D1/F2 rule (no owner facts in expectations) still holds.

**Mid-slice decision (approved 2026-12-20)**:
- **D5 (A) One lenient claimant scan.** The Panel owner check cannot see a clash already on the board: `signal_outputs_from_configuration` keeps one owner per pin and fails on a second, so the board becomes Invalid with no outputs and `check_lamp` reports BoardUnavailable. Fix at the root: `signaling/outputs.rs` gets `output_claimants(tree)` (every claimant per pin), and `signal_outputs_from_configuration` becomes a strict wrapper over it with the same Ok/Err results and messages, so the proposal, wiring facts and both composers are unchanged. The owner classification inside `check_lamp` is extracted, and the plan stage and the warning both use it. `owning_facility` is extracted from `attribute_output_facilities`. `panel_pin_clashes(layout)` (in `facility_check/panel.rs`) fills `LayoutCheck.pin_clashes`. No profiles are needed: a panel's `lampRow` binding gates which boards are checked (structural gate; record it in the ADR-0013 note). Rejected: profiles passed into the core check (it still cannot see existing clashes); a separate clash helper (a second owner derivation); computing the clashes in the backend (splits the check result, against D3). `bowties-core/src/signaling/outputs.rs` joins the expected surface.

**Complexity**: XL. **User stories**: 3 (facility mismatches), FR-011 to FR-022, FR-029, SC-005.

**Expected surface**: core `signaling/compiler.rs`, `panel/compiler.rs`, a new saved-facility module (`bowties-core/src/facility_check/` or beside the compilers), `managed_fields/mod.rs`, `reread/mod.rs`, and core tests; backend `reread/mod.rs`, `commands/reread.rs`, `signaling/compose.rs`, `panel/mod.rs`, a seed command, `lib.rs`; frontend `api/reread.ts`, a seed API wrapper, `stores/mismatches.svelte.ts`, `mismatchRefreshOrchestrator`, `layout/effectiveLayoutStore.svelte.ts`, `layout/index.ts`, `mismatchResolutionOrchestrator`, `blockSignalsEditorOrchestrator`, `panelEditorOrchestrator`, `facilityDiagramOrchestrator`, `utils/blockSignalsPreviewRequest.ts`, `NodeOverview`, `NodeEntry`, `FacilityCard`, `Panel/PanelCard`, `+page.svelte` wiring, and their tests; docs (ADR-0004 amendment, ADR-0013 note, aiwiki, user docs, IPC contract, quickstart step 8).

**Tasks**:
- [x] T1 Integration test (route, Vitest, IPC mocked, `page.route.test.ts`): with `get_layout_mismatches` returning one ABS facility mismatch and one unchecked Panel facility on the selected node, the overview lists the facility mismatch with Restore and "Edit facility" and no accept choice; shows the can't-check notice naming the Panel; "Managed by Bowties" names both facilities; the sidebar row keeps its marker. Restore stages a draft with `origin: { facilityId }`. Facility Status is unchanged.
- [x] T2 Core: split `compile_block_signals` into plan and emit; proposal output is unchanged (existing `block_signals_compiler.rs` fixtures green, plus an emit-level test). (`bowties-core/src/signaling/compiler.rs` + tests)
- [x] T3 Core: split `compile_panel` into plan and emit; proposal output unchanged; the emit result declares node-read paths (Lamp Selection). (`bowties-core/src/panel/compiler.rs` + tests)
- [x] T4 Core: saved-facility compile input mapping (record + effective channels → ABS line and wiring / Panel entries with a pin resolver) and `compile_saved_facility` (produced edits, node-read paths, typed can't-check reasons). Tests: equality with the editors' previous rebuild for ABS and Panel; a drifted own mast field, an outside Logic slot with an undefined Function and an outside row on a panel pin still give the original edits; a drifted pin gives no pin expectation and leaves the panel's other edits intact.
- [x] T5 Core: layout expectation source (channels + facilities + unchecked); `derive_layout_mismatches` returns mismatches and unchecked; `managed_field_summary` includes facility owners; `reconcile_reread` reads the same source (a non-compiling facility's fields are never classified Unmanaged); Panel pin clashes computed from the plan-stage owner check. (`managed_fields/mod.rs`, `reread/mod.rs`, panel module + tests)
- [x] T6 Backend: `get_layout_mismatches` returns `{ mismatches, unchecked, pinClashes }`; the seed IPC for editors; `compose.rs` and `panel/mod.rs` use the split compilers. (`app/src-tauri/src/reread/mod.rs`, `commands/reread.rs`, `signaling/compose.rs`, `panel/mod.rs`, `lib.rs` + tests)
- [x] T7 Frontend data: API types and wrappers; `mismatchesStore` holds the check result under one revision; `mismatchRefreshOrchestrator` fetch shape; facade `mismatchesForFacility`, `uncheckedForNode`, `uncheckedForFacility`, `pinClashesForFacility` via `$lib/layout`; `restoreMismatch` passes `{ facilityId }` for a facility owner. (+ tests, `facadeBoundary.test.ts`)
- [x] T8 Frontend editors: ABS and Panel `startEdit` seed from the core mapping (Panel async with a stale-response guard); `facilityDiagramOrchestrator` uses the same mapping; `previewRequestFromRecord` shrinks or goes. Existing editor tests keep showing the same draft. (+ tests)
- [x] T9 Components: `NodeOverview` facility rows (Restore, "Edit facility", no accept), can't-check notice, facility owners in "Managed by Bowties"; `NodeEntry` marker also for unchecked facilities; `FacilityCard` and `PanelCard` mismatch warning, can't-check notice, PanelCard pin-clash warning; Facility Status pill unchanged. Fluent tokens and the shared `Button` per the UI conventions. (+ tests)
- [x] T10 Docs: ADR-0004 amendment (plan/emit, can't check, node-read inputs, pin clashes), ADR-0013 dated note (the pin stays node-owned; a clash is a warning), user docs, IPC contract, quickstart step 8 (the "Lamp Selection" example is the ABS mast), aiwiki.
- [x] T11 Validation: complete runner (`app/run-all-tests.ps1`), `svelte-check --threshold error`, the changed-file set matches, and a running-app check: ABS field drifted on the node (card, overview, row, Restore, Edit facility); Panel Lamp On drifted (PanelCard); Panel pin changed (no mismatch, new pin shown, Save keeps it); a pin clash warning; a can't-check facility; editors open unchanged; Facility Status unchanged.
  - [x] Complete runner, 2026-12-20: 3563 passed, 0 failed (Vitest 2175, bowties-core 737, tauri-backend 190, lcc-rs 461).
  - [x] `svelte-check --threshold error`: 0 errors, 2 warnings.
  - [x] Changed-file set matches the slice:
    - core: `signaling/{compiler,emit,detection,outputs,mod}.rs`, `panel/{compiler,emit,mod}.rs`, `facility_check/` (new), `managed_fields/mod.rs`, `lib.rs`, and tests `block_signals_compiler.rs`, `panel_compiler.rs`, `facility_check.rs` (new);
    - backend: `reread/mod.rs`, `commands/{reread,facility_seed (new),mod}.rs`, `signaling/mod.rs` (calls the lifted helpers), `lib.rs`;
    - frontend: `api/{reread,facilitySeed (new)}.ts`, `stores/{mismatches,blockSignalsEditor}.svelte.ts`, the `mismatchRefresh`, `mismatchResolution`, `blockSignalsEditor`, `panelEditor`, `facilityDiagram` and `facilityEditorEntry` (new) orchestrators, `layout/effectiveLayoutStore.svelte.ts`, `NodeOverview`, `NodeEntry`, `ConfigSidebar`, `FacilityCard`, `PanelCard`, `BoardCheckNotice` (new), `+page.svelte`, and their tests (plus `railroadPanelTestSupport.ts` and `facilityMaintenance.integration.test.ts` for the seed IPC mock); `utils/blockSignalsPreviewRequest.ts` and its test removed;
    - docs: ADR-0004 and ADR-0013 dated sections, `docs/user/using.md`, the IPC contract, quickstart step 8, and `aiwiki/{owners,seams,flows,architecture-health}.md`.
    No formatter ran.
  - [x] Running-app check (user, 2026-12-20): the ABS mismatch and the PanelCard pin-clash warning ("Pin 8 is also used by signal mast 1") show as intended; Facility Status stays Wired. Two findings moved to [S8b](#s8b-editors-survive-a-pin-clash-afk): a board with a pin clash loses its pin map in both editors (the ABS editor says the node may be offline), and the editors label boards "model · Node ID" instead of the display name. Both predate S8.
  - Refactor: `BoardCheckNotice.svelte` replaces the copies in the two cards; `LampEmit.pin` is `Option<u32>` (no emit-then-delete); `managed_field_expectations` is private to `managed_fields`.
- Implementation notes:
  - **Plan and emit (T2, T3).** `signaling/emit.rs` (`emit_block_signals`) and `panel/emit.rs` (`emit_panel`, which returns `node_read`) are the pure recipes. The proposal compilers call them after the plan stage; their output is unchanged.
  - **Saved compile (T4).** `bowties_core::facility_check` holds `compile_saved_facility`, `saved_block_signals_input` and `saved_panel_input`. Both mappings are lenient, matching the editors: a signal with no RG binding is left out of the wiring, and a Panel entry with no pin keeps no lamp. `compile_saved_facility` is what reports the gap (`SignalWiringMissing`, `RecordInconsistent`). A Panel entry with no lamp channel is skipped: that is the structural "needs a lamp" status. A Panel lamp with no readable pin keeps its other edits and drops its pin edit.
  - **Lifts.** The detector occupancy-event helpers moved to `signaling/detection.rs`, `saved_signals_from_layout` moved to `facility_check`, and `scope_issues` / `aspect_events_of` were extracted in `compiler.rs`. The app calls the core versions.
  - **Facility expectations (T5).** `managed_fields::layout_expectations` is the one source (channels, then facilities, plus `unchecked`). Facility expectations are Fixed, take their restore value from the produced edit, and skip `node_read` paths, `FreshEventId` edits and leaves with no value yet. Facility mismatches offer Restore, ChangeSetup and Leave (Leave keeps the warning, FR-021); there is no accept resolution for any owner (FR-022). `derive_layout_mismatches` returns `LayoutCheck { mismatches, unchecked }`. `reconcile_reread`'s expectations come from the same source, so a facility field changed on the node is Mismatch or ManagedCompatible, and a drifted Panel pin is Unmanaged.
  - **Unchecked facilities in the re-read summary.** A facility that cannot be checked produces no edits, so its field paths are unknown and its changed fields stay Unmanaged in the summary. There is no per-field marker. The overview's can't-check notice sits beside the summary and covers it (criterion 5).
  - **Cost.** `layout_expectations` recompiles every facility on each call (once per refresh and once per re-read). This is fine at current layout sizes; it is noted in `aiwiki/architecture-health.md`.
  - **Pin clashes (D5).** `signaling/outputs.rs` `output_claimants` is the lenient scan, and `signal_outputs_from_configuration` is its strict wrapper (same errors). `panel/compiler.rs` `classify_pin_claim` is shared by `check_lamp` and `facility_check::panel_pin_clashes`. Clashes are reported per panel lamp: two entries of one panel on one pin give two clashes. `PinClashOwner::OutsideRow` carries only the row number; its description text still comes from the app's `pin_owner`.
  - **Evidence.** In batches 3 and 4 the workers wrote several tests ahead of the code. Every one of those tests without a recorded RED run was then mutation-checked and seen to fail, and the code was restored. In batch 5, the B5c re-read tests passed on their first run, because they pin behavior that switching the source already gave. In batch 6 the B6b owner-kind tests are characterization tests over B6a's general classifier and passed on their first run.

### S8b: Editors survive a pin clash [AFK]

**Intent**: A board with a pin clash stays usable in the ABS and Panel editors, so the clash the PanelCard warns about can be fixed where it is reported. Boards are labelled with their display names.
**Boundary**: Backend domain (core facts) → Backend command → Component
**Blocked by**: S8
**Status**: done

**Origin**: S8 running-app check, 2026-12-20. Both problems predate S8, but S8 accepts pin changes made outside Bowties and warns about clashes, so the editors must be able to show and fix them.

**Decisions (approved 2026-12-20)**:
- **Pin clash (A).** The editors' board facts come from the lenient `output_claimants` scan (D5), not the strict `signal_outputs_from_configuration`. A clashing pin shows in the pin map as used by every claimant, and the board stays usable. The plan stage treats a clashing pin as taken; the user resolves it by moving their own lamp or signal or by releasing the outside owner. "Check that the node is online" is kept only for a board that has really not been read. Prevents: one board-level clash removing a whole board from both editors; the editors, the PanelCard warning and the facility check all derive ownership from one scan.
- **Board names (A).** The editors label boards with the shared frontend display-name rule (`resolveNodeNameForKey`), not the backend's `model · Node ID` string (`signaling/facts.rs`). Prevents: a second copy of the naming rule.

**Acceptance criteria**:
- [x] A Signal LCC with two owners on one pin shows its pin map in the Panel wiring step and the ABS wiring dialog; the clashing pin shows all its claimants.
- [x] Neither editor says the node may be offline for a board that was read but has a clash.
- [x] A new lamp or signal cannot be placed on a clashing pin; moving an existing claimant off it clears the clash after Save.
- [x] Both editors label boards with the display name (user name first), the same as the rest of the app.
- [x] Proposal output for boards without a clash is unchanged (existing compiler fixtures green).

**Complexity**: M. **User stories**: 3 (facility mismatches: fix a clash the PanelCard reports).

**Shape (tasking, 2026-12-20)**:
- `SignalOutput` keeps `owner` and `facility` as the first claimant and gains `contestedBy: [{ owner, facility }]` for the other claimants (empty when there is no clash). `SignalOutput::claimants()` is the one way to read every claimant; every plan-stage ownership check (`held_by_other` in `project_signal_binding`, `classify_pin_claim` in `check_lamp`) goes through it.
- `output_claimants` tells a clash apart from a structural problem (missing segment, unreadable leaf, out-of-range selection, unknown Mast Processing). `signal_hardware_host` builds from it: only a structural problem makes the host Invalid; a clash leaves it Complete with contested outputs. `signal_outputs_from_configuration` (the strict wrapper) is unchanged.
- A contested pin is taken for every claimant: each claimant's editor reports it as in use by the other one(s), so the user moves their own lamp or signal or releases the outside owner.

**Expected surface**: core `signaling/{mod,outputs,facts}.rs`, `signaling/compiler.rs` (issue mapping only if needed), `panel/compiler.rs`, core tests; backend `panel/mod.rs`, `signaling/mod.rs` (facility attribution of contested claimants) + tests; frontend `api/signaling.ts`, `api/panel*.ts`, `components/BlockSignals/{WiringStep.svelte,wiringText.ts}`, `components/Panel/WiringStep.svelte`, the pin-map component they share if any, the editors' board-name source, and their tests; docs (ADR-0013 note, aiwiki, user docs if the pin map wording changes).

**Tasks**:
- [x] T1 Integration test (Vitest, IPC mocked): a Panel editor whose board facts have pin 8 claimed by Direct lamp 8 (this panel) and Mast 1 (an ABS facility) shows the board under its display name with a pin map, and pin 8 names both claimants; the ABS wiring step for the same board shows its pin map, no "Check that the node is online" text, and an in-use issue for pin 8.
- [x] T2 Core: `output_claimants` separates clashes from structural problems; `signal_hardware_host` gives a Complete host with `contestedBy` on a clashing pin and Invalid only for a structural problem; the strict wrapper keeps its errors. (`signaling/{outputs,facts,mod}.rs` + tests)
- [x] T3 Core: the plan stage treats a contested pin as taken for every claimant (ABS `project_signal_binding`, Panel `check_lamp`) through `SignalOutput::claimants()`; proposal output for boards without a clash is unchanged. (`signaling/mod.rs`, `panel/compiler.rs` + tests)
- [x] T4 Backend: facility attribution names the facility of every claimant; Panel `wiring_facts_from_layout` keeps a board with a clash and its pins list every claimant. (`app/src-tauri/src/{signaling,panel}/mod.rs` + tests)
- [x] T5 Frontend: API types; both pin maps show a contested pin as used by every claimant; boards are labelled through `effectiveLayoutStore.boardName` (the shared display-name rule) in both editors. (+ tests)
- [x] T6 Docs: ADR-0013 dated note (a clash keeps the board usable; one claimant reader), aiwiki, user docs.
- [x] T7 Validation: complete runner, `svelte-check --threshold error`, changed-file set, running-app check (the S8 clash: both editors show the board by name with its pin map; moving one claimant off pin 8 and saving clears the PanelCard warning).
  - [x] Complete runner, 2026-12-20: 3572 passed, 0 failed (Vitest 2178, bowties-core 742, tauri-backend 191, lcc-rs 461).
  - [x] `svelte-check --threshold error`: 0 errors, 2 warnings (existing).
  - [x] Changed-file set matches: core `signaling/{mod,outputs,facts,slots}.rs`, `panel/compiler.rs` and tests; backend `panel/mod.rs`; frontend `api/{signaling,panels}.ts`, `utils/pinClaimants.ts` (new), both WiringSteps, `wiringText.ts`, `SignalLcc/pinClash.integration.test.ts` (new) and fixtures; docs ADR-0013 note, aiwiki, user docs. No formatter ran.
  - [x] Running-app check (user, 2026-12-20): both editors show the clashing board by name with its pin map, and the "online" message is gone. Finding moved to [S8c](#s8c-the-editor-shows-the-cards-warnings-hitl): neither editor shows the warning the card shows. The Panel step marks the lamp's own contested pin "This block" and checks conflicts only on Done; the ABS step shows the saved lamps (by design, D4) without saying the board differs, and Done silently puts them back. "Moving a claimant off pin 8 clears the warning after Save" is rechecked in S8c.
- Implementation notes:
  - Board names use `signalLccName` (the existing picker rule, already used by the ABS step), not `effectiveLayoutStore.boardName`, so the two editors and their pickers agree. The two frontend name rules are recorded in `aiwiki/architecture-health.md`.
  - Refactor removed the dead Panel wiring-facts `name` field (Rust and TS).
  - `signal_outputs_from_configuration` (strict) now has no production caller; only tests use it.

### S8c: The editor shows the card's warnings [HITL]

**Intent**: Whatever the facility card warns about also shows in the facility's editor, and Done says which board values it will put back, so an outside change is never overwritten silently.
**Boundary**: Layout facade → Component (shared warnings) → Orchestrator (editor checks) → Backend (compose result)
**Blocked by**: S8b
**Status**: done

**Origin**: S8b running-app check, 2026-12-20. The user's rule: "When we have a message about a warning in the facility card, I expect to see the issue show up in the edit dialog." Approved direction (B, 2026-12-20): one facility warning list read by the card and both editors, a Done note naming board values Done changes back, and the Panel wiring step running the existing lamp check live. Rejected: per-editor patches (A; the rule is not enforced); a "use the board's pins" action for ABS lamps (C; reverses D4, and an outside change can move one aspect's lamp only, which a red/green binding cannot hold; capture as an idea if wanted).

**Acceptance criteria**:
- [x] One facility warning list (mismatches, pin clashes, can't check) is read by the FacilityCard, the PanelCard and both editors through the same facade calls, and drawn by one shared component.
- [x] In the editors each warning says what is on the board and what Done does with it (for example "On the board, B3 East's mast uses #8. Done puts back #10.").
- [x] Before Done, an editor lists the board values Done changes back (Done's edits compared with the board's current values). No list when nothing on the board is changed back.
- [x] The Panel wiring step shows a lamp blocked by a pin clash as soon as the step loads, from the same core check Done runs; the lamp's own contested pin shows its other claimants.
- [x] In the ABS pin map, this facility's own mast on a pin is named by its signal, not by the facility.
- [x] Moving one claimant off a clashing pin and saving clears the card's warning (S8b recheck).

**HITL decisions (approved 2026-12-20)**:
- **D1 (A) One typed list, one wording, one component.** The facade's `facilityWarnings(facilityId)` returns a discriminated union (`mismatch` with nodeKey, space, address, label, board value, saved value, restorable, part name; `pinClash` with entryId, nodeKey, pin, pin label, claimant; `unchecked` with reason and detail), built from the existing three filters and the label chain NodeOverview uses. `utils/facilityWarningText.ts` is the only wording (card form, and editor form with the Done outcome). `Facilities/FacilityWarningList.svelte` renders it in FacilityCard, PanelCard and both editors, replacing `BoardCheckNotice` and PanelCard `clashText`. A facility expectation carries a domain `partId` (signalId / entryId) when core does not already say which part produced it; the facade names it from the record. Rejected: the component calling the filters and wording inline (wrong layer; no forcing function for new kinds).
- **D2 (A) Done's outcome is a join, not a comparison.** The editors keep the dry-run edits beside the issues (session state). `utils/boardOverwrites.ts` joins this facility's mismatches with the edits on (nodeKey, space, address): an edit equal to `restoreValue` "puts back", any other "changes to". The leaf-value parsing `restoreMismatch` uses is reused, not copied. An unchecked facility's editor warning says Done may change values set outside Bowties. Rejected: comparing every edit with the board (cannot tell back from new); compose returning a revert list (a second channel for mismatch data, against S8 D3).
- **D3 (A) The live check is the Done check.** One shared check sequence beside `syncDraftsForComposition` (sync, compose dry-run, generation guard, accept issues and edits), used by the ABS `refreshCheck` and a new Panel `refreshCheck` (on entering the wiring step and after each change). The Panel's Done is disabled while issues exist. The Panel pin map shows the lamp's own contested pin as "This block · also used by …" in the conflict state; the ABS pin map names this facility's own mast by its signal. Rejected: an issues-only command (two entry points that can drift; no edits for D2).

**Complexity**: L. **User stories**: 3 (facility mismatches), FR-016 to FR-021.

**Expected surface**: core `managed_fields/mod.rs`, `facility_check/` (part attribution, only if missing) + tests; backend `reread/mod.rs` DTO + tests; frontend `api/reread.ts`, `layout/effectiveLayoutStore.svelte.ts`, `layout/index.ts`, `utils/{facilityWarningText,boardOverwrites}.ts` (new), the leaf-value parse helper's home, `components/Facilities/{FacilityWarningList (new),BoardCheckNotice (removed),FacilityCard}.svelte`, `Panel/{PanelCard,PanelEditor,WiringStep}.svelte`, `BlockSignals/{BlockSignalsEditor,WiringStep}.svelte` + `wiringText.ts`, `NodeOverview` (label helper), `orchestration/{facilityOrchestrator,blockSignalsEditorOrchestrator,panelEditorOrchestrator}.ts`, `stores/{blockSignalsEditor,panelEditor}.svelte.ts`, and their tests; docs (ADR-0004 and ADR-0013 dated notes, aiwiki seams Consumers, user docs).

**Tasks**:
- [x] T1 Integration test (Vitest, IPC mocked, `SignalLcc/pinClash.integration.test.ts` or beside it): with a facility mismatch (ABS mast lamp on #8, saved #10) and a Panel pin clash on #8, the FacilityCard and the ABS editor show the same warning, the ABS editor says "Done puts back #10" and lists it before Done; the PanelCard and the Panel editor show the same clash, the Panel wiring step shows B4's own pin 8 as also used by the mast, the lamp blocked on load, and Done disabled.
- [x] T2 Core/backend: facility expectations carry the producing part (signalId / entryId) if not already; `OwnerDto` facility variant carries `partId`. (+ tests)
- [x] T3 Frontend data: facade `facilityWarnings`; `utils/facilityWarningText.ts`; `utils/boardOverwrites.ts` (reusing the restore parser); `facadeBoundary` passes. (+ unit tests)
- [x] T4 Component: `FacilityWarningList.svelte` (compact card form, editor form); FacilityCard and PanelCard use it; `BoardCheckNotice` and `clashText` removed; NodeOverview mismatch labels via the shared helper. (+ tests)
- [x] T5 Editors: shared check sequence; ABS store keeps edits; Panel `refreshCheck`, store `acceptCheck`/`canFinish`; both editors render the list with outcomes and the pre-Done list; Panel own contested pin; ABS own mast named by signal. (+ tests)
- [x] T6 Docs: ADR-0004 dated extension (one facility warning list; Done's outcome is the mismatch/edit join), ADR-0013 note (editor check equals Done check), aiwiki seams Consumers and owners, user docs.
- [x] T7 Validation: complete runner, `svelte-check --threshold error`, changed-file set, running-app check (the S8 clash and the drifted ABS mast: card and editor agree; Done note; Panel Done disabled until the clash is fixed; moving one claimant and saving clears the warning).
  - [x] Complete runner, 2026-12-20: 3615 passed, 0 failed (Vitest 2218, bowties-core 744, tauri-backend 192, lcc-rs 461).
  - [x] `svelte-check --threshold error`: 0 errors, 2 warnings (existing).
  - [x] Changed-file set matches the surface, plus `Facilities/FacilityEditorWarnings.svelte` (new: the editors' shared warning block), `layout/describeChangedField.ts` (new: the label helper lifted from `layout/index.ts`), and test-support mocks for `runFacilityCheck`. No formatter ran.
  - [x] Running-app check (user, 2026-12-20): the Panel editor's "blocked" chip is right. Findings, added below as T8–T11: the ABS warnings show only at the top, with an unreadable field name ("Rule to Aspect.Mast.B3 East (1).Rule.Rule 1.Appearance.Lamp 1.Lamp Selection"); ABS pin #8 reads "Test Panel and Test"; the Panel pin map does not show B4's own pin #8 as selected, nor that it is in conflict; the lamp pane's message is generic. The request to show the board's current ABS pin as selected moved to [S8e](#s8e-signal-lamps-follow-the-board-hitl).
- **Additions (approved 2026-12-20, from the running-app check)**:
  - [x] A warning about one part shows at that part, not at the top: in the ABS editor a ⚠ marker beside each lamp with a warning, and selecting the lamp shows its message; in the Panel editor on the block's row ("blocked" chip) and in its lamp pane. Only warnings about no part (can't check) stay at the top. The list of board values Done changes back sits beside Done.
  - [x] A warning names the field by its role from the emit stage (for example "Stop lamp"), not by its CDI path.
  - [x] In the ABS pin map, a contested pin that this facility's mast uses names that mast by its signal ("B3 East and Test Panel").
  - [x] Both pin maps have a "selected, in conflict" pin state: the selected look plus a solid warning outline, a ⚠ glyph and a sub-label naming the other user, with a legend entry; not colour alone. The Panel's selected block's own contested pin uses it.
  - [x] The Panel lamp pane names the other user in the shared wording ("Pin #8 H2-L is also used by signal mast 1 (Test)").
- [x] T8 Core/backend/facade: emit stages tag each `NodeConfigEdit` with a domain role (ABS: aspect rule and lamp, for example "Stop lamp"; Panel: lamp field) carried like `part_id` to `Expectation`, `OwnerDto` and `mismatchFieldLabel`; ABS own mast on a contested pin named by its signal. (+ tests)
  - Done 2026-12-20: roles "Red lamp · Stop", "Green lamp · Clear", "Unused lamp N · Approach" (ABS, colour from the recipe output, aspect from the rule) and "Lamp pin" / "Lamp On event" / "Lamp Off event" / "Lamp description" (Panel); The role is structured (`FieldRole`), carried `NodeConfigEdit.role` → `Expectation.role` → `OwnerDto` facility `role` → `FacilityWarning.role`, and worded only by `fieldRoleText` (follow-up 2026-12-20, after a later batch parsed the English role to find the lamp). `wiringText.claimantNames(pin, ownSignal)` names the own mast by its signal.
- [x] T9 Shared pin map: `PinGrid` "conflict" state (selected look, solid warning outline, ⚠, sub-label, legend); Panel own contested pin uses it; lamp pane message via `facilityWarningText`. (+ tests)
  - Done 2026-12-20: `PinGrid` 'conflict' state with `subLabel` (selected fill, solid `--fluent-warningGlyph` outline, ⚠ line, legend "Selected · in conflict"); the Panel wiring step's lamp pane shows the facade's pin-clash sentence in place of the generic core text.
- [x] T10 Placement: `FacilityEditorWarnings` splits by `partId`; ABS lamp markers and the selected lamp's messages; Panel row and lamp pane; part-less warnings at the top; the Done list beside Done. (+ tests)
  - Done 2026-12-20: `utils/facilityWarningParts.ts` `splitWarningsByPart`; a warning whose part the editor does not show (a signal removed during the edit) stays at the top, so it is never hidden. ABS: ⚠ beside each warned lamp (lamp from `role.lamp`), the selected signal's warnings under its lamp rows, ⚠ on the signal in the track diagram (`TrackInput.warnedSignalIds`) and its heading; the selected lamp's contested pin in the conflict state. Panel: "⚠ warning" chip for a block with warnings but no blocking issue, the block's warnings in its lamp pane (the clash sentence once), sub-label naming via the facade's pin-clash claimant (a clash made in this session and not yet saved falls back to board names: the Panel pin facts carry no mast number).
- [x] T11 Validation again: complete runner, `svelte-check`, changed-file set, running-app check of the additions.
  - [x] Complete runner, 2026-12-20: 3654 passed, 0 failed (Vitest 2255, bowties-core 745, tauri-backend 193, lcc-rs 461).
  - [x] `svelte-check --threshold error`: 0 errors, 2 warnings (existing).
  - [x] Changed-file set matches the additions' surface, plus `utils/facilityWarningParts.ts` (new), `utils/pinClaimants.test.ts` (new), and the track diagram files (`TrackDiagram.svelte`, `trackGeometry.ts`, `trackInput.ts`; approved extension for the signal ⚠). Refactor pass: one owner each for the "also used by" wording (`pinClaimants.ts`) and for filtering warnings by part (`facilityWarningParts.ts`). No formatter ran.
  - [x] Running-app check of the additions (user, 2026-12-20): the ABS and Panel editors show the new markers, messages, conflict pin and Done list. Findings: (1) ABS pin #8 still read "Test Panel and Test": `claimantNames` named only the pin's first claim by its signal, and on #8 the Panel lamp is listed first; fixed so any claim of this facility's mast is named by its signal (`claimantNames(pin, nameOwn)`, `WiringStep.test.ts` "…when another claimant is listed first…", red then green). (2) The two editors present the same pin facts differently (legend wording, who lines, other-user naming, message style and place): each editor maps the board's pin owners itself, and other-user naming lives in three places. Moved to [S8d](#s8d-one-pin-map-presentation-hitl), approved by the user (option A).
  - [x] Running-app check of the #8 label fix (user, 2026-12-20): pin #8 reads "B3 East and Test Panel".
- Implementation notes:
  - `NodeConfigEdit.part_id` is set by the emit stages (ABS signal ID, Panel entry ID) and carried to `Expectation.part_id` and `OwnerDto` facility `partId`; it is per field, so it is not on `ExpectationOwner`.
  - `facilityOrchestrator.runFacilityCheck(compose, isCurrent)` is the one check sequence; each orchestrator keeps its own generation counter (the ABS one is shared with `finish` and preview).
  - Panel `pinClick` on the selected entry's own pin now always clears it, even when another owner is listed first, so a clash can be fixed from the pin map.
  - A pin-clash claimant mast reads "signal mast N (Facility)" when its facility is known.
  - Evidence: the batch-1 text and join tests were written with their code; every behavior was then mutation-checked and seen to fail. The refactor pass found nothing to change.

### S8d: One pin map presentation [HITL]

**Intent**: The ABS and Panel editors show the same pin facts the same way: one owner-to-pin-view rule, one legend vocabulary, one way to name the other users of a pin, and one style and place for warnings and blocking messages.
**Boundary**: Backend (one pin-owner shape for both editors) → Frontend utils (one pin-view helper) → `PinGrid` and both wiring steps
**Blocked by**: S8c
**Status**: done

**Origin**: S8c running-app check, 2026-12-20. The user: "I noticed that the presentation is different between the panel and ABS editors… Given that it's basically the same pin picker, I want to make sure we're not using duplicate code." Both editors share `SignalLcc/PinGrid` for the look, but each wiring step maps the board's pin owners to state, who line and legend itself, and other-user naming lives in three places (`BlockSignals/wiringText.ts` over `SignalOutputHost` outputs, `Panel/WiringStep.svelte` over `PinFact`, `effectiveLayoutStore.claimantText` over the pin-clash owner). Approved direction (option A, 2026-12-20): unify before S8e, so S8e changes the ABS pin selection once, on the shared rule. Rejected: folding it into S8e (two decisions in one large slice); logging it as an idea (S8e would build on the duplication).

**Observed differences** (screenshots, 2026-12-20): legend ("Selected lamp / This signal / Used by a facility / Used by another signal" vs "This block / Used by another block on this panel / Used by Bowties elsewhere"); an outside pin's line ("Direct lamp 1" vs "Outside Bowties · "B4 …""); a pin used by another facility (signal and lamp "Bt East · Red" vs facility "Test"); a contested pin (joined names vs "This block" plus "⚠ Also used by signal mast 1 (Test)"); the message (orange ⚠ text under the lamps, left pane, vs a red box under the grid, right pane; partly intended: a mismatch does not block Done, a clash does).

**Decisions to bring (HITL)**: the shared pin-owner shape (backend DTO for both editors, with mast or row and the other claimants); one legend vocabulary and what each editor names ("This signal" / "This block", a signal's lamp); whether a pin used by another Bowties facility names the facility or its part (signal and lamp, block); an outside pin's line; one style per severity (warning vs blocking) and one place for part messages in both editors.

**Acceptance criteria**:
- [x] Both pin-map commands and the pin-clash check describe a pin's users with one core record (`PinClaimant`); no layer works out who owns a pin by parsing a display string ("Mast N").
- [x] One frontend helper maps a pin's claimants to its state, who line, sub-label, aria text and legend for both editors; each editor supplies only its context (own facility, own parts, part noun, the selected lamp's pin, pins held in the edit).
- [x] Other users of a pin are named by one rule in both pin maps, the lamp panes, blocking messages and the facility warnings: another facility's part with the facility in parentheses ("B3 East · Red (Test)", "B4 (Test Panel)"), an outside lamp as "Outside Bowties · "description"". No "signal mast" wording.
- [x] One legend table, same wording and order in both editors; each editor shows only the states it can produce ("This signal's other lamp" is ABS only).
- [x] Warnings and blocking messages are drawn by one component with a typed severity, in the selected part's pane under its controls in both editors; part-less messages stay at the top; a blocking clash hides the matching clash warning in both editors.
- [x] Existing pin-choosing behaviour (seat, swap, clear, release, disabled pins) is unchanged.

**HITL decisions (approved 2026-12-20)**:
- **D1 (A) One core pin-claimant record.** Core (`signaling/outputs.rs`, beside `owning_facility`) projects each claim to a tagged `PinClaimant`: `mast { mast, facility?, partId? (signalId), lamp? (red|green) }` or `directLamp { row, facility?, partId? (entryId), description? }`. Both `preview_block_signals` and `panel_wiring_facts` ship `PinFact { output, label, group, claimants }` (first = owner, empty = free); the Tauri `classify_claim` and `PinOwner`/`alsoUsedBy` go; `PinClashOwner` uses the record. The core `SignalOutput` string serialization stays for `ReleaseRequest` and preview diagnostics. The editor relation (own part, sibling, freed own mast) stays in the frontend context because it comes from the draft. Rejected: a frontend adapter over both shapes (B; keeps two classifiers and the string parse).
- **D2 (A) One naming vocabulary.** `utils/pinOwnerText.ts` (absorbs `pinClaimants.ts`) names claimants; `utils/pinView.ts` maps a pin to its view and holds the one legend table. The facade resolves part names (exposed `partNameOf`); `FacilityWarning.pinClash` carries a structured claimant worded through the same module; `claimantText` is removed. Rejected: naming other facilities by facility only (B; two lamps of one facility read alike).
- **D3 (A) One part-message component and one issue-wording owner.** A shared component draws `{ severity: 'blocking' | 'warning', text }` (blocking first, Fluent danger tokens with `role=alert`; warning with `--fluent-warningGlyph`) and owns the clash de-duplication; `utils/wiringIssueText.ts` words ABS `outputInUse` and Panel `pinOwnedElsewhere` through the shared naming. Placement: the selected part's pane, part-less at the top, ABS Done errors beside Done. Rejected: shared colours only (B).

**Complexity**: L. **User stories**: 3 (facility mismatches), FR-016 to FR-021.

**Expected surface**: core `signaling/{outputs,mod}.rs`, `facility_check/panel.rs`, `panel/compiler.rs` (only if the claim relation moves) + tests; backend `app/src-tauri/src/{signaling,panel,reread}/mod.rs` + tests; frontend `api/{signaling,panels,reread}.ts`, `layout/effectiveLayoutStore.svelte.ts`, `layout/index.ts`, `utils/{pinOwnerText,pinView,wiringIssueText}.ts` (new; `pinClaimants.ts` removed), `utils/facilityWarningText.ts`, `components/Facilities/{FacilityEditorWarnings,FacilityPartMessages (new)}.svelte`, `BlockSignals/{WiringStep.svelte,wiringText.ts}`, `Panel/{WiringStep,PanelEditor}.svelte`, `SignalLcc/PinGrid.svelte` (legend input only if needed), `stores/{blockSignalsEditor,panelEditor}.svelte.ts`, `orchestration/{blockSignalsEditorOrchestrator,panelEditorOrchestrator}.ts`, editor test support, and their tests; docs (ADR-0004 dated note, aiwiki seams entry for the pin claimant, owners, user docs if wording changes).

**Tasks**:
- [x] T1 Integration test (Vitest, IPC mocked, beside `SignalLcc/pinClash.integration.test.ts`): an ABS facility (B3 East on mast 1, red on #8) and a Panel (B4 lamp on #8) clash on one board; the ABS pin map names #8's other user "B4 (Test Panel)" and the Panel pin map names it "B3 East · Red (Test)"; both legends use the shared wording; the PanelCard warning, the Panel lamp pane and the ABS lamp pane name the other user the same way; the blocking message sits in the selected part's pane, once.
- [x] T2 Core: `PinClaimant` projection (mast with signal and lamp, direct lamp with entry and description) and `PinClashOwner` using it. (+ Rust tests)
- [x] T3 Backend: both commands ship `PinFact { claimants }`; `classify_claim`/`PinOwner` removed; pin-clash DTO carries the claimant. (+ tests)
- [x] T4 Frontend data: API types; facade part names and structured pin-clash claimant; `utils/pinOwnerText.ts`, `utils/pinView.ts` (legend table), `utils/wiringIssueText.ts`; `claimantText` and `pinClaimants.ts` removed; `facadeBoundary` passes. (+ unit tests)
- [x] T5 Components: shared part-message component; both WiringSteps render through `pinView` and the legend table, messages in the part pane; ABS store and orchestrator read `PinFact`; the "Mast N" regex removed. (+ tests)
- [x] T6 Docs: ADR-0004 dated note (one pin-claimant record; one naming owner; part messages), aiwiki seams entry and owners, user docs.
- [x] T7 Validation: complete runner, `svelte-check --threshold error`, changed-file set, running-app check (both editors on the S8 clash board: same legend, same names, messages in the part pane; seat, swap, clear and release unchanged).
  - [x] Complete runner, 2026-12-20: 3698 passed, 0 failed (Vitest 2295, bowties-core 749, tauri-backend 193, lcc-rs 461).
  - [x] `svelte-check --threshold error`: 0 errors, 2 warnings (existing).
  - [x] Changed-file set matches the surface, plus mechanical `pin_claimants: Vec::new()` in core `signaling/slots.rs` and three core test fixtures, `orchestration/panelEditorOrchestrator.ts` (pin click classifies by claimants), `BlockSignals/BlockSignalsEditor.svelte` (Done error beside Done), and test-support fixtures moved to the new IPC shapes. No formatter ran.
  - [x] Running-app check: passed (user, 2026-12-20). Both editors use the shared legend and name other users the same way; the Panel blocking message shows once, in the lamp pane; the Done list sits beside Done; seat, swap, clear and release unchanged. Findings moved to [S8e](#s8e-signal-lamps-follow-the-board-hitl): the ABS editor still selects the saved pin (#10), not the board's (#8); the Panel names the other user "B3 East (Test)" without "· Red".
- Implementation notes:
  - Deviation (accepted): the ABS preview keeps the core `SignalOutput` per pin and gains an additive `claimants` field instead of becoming `PinFact`; `owner`/`facility`/`contestedBy` stay on the wire for `ReleaseRequest`, preview diagnostics and the core compilers, but the frontend type reads only `claimants` for naming and state.
  - Wording changes: an outside claimant reads "Outside Bowties · Mast 3" / "Outside Bowties · “Yard lamp”" / "Outside Bowties · Direct lamp N"; the ABS in-use issue reads "#4 H2-L is used by …"; a Panel `pinOwnedElsewhere` names the other users (falls back to the core detail).
  - Kept on purpose: an ABS lamp pin held only by an outside owner stays "released" (not a conflict); Panel treats it as a conflict. S8e decides ABS lamp ownership.
  - ABS missing-choice prompts ("Choose a pin for the red lamp") are now drawn as blocking alerts in the Lamps pane with the other blocking items.
  - Evidence: the T1 integration test was red on the part-pane alert, then green; the batch-2 `pinView` and `wiringIssueText` tests were written with their code, then mutation-checked (6 mutations; 1 survivor got a new test). Refactor pass: one shared `IssueNaming` type for both editors' naming context; nothing dead left.

### S8e: Signal lamps follow the board [HITL]

**Intent**: An ABS signal's lamp pins follow the board, as Panel lamps do: the editor shows the board's current pin as selected (in conflict when it clashes) and says which pin was saved before, so the user can see what happened and choose.
**Boundary**: Core (signal lamp ownership, facility check) → Backend → Layout facade → ABS editor
**Blocked by**: S8d
**Status**: done

**Origin**: S8c running-app check, 2026-12-20. The user: "For the ABS editor, yes, I think it should show the "current" pin selected on the board. That makes it obvious why there is a conflict. We can still have a message that provides the information about what pin used to be selected." Reverses part of D4 (S8) and ADR-0013; needs a dated ADR note or a superseding ADR.

**User direction (2026-12-20)**, to feed the HITL decisions:
1. A lamp moved in one aspect rule only: show it as mixed, with every board pin it uses highlighted and a ⚠ marker beside the lamp; selecting the lamp shows the detail ("On the board, Red is #8 H2-L in Stop and #10 H3-Y in Approach and Clear"). Picking a pin sets it for every rule.
2. While a lamp is in conflict (a clash or mixed), Done is disabled.
3. A pin moved outside Bowties with no conflict is accepted as the lamp's new pin, not reported as a mismatch. Open: whether signals keep storing pins (and adopt the board's) or read them from the masts like Panel.

**From the S8d running-app check (2026-12-20)**: a foreign mast claimant's lamp colour is found by matching the pin against the signal's saved lamp pins (`SignalLccRgOutputs`), so a pin moved on the board gets no colour: the Panel reads "B3 East (Test)" instead of "B3 East · Red (Test)". Once lamps follow the board, the colour should come from the board's pin.

**Acceptance criteria**:
- [x] One core reader gives each ABS signal lamp's board pins per aspect, from the mast's rules, using the same recipe table that writes them: one pin = settled, several = mixed, none = unset. The signal's channel stores only the node (no red/green pins); old layout files still load.
- [x] The ABS editor selects each lamp's board pin. When it differs from the pin as of the last Save, a message in the lamp pane names the saved pin.
- [x] A mixed lamp highlights every board pin it uses and shows a ⚠ marker beside the lamp; selecting it shows the detail ("On the board, Red is #8 H2-L in Stop and #10 H3-Y in Approach and Clear"). Picking a pin sets it for every rule.
- [x] A lamp whose pin is also claimed by another facility's part or by something outside Bowties is in conflict (both editors agree, D3).
- [x] A mixed or conflicting lamp is a blocking issue from the core editor check, so Done is disabled through the existing "no issues" gate; the preview and the compose use the same own-mast rule.
- [x] A lamp moved outside Bowties with no conflict is accepted: the ABS rules' lamp Lamp Selections are read from the board (`node_read`), never expectations, so there is no facility mismatch, and Done keeps the board's pin.
- [x] Other editors name a foreign mast claimant's lamp from the board ("B3 East · Red (Test)"), and the Railroad channel row shows the board's pin.
- [x] The S8 facility check and its tests follow the new ownership rule.

**HITL decisions (approved 2026-12-21)**:
- **D1 (A) The board owns the lamp pin.** Read from the mast's rules, as Panel reads its row's Lamp Selection (ADR-0013 2026-11-25 principle applied to signal lamps). `signalLccRgOutputs` keeps only `nodeKey`; `saved_block_signals_input` reads pins through the reader; the four lamp Lamp Selection leaves are `node_read`; "previously saved" is the same reader over the saved-layer tree (`saved_node().tree`). Rejected: (B) keep stored pins and adopt the board's (two copies; adoption stages from a read path, which the mismatch rule forbids; cannot hold a mixed lamp).
- **D2 (A) Core decides mixed and conflict.** The reader returns a typed per-lamp record (`pins: [{pin, aspects}]`, conflict); `project_signal_binding` turns mixed and conflict into blocking issues with lamp and aspect structure; Done stays gated by `canFinish` (no issues). The preview passes the facility's own masts as the compose does. The frontend only draws (pinView, part pane) and words once (`utils/wiringIssueText.ts`). Rejected: (B) frontend derivation (a frontend copy of the lamp check, against ADR-0013 S8c); (C) split (two Done deciders).
- **D3 (A) An outside claimant on an ABS lamp pin is a conflict**, as in Panel (ADR-0013 S8b: a contested pin is taken for every claimant). Replaces the S8d "released" exception. Rejected: (B) released in both editors.
- ADR handling: dated ADR-0013 extension (signal lamp pins belong to the board; amends the 2026-11-08/2026-11-22 binding payload and S8 D4's ABS clause) and a dated ADR-0004 amendment (the ABS lamp Lamp Selections become node-read). No superseding ADR.

**Mid-slice decisions (approved 2026-12-21)**:
- **D4 (A) The channel row's board pins come from the layout check.** Core `LayoutCheck` carries each signal channel's board pins (the join in core); the reread DTO ships them; `mismatchesStore` holds them; the facade exposes `signalBoardPins(channelId)`; `ChannelsPanel` passes them to `ChannelRow`. One refresh owner (`mismatchRefreshOrchestrator`), so the row follows Done, Discard and rollback. `list_channels` returns plain saved channels again. Rejected: (B) a sibling IPC and store (two results that can disagree); board pins on the saved inventory (stale after Done; the only refresh resets the baseline).
- **Running-app findings (user, 2026-12-21), approved fixes:**
  - F1 A mixed lamp's board pins are not "selected": they get their own state ("on board", labelled with the aspects), so nothing looks selected until the user picks.
  - F2 The mixed message says what to do: "Red is set to two different pins on the board: #8 H2-L for Stop and #10 H3-Y for Approach. Choose one pin for Red."
  - F3 Shared `pinView`: a pin held by the other lamp with another claimant gets its own "other lamp · in conflict" state (light fill, conflict border), not the selected-conflict look. Applies to both editors.
  - F4 Core facility check reports a mixed lamp as a typed reason, not a generic "can't check"; the editor drops the "can't compare" banner when the lamp pane explains it. A remaining unexplained "can't check" is worded around what the user can do.
  - F6 (second check, 2026-12-21) Panel editor: a pin-clash warning whose part the edit's Done moves off that pin is dropped in the editor (row ⚠ and pane), through the same join with the live check's edits that words "Done puts back"; the card keeps it until Done.
  - F7 (second check) Facility card: the core's can't-check carries the signal (part id) and lamp; the card words a mixed lamp as "B3 East's red lamp is set to two different pins on the board. Open Edit to choose one."; the card's diagram marks ⚠ on every signal with a warning (mixed lamp or mismatch).
  - Third check (user, 2026-12-22), approved:
    - F8 One attention mark: the circled "!" (as on the ABS Wiring tab) as one shared component that owns its spacing; it replaces ⚠ markers in diagrams, lamp rows, block rows, signal titles, card tiles and message lines.
    - F9 Cards summarise: one line "! N need attention · Open Edit to review" plus the mark on each affected signal or lamp tile; the full wording lives in the editor panes and the board overview; the status chip reads "Wired · N to fix" when anything needs attention.
    - F10 A mixed lamp's board pins: when that lamp is selected, light blue fill with dashed blue border, labelled "Red · Stop" / "Red · Approach"; when the other lamp is selected, the faint dashed look; a conflict keeps its orange border.
    - F11 Editor-only filter extends F6: a mixed-lamp can't-check is dropped once the edit picks a pin for that lamp, so the diagram mark, title and lamp row clear; the card keeps it until Done.
    - F12 Panel stepper uses the ABS rule: "Wiring · N blocked" with the attention mark when a block has blocking issues.
    - F13 A pin the signal's own board rule still uses but the edit has moved away from reads "B3 East · Red, until Done", not as another user.
  - Fourth check (user, 2026-12-23):
    - F14 The Panel editor runs its Done check when it opens on a saved panel (facts load then, one shared in-flight load with Next: Wiring), so the Wiring step reads "N blocked" from the start.
    - F15 The Panel card tile puts the mark after the block name, not on its own line.
    - F16 The attention mark centres on the capitals instead of sitting low: an outer box in the surrounding font (`overflow: hidden`, so its bottom edge is the baseline) raised by `0.43em − size/2` (tuned by eye); the "!" glyph sits inside it. (A plain offset failed: the inline-block took the "!"'s baseline and its em was the mark's own small font.)
  - F5 The lamp pane shows every message for the selected lamp's pins, including a conflict on any of a mixed lamp's board pins ("#8 H2-L is also used by B4 (Test Panel)").

**Complexity**: L. **User stories**: 3 (facility mismatches), FR-016 to FR-021.

**Expected surface**: core `signaling/{outputs,compiler,emit,mod,facts,slots}.rs`, `facility_check/mod.rs`, `layout/channels.rs`, `channel_events.rs` + tests (`tests/{facility_check,block_signals_compiler,block_signals_policy,block_signals_layout_roundtrip}.rs`, unit tests); backend `app/src-tauri/src/signaling/mod.rs`, `commands/{facility_seed,channel_events}.rs` + tests; frontend `api/{signaling,channels}.ts`, `stores/blockSignalsEditor.svelte.ts`, `orchestration/{blockSignalsEditorOrchestrator,facilityOrchestrator}.ts`, `utils/{pinView,wiringIssueText}.ts`, `BlockSignals/{WiringStep.svelte,wiringText.ts}`, `Railroad/ChannelRow.svelte`, `layout/` facade only if the saved-pin note needs it, test support and fixtures that carry `greenOutput`/`redOutput` bindings, and their tests; docs (ADR-0013 and ADR-0004 dated notes, aiwiki seams and owners, user docs).

**Tasks**:
- [x] T1 Integration test (Vitest, IPC mocked, beside `SignalLcc/pinMapPresentation.integration.test.ts`): on the S8 clash board (B3 East red moved to #8 on the board, saved #10; B4 Panel lamp on #8), the ABS editor selects #8 for Red in the conflict state with a "saved setting was #10 H3-Y" message, Done is disabled; the Panel names the other user "B3 East · Red (Test)"; with the clash removed, a board-moved pin shows no mismatch and Done keeps it; a lamp mixed across rules highlights both pins with ⚠ and disables Done.
- [x] T2 Core lamp reader: per-aspect board pins for each signal lamp from the shared recipe table (settled, mixed, unset); `pin_claimant` lamp colour from the reader. (+ Rust tests)
- [x] T3 Core ownership: `saved_block_signals_input` reads pins from the board; the lamp Lamp Selections are `node_read` (a board move is not a mismatch; Done keeps it); `signalLccRgOutputs` loses red/green (old files load). (+ Rust tests)
- [x] T4 Core check and preview: blocking issues for a mixed lamp and a conflicting lamp (including an outside claimant, D3); preview uses the own-mast rule; the preview ships each lamp's board record and its saved-layer pin. (+ Rust tests)
- [x] T5 Backend: preview and edit seed carry the lamp records and saved pins; binding types and channel events follow. (+ tests)
- [x] T6 Frontend: API types; the seed selects the board pin (none for mixed); `pinView` holds every pin of a mixed lamp; WiringStep ⚠ marker, mixed detail and saved-pin message worded in `wiringIssueText.ts`; Done rebinds only the node; ChannelRow shows the board pin. (+ tests)
- [x] T7 Docs: ADR-0013 and ADR-0004 dated notes, aiwiki seams and owners, user docs.
- [x] T8 Validation: complete runner, `svelte-check --threshold error`, changed-file set, running-app check (ABS editor on the S8 clash board: #8 selected in conflict, saved-pin message, Done disabled; Panel "B3 East · Red (Test)"; seat, swap, clear and release still work).

### S9: CDI change [AFK]

**Intent**: A node whose firmware changed is still re-read, and the summary explains what moved.
**Boundary**: Backend domain → Backend command → Component
**Blocked by**: S4, S6
**Status**: sketched

**Acceptance criteria**:
- [ ] Re-reading a node whose CDI changed is not blocked. The summary states that the node's firmware/CDI changed.
- [ ] Fields only in the new CDI are listed as added (unmanaged), and fields only in the old snapshot are listed as removed.
- [ ] A managed field that no longer exists is a mismatch with no Restore. It explains that the firmware no longer has the field and offers only changing the setup or leaving it.
- [ ] Every waiting Pending Change for that node becomes a Sync Panel conflict, giving the firmware/CDI change as the reason.
- [ ] Save moves the snapshot to the new CDI and offsets. Discard keeps the old ones.
- [ ] The bench check with a firmware change passes ([quickstart.md](quickstart.md)).

### S10: Catalog reads event usage from the effective trees [REFACTOR]

**Intent**: Invariant preserved: the Bowties catalog is identical. It now reads event usage from the effective trees instead of its private Pending Change overlay.
**Boundary**: Backend domain → Backend command
**Blocked by**: None
**Status**: sketched

**Acceptance criteria**:
- [ ] The Bowties catalog is identical for online layouts, offline layouts, and layouts with waiting Pending Changes.
- [ ] Facility bowtie cards on the catalog panel are unchanged.
- [ ] The backlog item "Bowtie catalog reads configuration through the effective view" is resolved and removed from `specs/backlog.md`.

### S11: Bowtie effects and orphan names [AFK]

**Intent**: The re-read summary reports bowtie effects, and a stored bowtie name orphaned by the re-read is removed along with the re-read's other changes.
**Boundary**: Component → Orchestrator → Store → Backend domain
**Blocked by**: S4, S10
**Status**: sketched

**Acceptance criteria**:
- [ ] The summary reports bowties that gained or lost a producer or consumer, appeared, or disappeared.
- [ ] A named bowtie whose event ID the re-read node used before, and that no node uses afterward (including offline and placeholder nodes), is removed. The summary says so, and no empty Planning card remains.
- [ ] The Save toolbar counts the removal. Save persists it, and Discard keeps the bowtie entry.
- [ ] Planning bowties the user created and bowties created by a facility are never removed by a re-read.
- [ ] An event ID set up by a facility that changed on the node goes through the mismatch path, never the bowtie clean-up path.
