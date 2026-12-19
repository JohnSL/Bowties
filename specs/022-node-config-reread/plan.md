# Implementation Plan: Re-Read Node Configuration

**Branch**: `022-node-config-reread` | **Date**: 2026-12-13 | **Spec**: [spec.md](spec.md)
**Input**: [Feature specification](spec.md), with the 2026-12-06 clarifications (queue, `capturedAt` only, CDI change does not block, read and write never overlap, unsaved edits block, mismatches use effective values). Background: [proposal.md](proposal.md).

> **2026-12-19 revision**: the queue (R2's frontend queue, "Waiting…", queued cancel) and the right-click and Tools entry points are dropped. The overview button is the only entry point, one re-read runs at a time, and Re-read is disabled for other nodes while one runs. A cancel shows no message and there is no Retry button: Re-read Configuration serves as the retry. Results no longer show the number of values read. Where this plan still mentions the queue, `ContextMenu`, `menu.rs` or Retry, the spec and [slices.md](slices.md) S5 win.

## Summary

Re-read one online node's whole configuration into a buffer. Then reconcile the buffer against the layout snapshot in one pure owner, and write the result into the node's **captured layer**. That layer gets an explicit contract: actual values read from the bus, not yet saved. Save commits it and Discard drops it like any other layout edit. No new layer is added.

**Mismatches** on managed fields are derived on demand:

- the **expectations** come from Style Constraint Contracts and facility compiles,
- they are compared with `LayoutState::effective_config_tree`,
- they are never stored.

The node overview, sidebar row, facility card and channel row read them through the layout facade. **Restore** stages ordinary config drafts that the existing writer sends.

There is no new layout file, no schema change and no new on-wire behaviour.

## Technical Context

**Language/Version**: Rust 2021 (bowties-core, app/src-tauri); TypeScript strict; Svelte 5, SvelteKit 2
**Primary Dependencies**: The existing bowties-core, lcc-rs (memory-config reads through `PeerSession`), Tauri 2 and serde/YAML. No new dependency.
**Storage**: The layout directory. `nodes/<key>.yaml` gets `capturedAt`, `captureStatus`, `cdiRef` and `config` updated, using existing fields only. `pending_changes` statuses and `bowties` entries change through existing shapes. There is no manifest bump.
**Testing**:
- Rust inline unit tests for the reconciler, expectations, mismatch derivation, the captured layer contract and the single-node journaled write.
- Tauri workflow tests with a fake read stage.
- Vitest for the store, orchestrator (queue, cancel, eligibility), component (NodeEntry, NodeOverview, ContextMenu, SyncPanel) and route tests.
- Bench checks from [quickstart.md](quickstart.md).

**Target Platform**: The existing Windows, macOS and Linux desktop app.
**Project Type**: A desktop frontend, a Tauri backend and a Rust domain library.
**Performance Goals**:
- Progress shows on the row within 1 s (SC-007).
- Reconciliation and mismatch derivation are in-memory and pure. A Signal LCC has about 2–3k leaves, and these steps should take well under 100 ms.
- Read time is bounded by the bus, as the first read is today.

**Constraints**:
- Never write to the node unless the user chooses Restore (FR-023).
- A partial read changes nothing (SC-003).
- One re-read at a time.
- Reads and writes never overlap.
- No stored mismatch records.
- The configuration writer is unchanged.

**Scale/Scope**: One node per re-read, with queueing across nodes. The expectations cover channels with styles on the RR-CirKits shared daughterboards, ABS facilities and Panels.

No NEEDS CLARIFICATION remains. Every open technical question is decided in [research.md](research.md), R1–R13.

## Constitution Check

*Evaluated before research and again after the design below.*

| Principle / gate | Before research | After design |
|---|---|---|
| I. Rust 2021+, typed errors | Pass | Pass. `RereadFailure` and `RereadOutcome` are typed, with no unwrap on production paths. |
| II. Cargo environment | Pass | Pass. No new crate or dependency. |
| III. TDD | Pass. Required in build. | Pass. Owner-level tests are listed under Verification. The pure reconciler takes table-driven tests. |
| IV. Protocol correctness | Pass. No protocol change. | Pass. Reuses the existing memory-config read loop. No new emit site in `lcc-rs`, so there is no JMRI citation to add (ADR-0019). |
| V. UX first | Pass | Pass. Three entry points share one eligibility rule and tooltip. Progress stays in place on the row. Every result line is actionable. |
| VI. TCP-only | Pass. No transport change. | Pass. This principle is stale relative to the shipped transports. Untouched. |
| VII. Event management | Pass | Pass. Bowtie effects are reported. Orphan names are removed only under FR-033, and facility and Planning bowties are protected. |
| Layer ownership | Pass | Pass. Reconciler and expectations in core. Read stage, captured layer contract and IPC in the backend. Queue in an orchestrator. Session state in a store. Eligibility in a util. Components render and emit intent. |
| ADR-0012 (all edits go through drafts) | At risk: the result must not write through | Pass. Captured layer contract: the unsaved actual values are committed on Save and dropped on Discard (R5). No new draft layer. |
| ADR-0004 (derived, never stored) | At risk: mismatch records | Pass. Mismatches are derived (R10), and Facility Status is untouched. |

No violations, so Complexity Tracking is empty.

## Project Structure

### Documentation (this feature)

```text
specs/022-node-config-reread/
├── proposal.md
├── spec.md
├── plan.md              # this file
├── research.md          # Phase 0 (R1–R13)
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1 bench walkthrough
├── contracts/
│   └── tauri-ipc.md     # Phase 1
└── checklists/
```

`slices.md` comes later from `/design` and `/slices`.

### Source Code (existing owners and planned additions)

```text
bowties-core/src/
  reread/                         NEW pure reconciler: compare by path, classify, dispositions, bowtie effects/removals, CDI added/removed
  managed_fields/ (or reread/expectations.rs)  NEW managed_field_expectations, derive_mismatches, managed-field summary
  layout/state.rs                 captured layer contract: captured_at/cdi_ref/dispositions on CapturedNode; has_unsaved_capture; confirmed writes update saved+captured; commit on save; discard
  layout/node_snapshot.rs         replace config/cdiRef/capturedAt from a fresh tree (reuse insert_config_leaf, capture helpers)
  layout/mod.rs                   update_node_captured_at: composes read_node_snapshot + journaled update_node_snapshots (capturedAt only; S2 D3, no new journal op)
  profile/resolver.rs, mod.rs     reused: style rules → concrete paths
  signaling/slots.rs, facts.rs    reused: claimed slots from records; effective_trees for event usage
  bowtie/catalog.rs               reused: event-slot role classification for usage
app/src-tauri/src/
  commands/cdi.rs                 split read_all_config_values into read stage (no state change) + commit stage
  config_read_guard.rs            single-flight ConfigReadGuard with cancel by readId; replaced config_read_cancel (S2 D2)
  reread/                         NEW workflow: gate, preflight (CDI cached, CDI change), read stage, gather inputs, reconcile, write the captured layer or write capturedAt
  commands/reread.rs              NEW IPC: reread_node_config, get_layout_mismatches, get_managed_fields, discard_captured_changes, list_unsaved_captured_nodes
  commands/layout_capture.rs      save commits captured into saved; snapshots built from LayoutState (captured over saved); capturedAt = read time
  commands/cdi.rs, sync_panel.rs  writers of config_tree_mut follow the contract (confirmed writes update saved and captured together)
  signaling/, panel/              compile_saved_facility (record + bindings → produced edits; no allocation, release or outside-owner facts)
  signaling/compose.rs, panel/    expectation-mode compile from records (no drifted-tree ownership)
  menu.rs, lib.rs                 Tools item menu-reread-config; update_menu_state can_reread_config; event forwarding
app/src/lib/
  api/reread.ts                   NEW typed IPC + progress listener
  stores/nodeReread.svelte.ts     NEW per-node session state (waiting/reading/succeeded/failed/cancelled, flash)
  stores/mismatches.svelte.ts     NEW last derived mismatch list (refreshed by orchestrators)
  stores/configWriteActivity.svelte.ts  NEW node keys being written (set by save/sync apply orchestrators)
  orchestration/nodeRereadOrchestrator.ts      NEW queue, one-at-a-time, cancel, Retry, stage bowtie removals, refresh mismatches, dirty bucket
  orchestration/mismatchResolutionOrchestrator.ts  NEW Restore → configChangesStore.set with origin; change-setup navigation
  orchestration/saveLayoutOrchestrator.ts, syncApplyOrchestrator.ts  publish write activity; refresh mismatches after
  orchestration/layoutLifecycleOrchestrator, layoutEditParticipants  re-read bucket reset + discard
  orchestration/menuListeners.ts  menu-reread-config → rereadConfig
  layout/effectiveLayoutStore.svelte.ts  mismatchesForNode / ForFacility / ForChannel (sole read surface)
  layout/effectiveNodeStore.svelte.ts    hasUnsavedEditsForNode; dirty breakdown gains rereads
  utils/rereadEligibility.ts      NEW pure rule + reason codes (three entry points + menu)
  utils/menuEnableState.ts        canRereadConfig
  stores/configSidebar.ts         selectNode (select + expand, never collapse); toggleNodeExpanded chevron-only
  components/ConfigSidebar/NodeEntry.svelte   chevron button, row select, arrows/double-click, second-line progress/Waiting/result, mismatch marker, context menu
  components/ContextMenu.svelte   NEW shared menu extracted from NodeList.svelte (two real callers)
  components/NodeOverview/        NEW NodeOverview, RereadSummary, MismatchList, ManagedFieldsList
  components/Facilities/FacilityCard.svelte, components/Railroad/ChannelRow.svelte   "Doesn't match the board" warning
  components/Sync/SyncPanel.svelte  Apply disabled + tooltip while re-read running/queued
app/src/routes/config/+page.svelte  NodeOverview when a node is selected without a segment, else SegmentView
product/glossary.md, product/architecture/adr/0015 (+0012 extension), docs/user/**   FR-035
```

**Structure Decision**:

- Keep one read loop (R1), one reconciliation owner (R3), one expectation source (R4) and one eligibility rule (R11).
- The re-read result goes into the captured layer under its explicit contract (R5). It is not a new layer, not a write-through and not a config draft.
- Mismatches are derived in core and read through the facade (R10).
- Do not add a new value layer, a backend queue, stored mismatch records, a new layout file, or path-based Pending Change addressing (that is issue #32).
- Module names marked NEW are placements, and `/design` confirms them.

## Phase 0: Research

See [research.md](research.md). The decisions:

- **R1** Split the read into a side-effect-free read stage and a commit stage. A re-read is complete only with zero failed elements.
- **R2** A frontend queue owner (`nodeRereadOrchestrator`) plus a backend single-flight guard. Cancel works between batches.
- **R3** A pure `reconcile_reread` in `bowties-core`, comparing by CDI path.
- **R4** Expectations come from Style Constraint Contracts (one allowed value is Fixed, several are Restricted, a hide has no expectation) and from facility compiles run from records, where every produced value is Fixed.
  - Risk: expectations must not be derived from the drifted node values they check.
  - No fix-and-hide rule exists (63 rules checked).
- **R5** No new layer: the captured layer becomes the honest "actual, unsaved" layer, delivered by a REFACTOR slice. Save commits it and Discard drops it. A new `capturedChanges` dirty bucket.
- **R6** A journaled single-node write of `capturedAt` when nothing changed.
- **R7** Pending Change dispositions use the writer's three-way rule with address identity. If the CDI changed, every waiting change becomes a conflict.
- **R8** The CDI has changed when the SNIP cache key or the fingerprint differs from `cdiRef`. If the current CDI is not cached, the re-read fails with an actionable reason.
- **R9** Layout-wide event usage over effective trees. Bowtie effects, plus FR-033 removal through the existing delete delta.
- **R10** `derive_mismatches` over `effective_config_tree`, exposed through IPC and read through `effectiveLayoutStore`.
- **R11** One pure eligibility rule with reason codes, and a `configWriteActivity` state for "being written".
- **R12** UI placement: overview chosen by the route, selection split from expansion in the sidebar, a shared ContextMenu, row progress, the menu item, and the Sync Panel tooltip.
- **R13** Restore is config drafts carrying an origin. Change-the-setup is navigation.

## Phase 1: Design

[data-model.md](data-model.md) defines the expectations, mismatches, reconciliation input and outcome, the captured layer contract and the frontend session states. [contracts/tauri-ipc.md](contracts/tauri-ipc.md) defines the commands and events. [quickstart.md](quickstart.md) is the bench walkthrough.

### Flow

1. **Request.** The overview button, row right-click or Tools menu calls `nodeRereadOrchestrator.request(nodeKey)`. `rereadEligibility` must allow it. The node is queued, and the row shows "Waiting…" until its turn.
2. **Run.** `reread_node_config(nodeId)` runs these steps in order:
   1. Single-flight check.
   2. Preflight: the CDI is cached, and whether the CDI changed.
   3. Read stage, which sends `node-reread-progress`.
   4. If any element failed, the run was cancelled or the node went offline, return failed or cancelled. Nothing has changed.
3. **Reconcile.** The backend gathers the previous snapshot leaves, fresh leaves, expectations, waiting Pending Changes and event usage before and after. It then calls `reconcile_reread`.
4. **Apply the outcome.**
   - `hasLayoutChanges`: write the fresh tree, read time and dispositions into the node's captured layer. The node is now unsaved, and every view shows the node's values.
   - No changes: write `capturedAt` to the node file only.
5. **Frontend follow-up.**
   - The orchestrator records the outcome in `nodeRereadStore` and marks the dirty bucket.
   - It stages bowtie removals as bowtie metadata delete deltas and refreshes mismatches.
   - The row briefly shows the result, then returns to the model text.
6. **Save or Discard.**
   - Save commits the captured layer (snapshot, `capturedAt`, `cdiRef`, dispositions) and the bowtie removals. Bus writes follow as today (ADR-0001).
   - Discard drops the unsaved captured values and the bowtie deltas.
7. **Resolve.**
   - Restore stages config drafts carrying an origin, and the mismatch becomes a Pending Change.
   - Change the setup goes to the facility editor or channel unbind.
   - Leave keeps the warning.
   - Mismatches clear by themselves once the effective values satisfy the expectation.

### Gating

- Re-read is disabled for a node that is:
  - offline,
  - a placeholder,
  - already reading or queued,
  - being written,
  - carrying unsaved edits for that node (`configChangesStore` drafts or unsaved captured changes),
  - or waiting while a first-read acquisition is running.
- Sync Panel Apply and mismatch Restore are disabled while any re-read is running or queued, with the tooltip "Configuration re-read in progress".

### Docs (FR-035)

- `product/glossary.md`: add Managed field, Mismatch and Re-read Configuration. Also add Expectation if `/design` keeps it as a user-facing term.
- ADR-0015: dated extension (written in `/design`) covering the captured layer contract and the actual-versus-expected grid.
- ADR-0004: dated extension (written in `/design`) covering mismatches, which are derived and never stored, with the layout authoritative for managed fields.
- `docs/user/**`: state the governing rule, and document the overview, the entry points and how to resolve a mismatch.
- `aiwiki/owners.md`, `flows.md` ("Node Re-read" flow) and `seams.md` (Dirty Aggregation contributor; a new "Managed-field expectations" seam).

## Phase 2: Sequencing and Verification

The slices and their order are in **Architecture Assessment → Vertical Slices** below. `/slices` turns them into `slices.md`.

**Validation**: Run `pwsh -NoProfile -File .pp
un-all-tests.ps1` and `cargo test` for `bowties-core` and `app/src-tauri` (with `--locked`). Run the frontend Vitest suite from PowerShell. Finish with the bench walkthrough in [quickstart.md](quickstart.md).

**Regression seams to guard** (from `product/quality/testing-strategy.md`): config-read flows, offline Pending Change save, discard and apply, sync session, and Pending Change value restamping after discard or reconnect.

## Complexity Tracking

No constitution violations. Nothing to justify.

## Architecture Assessment

*`/design`, 2026-12-13. Level: Full. The feature touches every layer, adds new modules, and has trade-offs that need decisions.*

### Affected Modules

| Module | Layer | Impact | Notes |
|--------|-------|--------|-------|
| `LayoutState` captured layer (`bowties-core/src/layout/state.rs`) | Backend domain | Modified | Explicit contract: actual values, not yet saved. Confirmed writes update saved and captured together. Commit on Save, drop on Discard. |
| `config_tree_mut` writers (`cdi.rs` ~L1863, ~L2688, ~L2729; `sync_panel.rs` ~L611) | Backend command | Modified | Follow the captured layer contract |
| Save snapshot building (`commands/layout_capture.rs`) | Backend command | Modified | Builds from LayoutState, captured over saved. `capturedAt` is the read time. Dispositions are applied. |
| Config read (`commands/cdi.rs` `read_all_config_values`) | Backend command | Modified | Read stage plus commit stage. One annotated tree build. |
| `bowties-core/src/reread/` | Backend domain (core) | New | Pure `reconcile_reread` |
| `managed_fields` (core) | Backend domain (core) | New | `managed_field_expectations`, `derive_mismatches`, managed-field summary |
| `compile_saved_facility` (core signaling and panel) | Backend domain (core) | New | One owner of the mapping from a facility record and its bindings to the edits it produces |
| Event usage helper (core) | Backend domain (core) | New | Read by re-read and by the bowtie catalog. Retires the catalog overlay. |
| `app/src-tauri/src/reread/`, `commands/reread.rs` | Backend command | New | Workflow, single-flight guard and IPC |
| Single-node journaled write (`layout::update_node_captured_at`, composed over `update_node_snapshots`) | Backend domain | New | `capturedAt` only |
| `nodeRereadOrchestrator`, `mismatchResolutionOrchestrator` | Orchestrator | New | Queue, cancel and Retry; Restore and change-the-setup |
| `blockSignalsEditorOrchestrator` and panel editor `startEdit` | Orchestrator | Modified | Rebuild from `compile_saved_facility` |
| `nodeReread`, `mismatches`, `configWriteActivity` stores | Store | New | Session state, derived cache, and write activity |
| `effectiveLayoutStore` / `effectiveNodeStore` | Store (facade) | Modified | `mismatchesFor*`, `hasUnsavedEditsForNode`, `capturedChanges` bucket |
| `configSidebarStore` | Store | Modified | `selectNode`; `toggleNodeExpanded` becomes chevron-only |
| `rereadEligibility`, `menuEnableState` | Util | New / Modified | One rule with reason codes |
| `NodeEntry`, `ContextMenu` (shared), `NodeOverview/*`, `FacilityCard`, `ChannelRow`, `SyncPanel` | Component | New / Modified | Render and emit intent |
| Config route | Route | Modified | Shows the overview when a node is selected with no segment |
| `menu.rs`, `lib.rs`, `menuListeners.ts` | Backend command / Orchestrator | Modified | Tools > Re-read Configuration for Selected Node |

### Assessment Summary

The feature fits the existing model once two workarounds are replaced by refactors.

First, a node's values form a two-by-two grid: actual (on the node) versus planned (to write), and saved versus unsaved. All four cells already exist. The captured layer is the actual, unsaved cell, but its contract is mixed today: `config_tree_mut` falls through to the saved tree, and Save stamps `capturedAt` at save time from proxy data. Making that contract explicit lets re-read work with **no new layer**. `get_node_tree`, `effective_config_tree` and `node-tree-updated` already serve the captured-over-saved base.

Second, "what does a saved facility produce" has no owner. Only the frontend editors can rebuild compile input from a record, and `compose_from_layout` is a proposal workflow that returns nothing when any issue arises. A core `compile_saved_facility` gives expectations a stable source that drift cannot erase.

Reconciliation and mismatch derivation are deep modules: one call does the whole classification, and they are pure and table-testable. Mismatches stay derived (ADR-0004).

### Findings

**F1: The record-to-compile-input mapping exists only in the frontend editors**
- Category: duplication / placement / depth
- Affected: ABS and panel editor orchestrators; facility expectations
- Concern: expectations need to recompile saved facilities in the backend, and a second copy of the mapping would drift from the editors' copy.
- Decision: **include** (S8). Add `compile_saved_facility` in core, and move the editors' `startEdit` onto it.

**F2: Expectations can vanish when a node drifts**
- Category: correctness / seam
- Affected: `compose_from_layout`; expectations
- Concern: compose gathers pin-owner and outside-owner facts from the effective trees, including the drifted node, and returns no edits when any issue exists (`compose.rs` ~L141–150).
- Decision: **include** Option A (S8). `compile_saved_facility` uses the saved resources and placement, and does no allocation, release or outside-owner detection. If it cannot compile, the overview shows a "can't check" notice. Storing the produced values was rejected (see the ADR-0004 extension).

**F3 and F4 (revised): The re-read result needs a home without a new layer**
- Category: ADR compliance / locality
- Affected: `LayoutState`, Save, `config_tree_mut` writers, Dirty Aggregation
- Concern: the first plan added a backend-held `RereadDraft` layer beside the captured layer. That is two layers for one idea, plus workarounds in `get_node_tree`, save precedence and frontend loading.
- Decision: **include** the captured layer contract as REFACTOR slice S3. The backend-held draft layer was rejected (see the ADR-0015 extension).
- Verified: opening a layout marks saved nodes as read (`offlineLayoutOrchestrator.ts` ~L165), so first-read acquisition never re-reads them, and the contract creates no silent unsaved changes on connect.

**F5: A Pending Change origin can only name a facility**
- Category: YAGNI
- Affected: Restore for channel fields
- Decision: **include**. Channel restores carry no origin. Do not add `channelId` until something reads it.

**F6: The read-cancel flag is shared by every read**
- Category: seam (ADR-0016)
- Affected: `AppState.config_read_cancel`
- Decision: **include** a backend single-flight guard for config reads (S2).

**F7: Doc and invariant drift found by the seams audit**
- Category: debt
- Decision: **fix the docs now** (done in `/design`):
  - ADR-0006 journal path,
  - ADR-0016 invariants 1, 2 and 6 names (invariant 6 still has real drift, `send_direct` at `peer_session.rs:1635` and `:1729`, already tracked by idea #22),
  - the Lifecycle Reset seam's participant list.
- **Defer as proposed issues**:
  - the uneven draft-store participant interface (ADR-0012: `configChanges` and `pendingChanges` lack `collectDeltas` and `hydrateBaseline`),
  - the legacy single-file `save_layout` path that writes through `io.rs` `save_file` outside the journal.

**F8: Event usage would duplicate the catalog's private Pending Change overlay**
- Category: duplication
- Affected: bowtie catalog (`commands/bowties.rs` ~L385)
- Decision: **include** as REFACTOR slice S10. The usage helper reads effective trees, and the catalog reads it.

**F9: Five refresh triggers for derived mismatches**
- Category: locality
- Decision: **include** as an S6 acceptance criterion: one refresh owner, hung off the existing draft-sync point plus the lifecycle and `node-tree-updated` events. If that is not enough, add one backend "layout changed" signal.

**F10: The frontend and the backend each build an effective view of config values**
- Category: duplication
- Decision: **record** in `aiwiki/architecture-health.md`. No refactor in this feature.

**F11: The read path builds unannotated trees**
- Category: debt (backlog item "Profile-annotation timing race on live proxy trees")
- Decision: **include** in S2: one function builds, merges and annotates the tree for both the first read and re-read.

#### ADR invariant audit (seams touched)

The full tables were produced in `/design` on 2026-12-13. Summary rows:

| ADR | Invariant | Status | Evidence |
|---|---|---|---|
| 0004 | `$lib/layout` is the only import surface for the edit stores | OK | `app/src/lib/layout/facadeBoundary.test.ts:4-8,25` |
| 0004 | Facade reads are getter-only, and no raw store is re-exported | OK | `app/src/lib/layout/index.ts:46-47` |
| 0011 | `isDirty` / `dirtyBreakdown` are the only aggregate dirty signals | OK | `effectiveNodeStore.svelte.ts:239` |
| 0011 | `resetForNewLayout` is the only resetter | OK | `layoutLifecycleOrchestrator.ts:71-94` |
| 0012 | Every editable store implements `isDirty`, `collectDeltas`, `discard` and `hydrateBaseline` | Drift | `configChanges` and `pendingChanges` lack `collectDeltas` and `hydrateBaseline` (deferred, F7) |
| 0012 | Only the save workflow writes layout data | Drift | Legacy `save_layout` reaches `layout/io.rs:87-105` `save_file` (deferred, F7) |
| 0012 | Every draft store feeds `dirtyBreakdown` | OK | `layoutEditParticipants.ts:16-37` |
| 0015 | LayoutState is the only owner of CDI and config trees | OK | `bowties-core/src/layout/state.rs:44-52, 278-311` |
| 0015 | Captured is preferred over saved | OK | `state.rs:278-288` |
| 0016 | 2. Sole spawner | Drift (doc names) | `PeerSession::spawn_with_tasks` (`lcc-rs/src/peer_session.rs:645`), called only from `peer_session_registry.rs:275, 407`. ADR text fixed. |
| 0016 | 6. Single outbound sender | Drift | `send_direct` at `peer_session.rs:1635, 1729` (idea #22). ADR names fixed. |

### Vertical Slices

**S1: Select a node and see its overview**
- Type: AFK
- Layers: Route → Component → Store
- Blocked by: None
- Test: store transitions (row select expands and never collapses; the chevron toggles), `NodeEntry` emitted intent, and the route shows `NodeOverview` when a node is selected with no segment.
- Acceptance: clicking an expanded row keeps it expanded and selected. Arrow keys and double-click work. The overview shows identity and the saved `capturedAt` time (FR-029, FR-030, US5).

**S2: Re-read an unchanged node, with cancel and failure**
- Type: HITL. It splits the read stage, adds the single-flight guard (F6) and one annotated tree build (F11), and adds new IPC and a progress event.
- Layers: Component → Orchestrator → Store → API → Backend command → Backend domain
- Blocked by: S1, S3 (S3 settles the meaning of `capturedAt` and the `config_tree_mut` writers before the read is split)
- Test:
  - The first read behaves as before.
  - A failed, cancelled or incomplete read changes nothing (SC-003).
  - A re-read with no changes writes only `nodes/<key>.yaml` (`capturedAt`).
  - Orchestrator cancel and Retry.
  - The `NodeEntry` second line shows progress and then the result.
- Acceptance: the overview button re-reads. The row shows progress, then "No changes". Cancel or an offline node shows the reason and Retry, and the file is unchanged. A node with outside changes reports "N changed" and does not apply them yet.

**S3: [REFACTOR] Captured layer contract**
- Type: REFACTOR (HITL review of the contract)
- Layers: Backend domain → Backend command → Store (Dirty Aggregation)
- Blocked by: None. Built before S2.
- Test:
  - A confirmed write never marks the layout unsaved.
  - Save builds snapshots from LayoutState, captured over saved.
  - Discard drops unsaved captured values.
  - The existing save, sync and offline Pending Change suites are green.
- Acceptance: no user-visible change. Save, Discard and Sync behave exactly as before. `capturedAt` reflects the read time.

**S4: Accept outside changes**
- Type: AFK (on S3's contract)
- Layers: Component → Orchestrator → Store → API → Backend command → Backend domain
- Blocked by: S2, S3
- Test:
  - Reconciler tables for unmanaged changes and dispositions (FR-025, FR-026).
  - A re-read, Save, Save again round trip keeps the read values.
  - Discard restores the values and the previous `capturedAt`.
- Acceptance: the summary lists changes with element-card links, and the layout becomes unsaved. Save persists them and Discard restores them. A saved Pending Change that the node already matches counts as applied. A third value becomes a Sync Panel conflict.

**S5: Queue and every entry point**
- Type: AFK
- Layers: Component → Orchestrator → Store → Util → Backend command (menu)
- Blocked by: S4 (the unsaved-edits rule must cover unsaved re-read changes)
- Test: eligibility table, queue order and cancelling a queued re-read, `menuEnableState`, `menuListeners`, the shared `ContextMenu` (extracted from `NodeList`), and the SyncPanel tooltip.
- Acceptance: the right-click and Tools items work. Queued rows show "Waiting…" and can be cancelled. Disabled entry points give reasons (FR-004, FR-005a). Sync Panel Apply is disabled with a tooltip while a re-read runs or is queued (FR-004a).

**S6: Channel mismatches**
- Type: HITL. It creates the expectations and mismatch seam.
- Layers: Component → Store (facade) → API → Backend command → Backend domain (core)
- Blocked by: S4
- Test:
  - Expectations for Fixed, Restricted and NotIn rules, with hidden fields having no expectation.
  - A Pending Change or draft carrying the expected value is not a mismatch.
  - The mismatch persists across reopen.
  - One refresh owner (F9).
- Acceptance: a restricted change within the allowed set is accepted as managed. A broken style rule shows on the overview, the row marker and the ChannelRow ("Doesn't match the board"), and survives reopen. The managed-fields list is filled.

**S7: Resolve channel mismatches and document the rule**
- Type: AFK
- Layers: Component → Orchestrator → Store
- Blocked by: S6
- Test: Restore stages a draft with no origin (F5), and the mismatch becomes a Pending Change then clears after the write. The unbind action clears the mismatch.
- Acceptance: US3-3 and US3-4 for channels. The user docs state the governing rule (FR-035). The glossary entries (Managed field, Mismatch, Re-read Configuration) were added in `/design`; S7 only adjusts them if the wording changes.

**S8: Facility mismatches**
- Type: HITL (F1, F2)
- Layers: Orchestrator (editor `startEdit`) → API → Backend command → Backend domain (core)
- Blocked by: S6
- Test:
  - `compile_saved_facility` equals the editors' previous rebuild for ABS and Panel.
  - A drifted claimed row or mast still yields the original expectation.
  - The "can't check" notice appears.
  - Facility Status is unchanged.
- Acceptance: a drifted facility field shows on the facility card, the overview and the row. Restore stages drafts with `{ facilityId }`, and Edit facility is offered. No accept choice exists (FR-022).

**S9: CDI change**
- Type: AFK
- Layers: Backend domain → Backend command → Component
- Blocked by: S4, S6
- Test: CDI change detection, added and removed paths, `FieldMissing` mismatches with no Restore, every waiting Pending Change becoming a conflict, and `cdiRef` and offsets moving on Save.
- Acceptance: FR-026a, FR-036, FR-037 (bench check with a firmware change).

**S10: [REFACTOR] The catalog reads event usage from the effective trees**
- Type: REFACTOR
- Layers: Backend domain → Backend command
- Blocked by: None
- Test: catalog parity on existing fixtures, including offline nodes and Pending Changes. The private overlay is removed.
- Acceptance: no user-visible change. The catalog is identical. The backlog item "Bowtie catalog reads configuration through the effective view" is resolved.

**S11: Bowtie effects and orphan names**
- Type: AFK
- Layers: Component → Orchestrator → Store → Backend domain
- Blocked by: S4, S10
- Test: the FR-033 removal predicate table, facility and Planning protection, a Save and Discard round trip, and no empty Planning card (SC-008).
- Acceptance: US6.

### Deferred Improvements

- [#33](https://github.com/JohnSL/Bowties/issues/33): replace the draft-store participant contract's optional methods with capability interfaces (ADR-0012 drift).
- [#34](https://github.com/JohnSL/Bowties/issues/34): the legacy single-file `save_layout` path writes outside the journal (ADR-0006 drift).

### Architecture Decisions

- ADR-0015 extension (2026-12-13): the captured layer contract, and the actual-versus-expected grid. A backend-held re-read draft layer was rejected.
- ADR-0004 extension (2026-12-13): mismatches are derived from expectations and effective values. Storing facility-produced values was rejected.
