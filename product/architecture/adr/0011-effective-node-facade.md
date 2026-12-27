# Effective node facade owns per-node persistability

Status: accepted (extends ADR-0004 and ADR-0007)
Date: 2026-05-31

## Context

ADR-0004 introduced `effectiveLayoutStore` as the single read model that
projects the four edit-layer stores plus `nodeTreeStore` into the values
the UI renders. Its surface is intentionally value-shaped:
`effectiveValue`, `effectiveRole`, `slotsByRole`, `isSlotFree`,
`effectiveBowties`. It has no per-node projection.

ADR-0007 introduced the **full-capture threshold** for promoting
discovered nodes into a saved layout:
`fullyCaptured(nodeId) ≡ nodeTreeStore.trees.has(nodeId) ∧ ¬ partialCaptureNodes.has(nodeId)`.
The threshold was located inline in `+page.svelte` as
`fullyCapturedNodeIds` / `unsavedInMemoryNodeIds` derivations, with the
same projection mirrored into `layoutStore.setUnsavedInMemoryNodeIds(...)`
so that `layoutStore.isDirty` could fold it in. `configReadNodesStore`
was not part of the threshold and not an input to the layout facade.

Manual testing of the Spec 014 build surfaced three regressions:

| # | Symptom |
|---|---------|
| R5 | Empty layout + connect → top bar shows "N unsaved changes"; Save promotes nodes whose config was never read. Offline reopen warns the values were not captured. |
| R6 | Clicking an unread real node shows the orange in-memory-changes dot. |
| R7 | Close a layout containing a placeholder, then create a new layout: the old placeholder reappears in the new layout. |

R5 and R6 share a root cause: there is no shared `isPersistableInLayout`
predicate. Save (`canSaveLayoutAction`), the orange dot, the
unsaved-changes count, and the unsaved-new badge each compute their own
slice in different files — they have drifted, and none of them consult
`configReadNodesStore`.

R7 is a related symptom of the same architectural gap: no single owner
enumerates the stores that constitute "a layout's worth of state."
`resetLayoutStateForNoLayout` calls `nodeRoster.replaceLiveRoster([])`,
which deliberately preserves placeholders (correct for refresh /
disconnect), instead of `nodeRoster.clearLayoutScope()`, which fully
clears the layout's roster (correct for close / new). The right method
exists; the wrong one is wired in. When Spec 014 moved placeholders into
`nodeInfoStore`, this reset path silently drifted because no test
enumerates what a layout-close must clear.

## Decision

Extend the layout facade to own **per-node projection** across the same
three layers the value facade already projects, and move lifecycle
**reset enumeration** behind a single orchestrator.

### Per-node facade

Introduce `effectiveNodeStore` (sibling to `effectiveLayoutStore` in
`app/src/lib/layout/`) with the following getters, exposed through
`$lib/layout`:

- `nodeOrigin(key): 'live-only' | 'layout-only' | 'both' | 'placeholder'`
- `isFullyCaptured(key)` — `nodeTreeStore.has(key) ∧ ¬ partialCapture.has(key)` (pins ADR-0007).
- `isConfigRead(key)` — `configReadNodesStore.has(canonical(key))`.
- `isPersistableInLayout(key)` — `isFullyCaptured(key) ∧ (isConfigRead(key) ∨ key.kind === 'placeholder')`.
- `unsavedInMemoryNodeIds` — live keys that are `isPersistableInLayout` and absent from `layoutStore.activeContext.layoutNodeIds`.
- `isDirty` — any persistable in-memory addition OR any draft / metadata / offline-change / layout-struct edit.

Inputs: `nodeTreeStore`, `nodeInfoStore`, `configReadNodesStore`,
`partialCaptureNodesStore` (extracted from a route-local `$state`),
`layoutStore`, `configChangesStore`, `bowtieMetadataStore`,
`offlineChangesStore`. The facade reads only; writes stay with the
existing edit-layer stores.

`partialCaptureNodes` is promoted from a `+page.svelte` `$state` to a
real `partialCaptureNodesStore` so the facade's input set is uniform
and the lifecycle owner has a concrete store to reset.

The four pre-existing per-node-persistability sites all migrate to read
through the facade:

- `+page.svelte`: `fullyCapturedNodeIds` / `unsavedInMemoryNodeIds`
  derivations are deleted; the route and other consumers read
  `effectiveNodeStore.unsavedInMemoryNodeIds` / `.isDirty` directly.
  `layoutStore.isDirty` is narrowed to its true domain — LayoutFile
  struct edits only — and the previous
  `setUnsavedInMemoryNodeIds` mirror sink is removed. The facade is the
  single source of truth for the aggregate in-memory-change signal.
- `configSidebarPresenter.shouldShowConfigNotReadBadge` and
  `buildSidebarNodeEntries.isUnsavedNew`: callers pre-route through
  the facade's `isPersistableInLayout` / `isConfigRead`.
- `saveControlsPresenter.deriveSaveControlsViewState` and
  `changeTrackerStore`: continue to receive a single `layoutIsDirty` /
  `unsavedInMemoryNodeCount` pair; the source of those values is now the
  facade.

### Lifecycle owner

Introduce `layoutLifecycleOrchestrator` with two intent-named methods:

- `resetForNewLayout()` — close / discard / new-layout path. Calls
  `nodeRoster.clearLayoutScope()` (the R7 fix), clears
  `partialCaptureNodesStore`, `bowtieMetadataStore`, `offlineChangesStore`,
  `connectorSelectionsStore`, `configSidebarStore`, and resets
  `layoutStore`. Reprobes live nodes when connected.
- `resetForFreshLiveSession()` — disconnect / reconnect within the same
  layout. Clears live-only state and explicitly preserves placeholders
  via `nodeRoster.replaceLiveRoster([])`.

The two existing `resetLayoutStateForNoLayout` /
`resetFreshLiveSessionState` functions in `offlineLayoutOrchestrator.ts`
move into the lifecycle owner with their callback shapes collapsed —
since `nodeRoster.clearLayoutScope()` already bundles the
nodeInfo / nodeTree / configReadStatus fan-out, most callbacks are no
longer needed.

A test asserts that the orchestrator's reset list matches the facade's
declared input set; adding a new input to the facade without a
corresponding reset entry fails the test.

## Consequences

- **Single source of truth for persistability.** Save, the orange dot,
  the unsaved-count, and the unsaved-new badge all flow from one
  predicate. The R5 / R6 misfires become structurally impossible —
  a node without `configRead` is never `isPersistableInLayout`.
- **R7 is fixed by naming.** The wrong-default
  (`replaceLiveRoster([])`) is replaced by `clearLayoutScope()` in the
  named `resetForNewLayout()` method; callers cannot pick the wrong
  mechanism because the mechanism is no longer at the call site.
- **`partialCaptureNodes` becomes a store.** The route writes to it via
  `partialCaptureNodesStore.replace(set)` instead of a local
  `$state<Set>`. One reactive source, one reset point.
- **`layoutStore.isDirty` is narrowed to struct-only.** The aggregate
  "any in-memory change" signal that the Save button and unsaved-changes
  guard need lives on `effectiveNodeStore.isDirty`; `layoutStore`
  reports only its own domain (the LayoutFile struct). The previous
  `setUnsavedInMemoryNodeIds` mirror — a back-channel that invited
  temporal-coupling bugs via `$effect` ordering — is removed.
- **Lifecycle reset enumeration is testable.** The orchestrator's
  reset list is a single, inspectable structure that the facade's input
  list is pinned against. New inputs to the facade fail loudly if their
  reset is missed.

## Considered alternatives

- **Extend `effectiveLayoutStore` in place.** Rejected: the existing
  store is value-shaped (`effectiveValue`, `slotsByRole`) and already
  near a coherent size. Splitting per-node projection into a sibling
  keeps each file focused; both surface through `$lib/layout`.
- **Backend-owned persistability.** Rejected for the same reason as
  ADR-0004: drafts and config-read status are inherently UI state, and
  the threshold composes them with `nodeTreeStore` / `layoutStore`
  state that already lives on the frontend.
- **Per-store reset registration without an orchestrator.** Rejected:
  decentralises the enumeration that the R7 regression argues should
  be in one place. The orchestrator is the one place a reviewer reads
  to know what "close this layout" means.

## Related

- ADR-0004: Layout facade (effective view store).
- ADR-0007: Full-capture threshold for promoting discovered nodes.
- specs/014-config-modes-placeholders/regression-fix-plan.md (Phase 9).

## 2026-05-31 extension: lifecycle ownership crosses the IPC boundary

### Context

The layout-close path was split across three modules: the route
(`clearActiveLayout`), `offlineLayoutOrchestrator.clearActiveLayoutWithReset`
(which owns the backend `closeLayout` IPC), and
`layoutLifecycleOrchestrator.resetForNewLayout` (which owns the frontend
store wipe). `createNewLayout` in `startupOrchestrator` bypassed the
close path entirely. Backend `close_layout` cleared the active-layout
context but left `node_registry` populated; `save_layout_directory` then
wrote every surviving registry handle (including stale placeholders)
into the new layout file when no `AddNode` deltas existed (the
"brand-new layout, no persisted file" exception). The placeholder
round-tripped back through `open_layout_directory` →
`hydrateOfflineSnapshots`.

### Decision

`layoutLifecycleOrchestrator` owns the **full** layout-close sequence,
both sides of the IPC boundary. Add `layoutLifecycleOrchestrator.closeLayout({ ... })`
that runs (in order) the backend `closeLayout('discard')` IPC, the
backend's registry-clear contract, and the frontend store wipe currently
in `resetForNewLayout`. Fold `clearActiveLayoutWithReset` into the
orchestrator (it has one caller). `createNewLayout` calls
`layoutLifecycleOrchestrator.closeLayout(...)` as its first step so
both sides are clean before `createNewLayoutCapture` /
`saveLayoutDirectory` / `openLayout` run.

Backend: `close_layout` in `layout_capture.rs` calls a new
`node_registry` method that drops placeholder proxies (and any other
layout-scoped registry state). Live discovered nodes either survive
or get re-registered by the next discovery probe — decide based on
whether bus connection state is preserved across the close. The
"brand-new layout, no persisted file → write every handle" exception
in `save_layout_directory` is removed; a new layout with no `AddNode`
deltas writes zero snapshots.

### Consequences

- One named entry point (`closeLayout`) for routes and orchestrators
  to call. No more multi-module assembly at the call site.
- `createNewLayout` cannot leak prior-layout state by construction.
- Backend `close_layout` becomes the single owner of "what does it
  mean for the backend to forget a layout." A test pins the registry
  state after close.
- The R7 regression (placeholder reappears in new layout) is
  structurally impossible: the registry is empty when the new layout
  is saved.
- The save-layout exception that bypassed `permitted_node_keys` for
  brand-new layouts is gone; tests that relied on it need to add
  explicit `AddNode` deltas.

## 2026-06-20 extension: bus disconnect is part of the close lifecycle

**Problem:** ADR-0011's original `closeLayout` decision left the answer to "is bus connection state preserved across the close?" open. The result was a regression: closing a connected layout left `layoutStore.isConnected` as `true` and the connection indicator showing "Online" for the new (empty) layout.

**Decision:** Bus disconnect is part of the layout-close lifecycle and belongs in `layoutLifecycleOrchestrator.closeLayout()`. The method accepts an optional `disconnectBeforeClose?: () => Promise<void>` dep. When `connected` is `true` and the dep is provided, it is called after the backend confirms the close but before the frontend stores are wiped. The route passes `syncSessionOrchestrator.disconnectBeforeLayoutSwitch()`, which tears down the bus and clears the connection indicator without triggering offline rehydration (the layout is being discarded anyway). When `connected` is `false` or the dep is absent, the method behaves as before.

**Invariant:** After `closeLayout` returns `true`, `layoutStore.isConnected` is `false`.

## 2026-06-26 extension: bus-session-scoped stores join the reset enumeration

**Problem:** Spec 016 (live channel state) introduced `eventStateStore` — a session-scoped ledger of PCER events received from the LCC bus. The original wiring left the store uncleared on disconnect, so reconnect surfaced stale occupancy state from the prior session and channel indicators never reverted to ○ when the bus dropped.

**Decision:** Bus-session-scoped stores belong in the lifecycle reset enumeration alongside layout-scoped stores. `eventStateStore.clear()` is invoked from three lifecycle seams that match the existing pattern:

1. `layoutLifecycleOrchestrator.resetForFreshLiveSession()` — connect-side (no-layout reset).
2. The route's `clearLiveState` lambda — disconnect with no offline snapshots, and the `preserved_layout` disconnect branch.
3. The route's `rehydrateOffline` lambda — disconnect with offline snapshots (the bus session ends even though the layout view continues).

The PCER listener itself stays subscribed across disconnect (always-listening per Spec 016); only the ledger is cleared.

**Invariant:** After any disconnect path completes, no bus-session state remains. (Superseded in part 2026-12-27: see the extension below.)

**Why three sites instead of consolidating into the orchestrator alone:** `resetForFreshLiveSession()` early-returns when `hasLayoutFile`, so disconnects with a loaded layout would miss the clear. Rather than restructure the no-layout gate (which has its own correctness reasons), the two route-side disconnect lambdas mirror the connect-side enumeration. A future consolidation (e.g., a dedicated "bus session ended" orchestrator method) is reasonable when there is more than one bus-scoped store to clear; today there is one (YAGNI).

## 2026-12-27 extension: the backend ends bus-session state for readings

Spec 025 replaced `eventStateStore` with `readingsStore`, a mirror of backend readings (ADR-0021). The three clear sites above are gone for it. Ending a connection, explicitly or unexpectedly, stops the readings service, which publishes an empty snapshot. A layout reset clears the mirror and fetches again through `readingsOrchestrator`, a lifecycle participant; it does not clear what the backend has heard on the connection.

## 2026-06-28 extension: dirtyBreakdown and per-bucket aggregation (Spec 018 / S1.2)

**Problem:** The original ADR-0011 named `effectiveNodeStore.isDirty` as the aggregate dirty signal across the three layout layers and the `$lib/layout/` facade (ADR-0004) as the single import surface. The implementation never delivered on that promise: `channelsStore` (Spec 015) and `connectorSelectionsStore` (Spec 014) landed without being wired into the aggregate; `SaveControls.svelte` re-derived counts locally via `deriveSaveControlsViewState` with per-store params; a parallel `changeTrackerStore` was built as an alternate consolidation point and never adopted (its only callers were its own tests); and the close/disconnect/exit prompts called `hasUnsavedPromptChanges` with a mix of aggregate + raw-store flags. Result: closing a layout with channel-only or connector-only edits silently bypassed the unsaved-changes prompt, and the Save/Discard toolbar did not light up on facility-only edits.

**Decision:** The facade owns the question. `effectiveNodeStore.dirtyBreakdown: DirtyBreakdown` is the single typed snapshot of every edit-bearing store; `effectiveNodeStore.isDirty` is derived from it as "any bucket > 0". The shape:

```
DirtyBreakdown {
  config: number;                    // configChangesStore.draftEntries().length
  configNodes: number;               // distinct nodes contributing to config
  metadata: number;                  // bowtieMetadataStore.editCount
  channels: number;                  // channelsStore.editCount
  facilities: number;                // facilitiesStore.editCount
  connectorSelections: number;       // connectorSelectionsStore.editCount
  offlineDrafts: number;             // offlineChangesStore.draftCount
  offlineRevertedPersisted: number;  // offlineChangesStore.revertedPersistedCount
  layoutStruct: number;              // layoutStore.isDirty ? 1 : 0
  unsavedNewNodes: number;           // effectiveNodeStore.unsavedInMemoryNodeIds.length
  unsavedRemovedNodes: number;       // effectiveNodeStore.unsavedRemovedNodeIds.length
}
```

`SaveControls.svelte`, `saveControlsPresenter`, and the route's `promptUnsaved` / window-close handler all consume `effectiveNodeStore.dirtyBreakdown` exclusively. The new `UnsavedChangesDialog.svelte` renders one line per non-zero bucket so the user sees what they are about to discard. The legacy `changeTrackerStore`, `unsavedChangesGuard`, and per-store reads in `SaveControls` are deleted; the inline unsaved-changes dialog markup in `+page.svelte` is replaced by the component.

**Invariant — Single-owner rule:** Every new edit-bearing store MUST be wired into `effectiveNodeStore.dirtyBreakdown` in the same slice it lands. Reviewers reject a store-introducing PR that does not extend the breakdown. The structural prevention is the type: `DirtyBreakdown` is a closed shape, so a new store either has a bucket or is forgotten loudly, not silently.

**Invariant — Snapshot at open:** The dialog captures the breakdown at the moment the user invokes the close action; counts displayed do not change while the dialog is up. `+page.svelte` stores `unsavedDialog.breakdown` alongside the message and proceed callback.

**Why a flat shape rather than nested per-layer:** Buckets correspond to user-meaningful surfaces (config, channels, facilities, …), not to ADR-0004 layers (in-memory drafts / saved baseline / on-bus state). The dialog renders user-facing language; the layered model is an implementation detail of how each bucket is computed. Keeping the shape flat means UI consumers do not need to know which layer a count came from.

**Coupling note:** `dirtyBreakdown` reads ten store getters per access. Each access is O(1) per store plus one O(n) scan over `configChangesStore.draftEntries()` for `configNodes`. Svelte 5 `$derived` callers that read the getter several times per render rely on Svelte's signal memoisation; consumers that need a stable snapshot (e.g. the dialog) should capture once and pass the value down.

## 2026-06-28 extension: backend now mirrors the three-layer projection (ADR-0015)

ADR-0011 named the frontend facade and the three-layer model (saved baseline / in-memory drafts / live-derived) it projects. [ADR-0015](0015-backend-layout-state-single-owner.md) introduces the symmetric backend owner: `bowties_core::layout::state::LayoutState` projects the **same three layers** in the backend (`saved` mirrors disk, `captured` carries fresh-from-bus data not yet persisted, `drafts` mirrors frontend-side edits awaiting save).

The two facades have different shapes — the frontend's is render-oriented (`effectiveValue`, `effectiveRole`, `dirtyBreakdown`, `isPersistableInLayout`); the backend's is persistence-oriented (`cdi_xml`, `config_tree`, `snapshot_for_save`, `record_captured`) — but the underlying ownership pattern is the same: one deep module per side hides the layer-merging logic, and consumers route through the facade instead of re-deriving from the raw layers. Captured-vs-saved precedence on the backend (`captured` wins over `saved` when both have data for a key) is the symmetric counterpart to the frontend's draft-over-baseline precedence (drafts win over the layout file when both have data for a field).

This symmetry is the ADR-0011 invariant scaled to the whole product, not a new commitment in this file; it's recorded here to make the cross-layer pattern explicit for future readers. The actual backend invariants are in ADR-0015's `## Invariants` section.

## 2026-07-03 extension: registry-driven lifecycle dispatch replaces manual enumeration

**Problem:** `layoutLifecycleOrchestrator.resetForNewLayout()` and `resetForFreshLiveSession()` used manual per-store call lists. Adding a new layout-scoped store required remembering to add its reset call to each lifecycle method separately. Six stores had been missed over time (`bowtieCatalogStore`, `saveProgressStore`, `syncPanelStore`, `cdiCacheStore`, `connectorSlotFocusStore`, `eventStateStore` for `resetForNewLayout`), causing stale state to bleed across layout close/open — most visibly, the previous layout's bowtie catalog appeared briefly when opening a new layout.

**Decision:** Replace the manual call lists with a `LayoutScopedParticipant` interface and a registry array. Every layout-scoped store or orchestrator implements the interface (with optional `resetForNewLayout()` and `resetForFreshLiveSession()` methods) and is appended to the `layoutScopedParticipants` array. The orchestrator dispatches to each participant via loop. Adding a new store requires implementing the interface and registering once — the loop handles all lifecycle events, making it structurally impossible to forget an individual event.

The `configReadStatusParticipant` wraps the standalone `clearConfigReadStatus()` function in a thin adapter object to fit the interface.

**Invariant:** Every layout-scoped store or orchestrator that holds state which must not survive a layout close MUST implement `LayoutScopedParticipant` and be appended to the `layoutScopedParticipants` array. The registry-based dispatch tests in `layoutLifecycleOrchestrator.test.ts` spy on every registered participant and assert each is called.

## 2026-12-13 extension: saved node snapshots and `savedReadAt` (Spec 022 / S1)

**Problem:** The node overview needs the node's saved "last read" time (`capturedAt` in `nodes/<key>.yaml`). That value reached the frontend only in the open and save results, and the route kept them in a local `currentLayoutSnapshots` `$state`. Three open callbacks wrote it, and two `afterReset` hooks cleared it outside the participant registry, so it was per-node layout data that sat outside both this facade and the registry.

**Decision:** Promote the snapshots to `layoutNodeSnapshotsStore`, following the same precedent as `partialCaptureNodesStore`. The open workflow (`openOfflineLayoutWithReplay`) and the save workflow (`saveLayoutOrchestrated`) write it with whole copies the backend returned (ADR-0002); it has no setter that takes a locally made value. Views read the time only through `effectiveNodeStore.savedReadAt(key)`, which returns null for nodes not in the saved layout. The store is a `LayoutScopedParticipant` that clears on `resetForNewLayout`. It deliberately has no `resetForFreshLiveSession`, because disconnect rehydrates the offline view from it.

**Scope:** The store holds the saved cell only. An unsaved re-read time stays in the re-read session state (Spec 022 S2/S4) until Save. If the overview must later show the unsaved read time with captured-over-saved precedence, serve that from backend `LayoutState` (ADR-0015) rather than re-implementing the precedence in the frontend.

## Invariants

Structured testable rules for the `/design` audit. Each invariant resolves to OK / Drift / Unknown with file:line evidence.

- `effectiveNodeStore.isDirty` and `effectiveNodeStore.dirtyBreakdown` are the sole aggregate dirty signals for the layout. Adding a new edit-bearing store requires extending the `DirtyBreakdown` shape AND the breakdown computation in the same slice. Audit: grep for additional `isDirty`-style aggregations across stores.
- Consumers asking "is anything unsaved?" read through the `$lib/layout` facade exclusively. Components, routes, and other orchestrators do not re-derive the aggregate from raw stores. Audit: grep for `editCount` / `draftCount` / `isDirty` reads outside `effectiveNodeStore`.
- `layoutLifecycleOrchestrator.resetForNewLayout()` is the single resetter of every layout-scoped store the facade reads. Every layout-scoped store or orchestrator implements `LayoutScopedParticipant` and is registered in the `layoutScopedParticipants` array; the dispatch loop handles lifecycle events and save-delta collection automatically. Adding a new layout-scoped store requires implementing the interface and appending to the array — you cannot forget an individual lifecycle event. Edit-bearing stores also implement `collectDeltas()` on the same interface, and `collectAllSaveDeltas()` dispatches via the same registry. Pinned by the registry-based dispatch tests in [layoutLifecycleOrchestrator.test.ts](../../../app/src/lib/orchestration/layoutLifecycleOrchestrator.test.ts) and [collectSaveDeltas.test.ts](../../../app/src/lib/layout/collectSaveDeltas.test.ts). (Updated 2026-07-03: registry-driven dispatch replaced manual enumeration for both lifecycle resets and save-delta collection.)
- `layoutLifecycleOrchestrator.closeLayout()` is the single entry point for closing a layout across the IPC boundary. Routes and orchestrators call it; they do not assemble the close sequence (backend `close_layout` + frontend store wipe + disconnect) at the call site.
- After `closeLayout()` returns `true`, `layoutStore.isConnected` is `false`. (2026-06-20 extension.)
- After any disconnect path completes, `readingsStore` is empty: the backend publishes an empty readings snapshot (ADR-0021; 2026-12-27 extension).
- `isPersistableInLayout(key) ≡ isFullyCaptured(key) ∧ (isConfigRead(key) ∨ key.kind === 'placeholder')` is the sole predicate for "may this node go into the saved layout?". Save (`canSaveLayoutAction`), the orange in-memory-changes dot, the unsaved-changes count, and the unsaved-new badge all derive from it through the facade.

When extending this ADR with new commitments, add or amend invariants in this section rather than scattering them across the file. Inline "**Invariant:** …" callouts in the extensions remain for reading context, but the `## Invariants` block is the audit target.

