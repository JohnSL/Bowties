# aiwiki/seams.md

Cross-cutting contracts where divergence between participants is the failure mode. Referenced by the `/design`, `/slices`, `/build`, `architecture-first-fix`, and `/feature-finish` skills.

## What counts as a seam

A seam is a contract with:

- **One Owner** — the single module / function / store that owns the contract.
- **≥2 Contributors OR ≥2 Consumers** — multiple participants on one side or the other.
- **Divergence is the failure mode** — if a Contributor isn't registered, or a Consumer re-derives locally, the contract silently breaks and the symptom surfaces far from the cause.

If a contract has only one Contributor and one Consumer, it isn't a seam — it's just an interface. Revisit if a second participant ever appears.

## Per-entry schema

```markdown
## <Seam name>

- **Governing ADR(s)**: ADR-NNNN [, ADR-NNNN]
- **Owner**: <file + symbol + line(s)>
- **Contributors**:
  - <store / module> — <what it contributes> (`path:line` if useful)
- **Consumers**:
  - <reader> (`path:line`) — <what it reads>
- **Per-slice plumbing rule**: <the explicit rule for new work touching this seam>
- **Last-modified**: YYYY-MM-DD  <!-- bumps on any edit to this entry -->
- **Last-audited**: YYYY-MM-DD   <!-- bumps only on a full Owner/Contributors/Consumers re-grep -->

### Notes (optional)
<gotchas, regression history, common bypass patterns>
```

`Last-modified` is cheap and automatic. `Last-audited` is the staleness key — only bump it after grepping current code end-to-end for every Contributor and Consumer. Entries whose `Last-audited` is > 60 days warrant a re-audit.

## Maintenance touchpoints

This file is kept current through normal work, not graduation audits:

- **`copilot-instructions.md` Post-Work Enrichment** — update an entry if you added a Contributor or Consumer.
- **`/build` post-implementation enrichment** — update Contributor / Consumer lists for any seam the slice touched.
- **`architecture-first-fix` post-implementation** — update when the chosen option restores or extends a seam's contract; propose a new entry if the bug exposed an undocumented seam.
- **`/feature-finish` audit** — safety-net pass against the feature diff.
- **Enrichment-gate hook** — blocks turn completion when production code touches a seam-listed Owner or Contributor without a `seams.md` update (or explicit `[seams-unchanged]` override tag).

## Entries

---

## Profile Tree Annotation

- **Governing ADR(s)**: Spec 014 profile-v2 contract
- **Owner**: `annotate_tree` / `apply_event_role` / `apply_field_presentation` / `apply_field_access` ([bowties-core/src/profile/mod.rs](../bowties-core/src/profile/mod.rs)) — applies resolved event-role, field-access, and presentation declarations to the configuration tree
- **Contributors**:
  - [profile-extractions/*/event-roles.json](../profile-extractions/) — bootstrap provenance that classifies exact EventId `childFields` as Producer or Consumer
  - [`.claude/skills/_lib/profile_tools.py`](../.claude/skills/_lib/profile_tools.py) — validates capture-derived event-role and relevance declarations and emits a bootstrap candidate
  - [app/src-tauri/profiles/*.profile.yaml](../app/src-tauri/profiles/) — durable authored product and runtime source of truth after graduation; loaded at the IPC boundary
- **Consumers**:
  - [app/src-tauri/src/commands/cdi.rs](../app/src-tauri/src/commands/cdi.rs) — annotates live configuration trees
  - [app/src-tauri/src/commands/layout_capture.rs](../app/src-tauri/src/commands/layout_capture.rs) — annotates captured/offline trees
  - `channel_events::resolve_event_ids` ([bowties-core/src/channel_events.rs](../bowties-core/src/channel_events.rs)) — resolves role-filtered channel events
  - `TreeLeafRow` ([app/src/lib/components/ElementCardDeck/TreeLeafRow.svelte](../app/src/lib/components/ElementCardDeck/TreeLeafRow.svelte)) — renders integer leaves from the annotated `hint_slider` and read-only Event IDs as selectable, non-editable inputs
- **Per-slice plumbing rule**: Bootstrap candidates preserve capture-derived event-role and relevance scope. Each classified `childField` becomes one EventId-leaf path. After graduation, product-authored field presentation belongs directly in the bundled profile: it may name one integer leaf or one non-replicated group with an immediate integer-leaf child. Group controls apply only to immediate integer leaves; non-integer and nested children are ignored, while eligible-zero and unresolved targets warn without application. Exact leaf presentation overrides its immediate parent group, which overrides the CDI hint. Wildcards, recursive descent, and replicated-group fan-out remain invalid. `field_presentations_applied` counts uniquely annotated leaves after fan-out. Shipping contract tests own bundled behavior; extraction artifacts are not a presentation authority.
- **Field access**: Bundled profiles may declare exact leaf paths in `fieldAccess` with `readOnly: true`. Annotation fans out over repetitions and preserves existing leaf read-only state; unresolved and non-leaf paths warn. This controls editor presentation, not backend write authorization.
- **Last-modified**: 2026-11-08
- **Last-audited**: 2026-10-03

### Notes

Signal-LCC exposed the seam: one replicated `Rule` group contains Consumer `set aspect` beside Producer `aspect is set` / `aspect cleared`. The old assembler discarded `childFields`, emitted duplicate parent targets, and composition's intentional last-write-wins behavior collapsed the Consumer declaration. Leaf targets make the extraction's exact role scope survive assembly and annotation.

Tower-LCC+Q intentionally uses segment/group-wide declarations because each targeted subtree has a single role. Its shipping contract is exercised by `bundled_tower_lcc_plusq_profile_contract.rs`, including all seven declared paths and the representative replicated groups.

---

## Dirty Aggregation

- **Governing ADR(s)**: ADR-0011, ADR-0004
- **Owner**: `effectiveNodeStore` ([app/src/lib/layout/effectiveNodeStore.svelte.ts](../app/src/lib/layout/effectiveNodeStore.svelte.ts))
  - `isDirty` getter (line ~239)
  - `dirtyBreakdown` getter (line ~199) — typed snapshot with per-bucket counts
- **Contributors** (each feeds one bucket into `dirtyBreakdown`):
  - `configChangesStore` ([app/src/lib/stores/configChanges.svelte.ts](../app/src/lib/stores/configChanges.svelte.ts)) — `config` bucket
  - `bowtieMetadataStore` ([app/src/lib/stores/bowtieMetadata.svelte.ts](../app/src/lib/stores/bowtieMetadata.svelte.ts)) — `metadata` bucket
  - `channelsStore` ([app/src/lib/stores/channels.svelte.ts](../app/src/lib/stores/channels.svelte.ts)) — `channels` bucket
  - `facilitiesStore` ([app/src/lib/stores/facilities.svelte.ts](../app/src/lib/stores/facilities.svelte.ts)) — `facilities` bucket, including one per-open conversion persistence marker (Spec 021 S5); never a config/Sync draft.
  - `connectorSelectionsStore` ([app/src/lib/stores/connectorSelections.svelte.ts](../app/src/lib/stores/connectorSelections.svelte.ts)) — `connectorSelections` bucket
  - `pendingChangesStore` ([app/src/lib/stores/pendingChanges.svelte.ts](../app/src/lib/stores/pendingChanges.svelte.ts)) — `pendingDrafts` + `revertedPendingChanges` buckets; `configChanges` (distinct unsaved configuration targets, the Save toolbar count) and `waitingPendingChanges` (saved rows still waiting; shown, not dirty) (Spec 020 E3b-1)
  - `layoutStore` ([app/src/lib/stores/layout.svelte.ts](../app/src/lib/stores/layout.svelte.ts)) — `layoutStruct` bucket
  - Per-node in-memory state — `unsavedNewNodes` + `unsavedRemovedNodes` buckets
  - `capturedChangesStore` ([app/src/lib/stores/capturedChanges.svelte.ts](../app/src/lib/stores/capturedChanges.svelte.ts)) — `capturedChanges` bucket: per-node change counts from a staged re-read (Spec 022 S4). It mirrors the backend captured layer (`LayoutState::has_unsaved_capture`); the Save toolbar and the unsaved-changes dialog add it into the configuration-change count (values not yet saved to the layout), while the bucket stays separate for Discard routing. It also feeds the per-field layer list `effectiveNodeStore.fieldChangeLayers` (a `saved` layer under the baseline, from `savedValueAt`), whose rule `hasUnsavedLayer` drives both the field row's "Read from node: saved → read" marker in `TreeLeafRow` and the amber unsaved dots through `effectiveNodeStore.hasUnsavedValueAt(nodeKey, leaf)` and the shared walker `hasUnsavedInChildren` in `$lib/layout`, used by `configSidebarPresenter` and `TreeGroupAccordion`. Fed by `nodeRereadOrchestrator`, cleared by Save, and its Discard participant awaits the `discard_captured_changes` IPC (`LayoutEditParticipant.discard` may return a Promise).
- **Consumers**:
  - [app/src/lib/components/ElementCardDeck/SaveControls.svelte](../app/src/lib/components/ElementCardDeck/SaveControls.svelte#L74) — toolbar derivation via `dirtyBreakdown` snapshot
  - [app/src/lib/components/UnsavedChangesDialog.svelte](../app/src/lib/components/UnsavedChangesDialog.svelte) — per-bucket breakdown rendering
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte#L193) — `promptUnsaved()` reads `isDirty`
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte#L222) — `hasInMemoryEdits` derivation; `layoutDirty`/`metaDirty` from the `layoutStruct`/`metadata` buckets (Spec 021 S6 removed the raw `layoutStore.isDirty`/`bowtieMetadataStore.isDirty` reads)
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte#L1000) — window-close handler reads `isDirty` + `dirtyBreakdown`
- **Discard counterpart** (Spec 021 S6): every bucket must be served by a `layoutEditParticipants` entry, the pending-revert special phase, or a named exemption in `discardBucketExemptions` ([app/src/lib/orchestration/layoutEditParticipants.ts](../app/src/lib/orchestration/layoutEditParticipants.ts)); `layoutEditParticipants.test.ts` fails on an unclassified bucket. `unsavedNewNodes`/`unsavedRemovedNodes` are exempt pending S7.
- **Per-slice plumbing rule**: When adding a new edit-bearing store, extend `effectiveNodeStore.dirtyBreakdown` with a new bucket AND update the `isDirty` predicate in the same slice, and register a `layoutEditParticipants` discard (or a reasoned exemption). The store must also register a reset callback in `layoutLifecycleOrchestrator.resetForNewLayout()` (Lifecycle Reset seam). Consumers read exclusively through the `$lib/layout` facade — never re-derive from raw stores; `facadeBoundary.test.ts` enforces the import boundary.
- **Last-modified**: 2026-12-17 (Spec 022 S4: `saved` field layer, `TreeLeafRow` consumer); 2026-12-16 (Spec 022 S4: `capturedChanges` bucket, async discard participant); 2026-12-13 (line refs refreshed; Spec 022 plans a `capturedChanges` bucket, which moved to slice S4 by S3 decision D3)
- **Last-audited**: 2026-12-13 (Spec 022 `/design`: all 13 `DirtyBreakdown` keys classified by `layoutEditParticipants.ts:16-37`; no bucket drift)

### Notes

**Regression history (S1 → S1.2)**:

- Spec 018 / S1.1: `facilitiesStore` landed without being wired into `isDirty` / `dirtyBreakdown`. Facility-only edits silently bypassed the Save toolbar and close-prompt. Root cause: pipeline had no step that grepped for actual Consumers when adding a Contributor.
- Pre-S1.2: three diverging readers existed — `SaveControls.svelte` re-derived counts locally via an enumerated param list; `+page.svelte` used a `hasUnsavedPromptChanges()` guard that mixed `isDirty` reads with per-node iteration; `changeTrackerStore` was a parallel unadopted owner.
- S1.2 fixes: `dirtyBreakdown` became a typed snapshot (adding a bucket requires explicit edits to the interface AND the getter); all Consumers route through the facade; `changeTrackerStore`, `unsavedChangesGuard`, and the enumerated-param `deriveSaveControlsViewState` were deleted.

**Test coverage**: `app/src/lib/layout/dirtyAggregate.integration.test.ts` asserts each bucket independently.

Spec 021 S5: `RailroadPanel.migration.integration.test.ts` and
`page.migration.integration.test.ts` trace conversion through rendered cards,
Save/Discard and close prompts. Failed Save retains the marker; successful Save
and Discard acknowledge it. Equivalent reload does not re-dirty; actual reopen
does. Discard preserves converted panels. `effectiveNodeStore` remains the sole
aggregate dirty owner.

---

## Lifecycle Reset

- **Governing ADR(s)**: ADR-0011
- **Owner**: `layoutLifecycleOrchestrator` ([app/src/lib/orchestration/layoutLifecycleOrchestrator.ts](../app/src/lib/orchestration/layoutLifecycleOrchestrator.ts)) — dispatches via the `LayoutScopedParticipant` interface
- **Dispatch mechanism**: Registry-driven. Every layout-scoped store or orchestrator implements `LayoutScopedParticipant` (optional `resetForNewLayout()` and `resetForFreshLiveSession()` methods) and is registered in the exported `layoutScopedParticipants` array. The orchestrator loops over the array for each lifecycle event.
- **Participants** (registered in `layoutScopedParticipants`):
  - `partialCaptureNodesStore` (resetForNewLayout)
  - `layoutNodeSnapshotsStore` (resetForNewLayout → clear; no resetForFreshLiveSession, because disconnect rehydrates from it; Spec 022 S1)
  - `nodeRereadStore` (resetForNewLayout → clear re-read sessions, so a reopened layout shows no summary; no resetForFreshLiveSession; Spec 022 S2)
  - `capturedChangesStore` (resetForNewLayout, resetForFreshLiveSession → clear; the fresh-live dispatch runs only with no layout file loaded; Spec 022 S4)
  - `nodeRoster` (resetForNewLayout → clearLayoutScope, resetForFreshLiveSession → replaceLiveRoster)
  - `bowtieMetadataStore` (resetForNewLayout → clearAll)
  - `pendingChangesStore` (resetForNewLayout → clear)
  - `configChangesStore` (resetForNewLayout → clearAllDrafts)
  - `layoutStore` (resetForNewLayout → reset)
  - `connectorSelectionsStore` (resetForNewLayout, resetForFreshLiveSession → reset)
  - `channelsStore` (resetForNewLayout → reset)
  - `facilitiesStore` (resetForNewLayout → reset)
  - `facilityCascadeOrchestrator` (resetForNewLayout → stopCascade)
  - `configSidebarStore` (resetForNewLayout, resetForFreshLiveSession → reset)
  - `nodeTreeStore` (resetForNewLayout, resetForFreshLiveSession → reset)
  - `bowtieCatalogStore` (resetForNewLayout → reset)
  - `saveProgressStore` (resetForNewLayout → reset)
  - `syncPanelStore` (resetForNewLayout → reset)
  - `cdiCacheStore` (resetForNewLayout → reset)
  - `connectorSlotFocusStore` (resetForNewLayout → reset)
  - `eventStateStore` (resetForNewLayout, resetForFreshLiveSession → clear)
  - `blockSignalsEditorOrchestrator` (resetForNewLayout; Spec 020)
  - `panelEditorOrchestrator` (resetForNewLayout; Spec 021)
  - `facilityDiagramOrchestrator` (resetForNewLayout)
  - `configReadStatusParticipant` (resetForNewLayout, resetForFreshLiveSession → clearConfigReadStatus)
- **Consumers** (callers of `resetForNewLayout()` / `resetForFreshLiveSession()`):
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte) — layout close / new / recovery
  - [app/src/lib/orchestration/layoutLifecycleOrchestrator.ts](../app/src/lib/orchestration/layoutLifecycleOrchestrator.ts) — `closeLayout()` lifecycle chain
- **Per-slice plumbing rule**: When adding a new layout-scoped store, implement `LayoutScopedParticipant` on the store class and append it to the `layoutScopedParticipants` array. The dispatch loop handles lifecycle events and save-delta collection automatically — you cannot forget one. If the store is edit-bearing, also implement `collectDeltas()` on the same interface. Add the store to this seam entry in the same slice.
- **Spec 020 additions (2026-11-22)**: `blockSignalsEditorOrchestrator` is a registered participant (`layoutLifecycleOrchestrator.ts` registry); its reset clears editor steps, Wiring choices, issues and any in-flight preview or compose check.
- **Spec 021 additions (2026-11-25)**: `panelEditorOrchestrator` registers in `layoutScopedParticipants`; a layout reset closes the Panel editor and invalidates in-flight wiring-facts and Done results.
- **Last-modified**: 2026-12-16 (Spec 022 S4: `capturedChangesStore` added); 2026-12-13 (Spec 022 S2: `nodeRereadStore` added, layout-scoped only); 2026-12-13 (Spec 022 S1: `layoutNodeSnapshotsStore` added); 2026-12-13 (participant list completed: editor orchestrators and `facilityDiagramOrchestrator`); 2026-11-25 (Spec 021 S1 additions)
- **Last-audited**: 2026-12-13 (Spec 022 `/design`: list matches `layoutScopedParticipants` in `layoutLifecycleOrchestrator.ts:71-94`)

### Notes

Test file `layoutLifecycleOrchestrator.test.ts` (`describe('registry-based dispatch')`) is the canonical regression suite — it spies on every registered participant and asserts each is called. Existing per-store behavioral tests (e.g., "clears placeholders", "resets channelsStore") verify specific effects.

Prior to 2026-07-03, dispatch was manual enumeration (each store called individually in sequence). This caused `bowtieCatalogStore` and 5 other stores to be missed, allowing stale state to bleed across layout close/open.

---

## Save-Flow Delta Collection

- **Governing ADR(s)**: ADR-0002, ADR-0012
- **Owner**: `saveLayoutOrchestrator` ([app/src/lib/orchestration/saveLayoutOrchestrator.ts](../app/src/lib/orchestration/saveLayoutOrchestrator.ts)) — accepts `deltas: LayoutEditDelta[]` and forwards to the backend
- **Dispatch mechanism**: Registry-driven via the same `layoutScopedParticipants` array used by the Lifecycle Reset seam. Every store that produces edit deltas implements `collectDeltas(): LayoutEditDelta[]` on the `LayoutScopedParticipant` interface. `collectAllSaveDeltas()` ([app/src/lib/layout/collectSaveDeltas.ts](../app/src/lib/layout/collectSaveDeltas.ts)) loops over the registry.
- **Contributors** (stores implementing `collectDeltas()` on the interface):
  - `bowtieMetadataStore` — bowtie-metadata deltas
  - `connectorSelectionsStore` — mode-selection deltas
  - `facilitiesStore` — facility deltas
  - `channelsStore` — channel deltas
- **Consumers**:
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte) — calls `collectAllSaveDeltas()` and passes result to the orchestrator payload
  - Backend `save_layout_with_bus_writes` / `save_layout_directory` IPC commands — consume the aggregated delta array
- **Per-slice plumbing rule**: When adding a new edit-bearing store that must persist via the save flow, implement `collectDeltas(): LayoutEditDelta[]` on the `LayoutScopedParticipant` interface. The store is already registered in `layoutScopedParticipants` (required by the Lifecycle Reset seam), so the dispatch loop picks it up automatically.
- **Last-modified**: 2026-07-03
- **Last-audited**: 2026-11-25

### Notes

Pre-2026-07-03 the aggregation was a manual enumeration of 4 store imports in `collectSaveDeltas.ts`. Adding a store required remembering to add it to both the aggregation function AND the `+page.svelte` call site. The registry-driven approach unifies with the lifecycle registry so a single registration serves both resets and save-delta collection.

---

## Connector Selection Hydration

- **Governing ADR(s)**: ADR-0012
- **Owner**: `connectorSelectionsStore.hydrateFromLayout(layout: LayoutFile)` ([app/src/lib/stores/connectorSelections.svelte.ts](../app/src/lib/stores/connectorSelections.svelte.ts))
- **Contributors** (every layout-open / recovery path that triggers hydration):
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte#L499) — primary layout open
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte#L556) — offline save recovery
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte#L910) — additional recovery path
- **Consumers** (readers of the hydrated selection state):
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte#L1346) — reads `selectedConnectorProfile` derived value
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte#L1368) — calls `loadNode(selectedNodeId, selectedConnectorProfile)`
  - [app/src/lib/components/ConfigSidebar/ConfigSidebar.svelte](../app/src/lib/components/ConfigSidebar/ConfigSidebar.svelte) — slot descriptor surfaces depend on selection
  - [app/src/lib/components/ElementCardDeck/SaveControls.svelte](../app/src/lib/components/ElementCardDeck/SaveControls.svelte#L74) — save recovery re-hydration
- **Per-slice plumbing rule**: Any new layout-open or recovery path must call `connectorSelectionsStore.hydrateFromLayout(layout)` before any Consumer reads the selection. New Consumers must read through the store (not re-derive from `layout.connectorSelections`). New persistence formats must round-trip through `hydrateFromLayout` to confirm the contract holds.
- **Last-modified**: 2026-06-28
- **Last-audited**: 2026-06-28

### Notes

Pre-Spec 014 / S6 the selections were not restored on layout open, leaving slot descriptors blank. The fix made `hydrateFromLayout` the single restore path; this entry exists to prevent regression when new recovery paths are added (e.g., crash recovery, version migration).

## Railroad Channels Panel

- **Governing ADR(s)**: ADR-0013 (channel role / style / ownership / binding); ADR-0004 (`effectiveLayoutStore` derivations); ADR-0003 (`nodeName` adapter)
- **Owner**: `app/src/lib/components/Railroad/RailroadPanel.svelte` composes the Railroad-tab content — Facilities section (`<FacilitiesSection>`) above the hardware-organised Channels table (`<ChannelsPanel>` → `<ChannelRow>` per channel)
- **Contributors** (sources of the panel's rendered state):
  - [app/src/lib/stores/channels.svelte.ts](../app/src/lib/stores/channels.svelte.ts) — `channels` list and the `groupedByHardware` derivation that drives the per-(node, subsystem) group-header rows
  - [app/src/lib/stores/eventState.svelte.ts](../app/src/lib/stores/eventState.svelte.ts) — live occupancy state via `deriveChannelState` and the route-supplied `resolvedEventIds` map
  - [app/src/lib/utils/channelStyles.ts](../app/src/lib/utils/channelStyles.ts) — style-id → producer event-leaf mapping (used by the route when building `resolvedEventIds`)
  - [app/src/lib/stores/facilities.svelte.ts](../app/src/lib/stores/facilities.svelte.ts) — slot-binding state surfaced through `effectiveLayoutStore.channelUsageMap`; populates the "Used by" cell on each `ChannelRow` (Spec 018 / S4)
  - [app/src/lib/layout/effectiveLayoutStore.svelte.ts](../app/src/lib/layout/effectiveLayoutStore.svelte.ts) — `channelUsageMap` getter (single-merge derivation owner per ADR-0004); the route passes a `usedBy(channelId)` resolver down to `ChannelsPanel`. Spec 021 / S2: "Used by" reads `channelUsedBy` (`channelUsedByMap`), which adds block *uses* (ABS `blockSignals.blocks`, panel `entries`) on top of slot usage. `channelUsageMap` stays slot-only because it also drives `unboundChannelsForRole` for the slot pickers, and a facility that uses a block does not take it.
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte) — supplies `nodeName` (per ADR-0003), `daughterboardName(nodeKey, connector)`, and (S4) the `usedBy(channelId)` resolver
- **Consumers** (user-visible surfaces that depend on this panel):
  - The Railroad tab itself — the panel is the canonical hardware-verification surface (US2): a user with a TowerLCC + BOD-* selection can exercise hardware end-to-end without any facility
  - The "Used by" column went from always-em-dash (S3) to live facility-slot consumers (S4); the Wired-status pill on `FacilityCard` now consumes `effectiveLayoutStore.facilityStatus(facilityId)` (S6 D5), which is derived from the same `channelUsageMap` this panel surfaces
  - Composed bowtie cards on the Bowties catalog panel are an additional Consumer surface of S6 wiring — `bowtieMetadataStore.bowtiesForFacility(facilityId)` populates them via the composition seam described in the **Facility Bowtie Lifecycle** entry below
- **Per-slice plumbing rule**: New channel kinds (new `binding.kind` variants) MUST extend `channelsStore.groupedByHardware` (and the `hardwareGroupKey` helper) and `ChannelsPanel.svelte`'s `groupLabel` so they land in their own subsystem row without parallel rendering paths. New Consumers of the panel (a new column, a new badge) MUST source from `channelsStore` / `eventStateStore` / `effectiveLayoutStore` rather than re-deriving from raw stores. New "Used by" sources (anything beyond facility slots) MUST flow through `effectiveLayoutStore` so the resolver prop's signature stays stable.
- **Spec 020 additions (2026-11-22)**: `signalLccRgOutputs` channels group per node under "Signal LCC" (`hardwareGroupKey` returns `${nodeKey}|signal-lcc`; `ChannelsPanel` `groupLabel`/`groupNodeKey`); `ChannelRow` labels the role "Signal" and shows red/green lamp names through `utils/signalOutputLabels.ts`. "Used by" still comes only from slot bindings.
- **Last-modified**: 2026-11-22 (Spec 020 E1a additions)
- **Last-audited**: 2026-11-25

### Notes

Replaces the Spec 015 card-grid layout (`ChannelGroup` / `ChannelCard`, retired in S3). The table layout is grouped by hardware locality so the panel reads as "what hardware is selected + what channels does it expose", which is the question US2 asks. The Used-by column intentionally rendered `—` in S3 because no facility-slot binding existed yet; S4 wired `facilitiesStore` through `effectiveLayoutStore.channelUsageMap` so the column now shows `{facilityName} / {slotLabel}` (semicolon-joined for multi-binding entries) the moment a slot is bound.

## Slot Binding

**Spec 021 S5:** the interactive Block Indicator slot-binding workflows below
are retired historical context. Current Panel/ABS bindings are owned by their
compile-and-stage transactions in `facilityOrchestrator`, with whole-record
agreement checked by core. `FacilitySlot` and Select/Add channel pickers no
longer exist; do not reinstate the old workflow rules.

- **Governing ADR(s)**: ADR-0012 (draft layer — pending edits diffed to deltas); ADR-0013 (role-based binding); ADR-0004 (single-merge derivation owner)
- **Owner**: `app/src/lib/orchestration/facilityOrchestrator.ts` — `selectChannelForSlot({ facilityId, slotLabel, channelId })` (attach-only post-S6) + `removeFromSlot({ facilityId, slotLabel, channelId })` + `addChannelForSlot({...})`. Validates `channel.role === slot.requiredRole` up-front and rejects attaches that would exceed `slot.maxChannels` via `SlotAtMaxError` — the cardinality guard the store's docstring always advertised but the pre-S6 code left unenforced. Rebind was retired in S6 (2026-07-01) per D4: changing a slot's channel is now a two-step Remove-from-slot + Select/Add sequence, and there is no rebind-specific delta or mode flag anywhere in the seam.
- **Contributors** (sources of the binding state):
  - [app/src/lib/stores/facilities.svelte.ts](../app/src/lib/stores/facilities.svelte.ts) — `attachChannel(facilityId, slotLabel, channelId)` / `detachChannel(...)`; pending slot bindings live in `_pendingSlotBindings: Map<facilityId, Map<slotLabel, string[]>>`; `collectDeltas()` diffs against baseline as a set and emits `attachChannelToSlot` / `detachChannelFromSlot` per change.
  - [bowties-core/src/layout/types.rs](../bowties-core/src/layout/types.rs) — `LayoutEditDelta::AttachChannelToSlot { facilityId, slotLabel, channelId }` + `LayoutEditDelta::DetachChannelFromSlot { ... }` (camelCase serde).
  - [bowties-core/src/layout/facilities.rs](../bowties-core/src/layout/facilities.rs) — `apply_facility_deltas(doc, deltas) -> Result<(), FacilityApplyError>` enforces per-slot `max_channels` (rejects attach above cap; idempotent on re-attach; idempotent detach when absent). Called by `app/src-tauri/src/commands/layout_capture.rs` alongside `apply_layout_deltas` in the save flow.
  - [bowties-core/src/behavior_templates.rs](../bowties-core/src/behavior_templates.rs) — `SlotDefinition { label, kind, requiredRole, minChannels, maxChannels }` is the source of cardinality + role data the orchestrator + apply use to validate.
  - [app/src/lib/stores/behaviorTemplates.svelte.ts](../app/src/lib/stores/behaviorTemplates.svelte.ts) — frontend read-only mirror; the orchestrator looks up `requiredRole` + `maxChannels` here for role-match + cardinality validation.
- **Consumers** (user-visible surfaces driven by slot bindings):
  - [app/src/lib/components/Facilities/FacilitySlot.svelte](../app/src/lib/components/Facilities/FacilitySlot.svelte) — empty state shows role-branched "Select channel" / "Add channel" button; filled state shows the bound channel name + live-state label + a Remove-from-slot action (no Rename per S4 D6; no Rebind per S6 D4 — rename lives in the Channels panel; swap = Remove + Select/Add).
  - [app/src/lib/components/Facilities/SelectChannelPicker.svelte](../app/src/lib/components/Facilities/SelectChannelPicker.svelte) — modal picker; route supplies candidates from `effectiveLayoutStore.unboundChannelsForRole(role)`. Confirm enables the moment any candidate is selected; no rebind-mode / current-channel pre-select branch.
  - [app/src/lib/components/Railroad/ChannelRow.svelte](../app/src/lib/components/Railroad/ChannelRow.svelte) — "Used by" cell reads through the `usedBy(channelId)` resolver (wired by the route from `effectiveLayoutStore.channelUsedBy` since Spec 021 / S2); see the **Railroad Channels Panel** seam.
  - [app/src/lib/layout/effectiveLayoutStore.svelte.ts](../app/src/lib/layout/effectiveLayoutStore.svelte.ts) — `channelUsageMap` getter + `unboundChannelsForRole` helper; the route's only read entry-point.
- **Per-slice plumbing rule**: All slot-binding mutations MUST go through `facilityOrchestrator.{selectChannelForSlot, removeFromSlot, addChannelForSlot}`; component layers do not call `facilitiesStore.{attachChannel, detachChannel}` or `channelsStore.{createUserOwnedChannel, removeUserOwnedChannel}` directly. The wire form is always `Vec<String>` bounded by template `max_channels` — never reintroduce `Option<String>` even if a slot is documented as max-1. New facility behaviors that need multi-channel bindings (ABS aspect-slot repeaters) MUST raise their slot's `max_channels` and update the picker filter. No Rename / re-label affordance ever lives on the slot (channel rename is a Channels-panel-only operation); no atomic "rebind" action lives on the slot either (swap = Remove + Select/Add — S6 D4). Every attach path now hooks the Facility Bowtie Lifecycle seam via `composeBowtiesIfWired`; every detach path fires `tearDownFacilityBowties` **before** the detach mutation so teardown sees the still-Wired shape.
- **Spec 020 additions (2026-11-22)**: the `automatic-block-signals` template declares one `signals` slot (role signal-indication, unbounded). Its bindings mirror the channel IDs in the facility's `blockSignals` record; core `check_block_signals_agreement` rejects a mismatch at the end of each delta-apply batch, so AddFacility and its attaches travel in one batch (`facilitiesStore` folds attaches on a pending creation into the AddFacility delta). The ABS `FacilityCard` renders the slot read-only (no Add channel).
- **Spec 021 additions (2026-11-25)**: the `panel` template declares one `lamps` slot (role lamp-indicator, unbounded). Its bindings mirror the entry `lampChannelId`s in the facility's `panel` record; core `check_panel_agreement` rejects a mismatch, a channel on two entries or a duplicate block at the end of each delta-apply batch (attaches on a pending creation fold into AddFacility, as for ABS). Panel lamp channels are created and attached only by `facilityOrchestrator.createPanelFacility`, not by the slot pickers. Blocks are referenced from the record, not bound to a slot.
- **Last-modified**: 2026-11-26 (Spec 021 S5 retirement)
- **Last-audited**: 2026-11-25

### Notes

Cardinality enforcement (D8 in S4) is a three-layer contract: the picker hides ineligible candidates up-front via `unboundChannelsForRole`; the orchestrator throws `RoleMismatchError` on a mismatched role and `SlotAtMaxError` on an over-cap attach before any store write; the backend `apply_facility_deltas` is the last line of defence (rejects attach above `max_channels` even if a stale frontend delta sneaks through). Rebind's retirement (S6 D4) tightened this contract — pre-S6 code side-stepped the orchestrator max-check by relying on Rebind's implicit detach-first, so the guard sat unwritten. Post-S6, the guard is the single mechanism keeping a saved-baseline slot from silently double-binding, so it MUST stay on both attach paths (`selectChannelForSlot` and `addChannelForSlot`). Save flow plumbing lives in `layout_capture.rs::save_layout_directory`, which calls `apply_facility_deltas` immediately before `apply_layout_deltas` against the same delta list (D7).

## Style Constraint Contract

- **Governing ADR(s)**: ADR-0013 (style owns the constraint contract; no transitional double-source)
- **Owner**: `collect_validity_rules` ([bowties-core/src/profile/mod.rs](../bowties-core/src/profile/mod.rs)) — single backend producer of the pre-baked `slot.supported_daughterboard_constraints[].validity_rules` projection that the frontend evaluator reads
- **Contributors** (sources of constraint rules):
  - [app/src-tauri/profiles/RR-CirKits.shared-daughterboards.yaml](../app/src-tauri/profiles/RR-CirKits.shared-daughterboards.yaml) — top-level `styles:` catalog (e.g. `bod-block-detector-input` for BOD-* daughterboards). Style rules without `lineOrdinals` inherit from `channelInputs[].inputs`.
  - Same file — `daughterboards[].validityRules` + `constraintVariants` for non-styled daughterboards (OI-IB-8, OI-OB-8). Fallback path; ignored as soon as a daughterboard's `channelInputs[].style` resolves against the styles catalog.
- **Consumers** (readers of the constraint projection):
  - [app/src/lib/utils/connectorConstraints.ts](../app/src/lib/utils/connectorConstraints.ts) `evaluateConnectorConstraintsForPath` — reads only the pre-baked projection
  - [app/src/lib/components/ElementCardDeck/SegmentView.svelte](../app/src/lib/components/ElementCardDeck/SegmentView.svelte) — applies constraint state to CDI field rendering
  - [app/src/lib/components/ElementCardDeck/TreeGroupAccordion.svelte](../app/src/lib/components/ElementCardDeck/TreeGroupAccordion.svelte), [TreeLeafRow.svelte](../app/src/lib/components/ElementCardDeck/TreeLeafRow.svelte) — visibility / disable / pick-restrict behaviour per field
  - [bowties-core/src/profile/constraint_state.rs](../bowties-core/src/profile/constraint_state.rs) `evaluate_connector_constraints_for_path` / `is_value_compatible` — the core owner of what a field's combined constraint state means (ADR-0013 2026-12-19). `connectorConstraints.ts` mirrors it, pinned by the shared fixtures in `bowties-core/tests/fixtures/constraint_state/`.
  - [bowties-core/src/channel_events.rs](../bowties-core/src/channel_events.rs) `resolve_connector_input_path_prefix` — maps a `ConnectorInput` binding to its line path through `resolved_affected_paths`
- **Per-slice plumbing rule**: New daughterboards whose channels share a style MUST declare the style in the `styles:` catalog (not as inline `validityRules`). Existing daughterboards may carry inline `validityRules` ONLY if they have no `channelInputs[].style` entry. Style additions land in the SAME change as the daughterboard's `channel_inputs[].style` reference — never as a separate transitional commit.
- **Fixture rule** (Spec 022 S6): a change to how rules combine updates `bowties-core/tests/fixtures/constraint_state/` and passes both `cargo test --test constraint_state_fixtures` and `connectorConstraints.test.ts`.
- **Last-modified**: 2026-12-19
- **Last-audited**: 2026-06-28

### Notes

Introduced in Spec 018 / S3 (ADR-0013). The migration was backend-only: the frontend evaluator and CDI field renderers were untouched because rules continue to land in the same `slot.supported_daughterboard_constraints[].validity_rules` projection. The "no double-source" rule is structurally enforced by `collect_validity_rules` returning style rules **instead of** daughterboard rules whenever any `channel_inputs[].style` resolves.

## Layout In-Memory Persistence

- **Governing ADR(s)**: ADR-0015 (single in-memory owner — `LayoutState`); ADR-0009 amendment (narrowed `NodeProxy` scope); ADR-0005 extension (layout module surface gained `LayoutState`)
- **Owner**: `bowties_core::layout::state::LayoutState` ([bowties-core/src/layout/state.rs](../bowties-core/src/layout/state.rs)) — owns the three-layer projection (`saved` mirrors disk, `captured` is fresh-from-bus not yet persisted, `drafts` mirrors frontend edits awaiting save). Held by `AppState::layout_state: Arc<RwLock<Option<LayoutState>>>` ([app/src-tauri/src/state.rs](../app/src-tauri/src/state.rs)).
- **Contributors** (the only legitimate writers of the open layout's persistent in-memory state):
  - [app/src-tauri/src/commands/layout_capture.rs](../app/src-tauri/src/commands/layout_capture.rs) `open_layout_directory` — builds `LayoutState::from_loaded(...)` from `read_capture`'s `LayoutDirectoryReadData` plus the per-node CDI-XML + profile-annotated-tree maps assembled in the same function.
  - [app/src-tauri/src/commands/layout_capture.rs](../app/src-tauri/src/commands/layout_capture.rs) `close_layout` — clears `layout_state` to `None`.
  - [app/src-tauri/src/commands/layout_capture.rs](../app/src-tauri/src/commands/layout_capture.rs) `save_layout_directory` — refreshes `LayoutState.saved` (facilities / channels / bowties / offline_changes) from the just-written documents and calls `clear_drafts()` inline. Without this the saved layer would drift from disk after every save. Introduced by the 2026-07-03 draft-layer activation (ADR-0015 extension). **Atomic-save fold (2026-07-03, ADR-0002 extension):** now applies channel deltas via `layout::channels::apply_channel_deltas` beside `apply_facility_deltas` before writing — the previous parallel post-save write path (`create_channels` / `rename_channel` / `delete_channels` IPCs) was removed. All layout edits — bowtie / connector / facility / channel — travel one delta list through this command.
  - [app/src-tauri/src/commands/sync_panel.rs](../app/src-tauri/src/commands/sync_panel.rs) and [bowties.rs](../app/src-tauri/src/commands/bowties.rs) — Pending Change rows: `set_pending_change` / `revert_pending_change` / bowtie metadata upsert, and row removal after a Sync session build or apply, all through `LayoutState::{upsert_pending_change, remove_pending_changes, set_pending_changes}` (E3b-0, 2026-11-23; the `AppState.offline_changes_cache` copy is gone).
  - **Write path (2026-12-19, ADR-0015 extension):** every app-side write goes through `AppState::layout_write()` → `LayoutWriteGuard` ([app/src-tauri/src/layout_access.rs](../app/src-tauri/src/layout_access.rs)), which sends one `layout-state-changed { revision }` after the lock drops when the layout changed. Raw `layout_state.write()` is forbidden by a source-scan test; every `LayoutState` mutator calls `self.touch()` (source-scan + behavioral tests in `state.rs`).
  - [app/src-tauri/src/commands/layout_drafts.rs](../app/src-tauri/src/commands/layout_drafts.rs) `sync_layout_drafts` / `clear_layout_drafts` — the *frontend-drafts mirror* half of the seam. `sync_layout_drafts(deltas)` calls `LayoutState::sync_drafts` (clones saved facilities+channels, applies deltas via the same `apply_*_deltas` the save flow uses, stores in `drafts.pending_*`). `clear_layout_drafts` drops the drafts. Idempotent w.r.t. any delta set — callers ship the complete current set on every sync. Frontend caller is `facilityOrchestrator.composeBowtiesIfWired` / `tearDownFacilityBowties` and `SaveControls.handleConfirmDiscard`. Introduced by the 2026-07-03 draft-layer activation.
  - [app/src-tauri/src/commands/cdi.rs](../app/src-tauri/src/commands/cdi.rs) `download_cdi` — calls `LayoutState::record_captured(key, CapturedNode { cdi_xml: Some(...) })` after a successful CDI download.
  - [app/src-tauri/src/commands/cdi.rs](../app/src-tauri/src/commands/cdi.rs) `get_cdi_xml` (file-cache hit branch) — same call shape for CDI loaded from the file cache.
  - **Captured layer contract (Spec 022 S3, ADR-0015 2026-12-13 extension).** No caller holds a layer-ambiguous `&mut` tree; `config_tree_mut` is gone. Writers name their intent:
    - [config_read.rs](../app/src-tauri/src/config_read.rs) `commit_first_read` (called from `read_all_config_values`) runs only for a Complete read. It builds the tree (`build_tree_from_values`), annotates it (`apply_profile_metadata_to_tree`) and calls `install_read_tree`, which writes captured only and records `CapturedNode.captured_at` (Spec 022 S2: a failed or cancelled read writes nothing).
    - [reread/mod.rs](../app/src-tauri/src/reread/mod.rs) `apply_reread_read` (Spec 022 S2): a re-read with no changes calls `bowties_core::layout::update_node_captured_at` (journaled, `capturedAt` only), then `set_saved_captured_at` and `set_captured_read_time`. A re-read with changes writes nothing until S4.
    - The `get_node_tree` profile pass and the last-node event-role and profile passes call `annotate_trees`, which writes every tree layer.
    - [sync_panel.rs](../app/src-tauri/src/commands/sync_panel.rs) `fold_leaf_and_baseline_updates`, called from `apply_write_effects`, calls `apply_confirmed_write` / `mark_leaf_read_only`. These update the saved tree, the saved baseline and the captured tree together.
    - `save_layout_directory` stamps each node's `capturedAt` through `resolve_node_captured_at` (read time, else the previous value, else the save time). After writing, it calls `commit_saved_nodes`.
    - `has_unsaved_capture` and `discard_unsaved_captures` exist in core. Their frontend bucket and Discard caller arrive in Spec 022 S4.
  - `node_registry.saved_trees` ([bowties-core/src/node_registry.rs](../bowties-core/src/node_registry.rs)) — NOT a Contributor of the persisted-data seam; it is a separate **load-once seeding cache** populated by the same loop in `open_layout_directory` that feeds `LayoutState`, consumed once when `get_or_create` spawns a fresh `LiveNodeProxy`. Listed here to document the *non*-contribution: any change that promotes `saved_trees` to a parallel source of truth for save is drift.
- **Consumers** (every reader of the open layout's persistent in-memory state):
  - [app/src-tauri/src/commands/layout_capture.rs](../app/src-tauri/src/commands/layout_capture.rs) `proxy_snapshot_data` — falls back to `LayoutState::cdi_xml(key)` when the proxy lacks in-memory CDI bytes. This is the structural cure for the R1/R2 silent-save regressions (ADR-0015).
  - [app/src-tauri/src/commands/cdi.rs](../app/src-tauri/src/commands/cdi.rs) `get_cdi_xml` — consults `LayoutState.cdi_xml(key)` before any disk-based fallback.
  - [app/src-tauri/src/commands/bowties.rs](../app/src-tauri/src/commands/bowties.rs) `build_bowtie_catalog_command` — when `node_registry.get_all_snapshots()` is empty (offline mode), derives per-node config values, profile group roles, and the synthetic `DiscoveredNode` list for slot walking directly from `LayoutState.saved` / `LayoutState.cdi_xml`. Replaces the deleted `AppState::offline_bowtie_data` cache.
  - [app/src-tauri/src/commands/facility_bowties.rs](../app/src-tauri/src/commands/facility_bowties.rs) `compose_facility_bowties` — reads facilities + channels through `LayoutState::effective_facilities()` / `effective_channels()` (drafts-over-saved view). Precedence rule matches `cdi_xml(key)` (captured-over-saved) — the drafts variant is served when present, saved is served otherwise. Introduced by the 2026-07-03 draft-layer activation.
- **Per-slice plumbing rule**: Any new in-memory cache of an open layout's persistent CDI bytes, profile-annotated trees, or saved bowtie / channels / facilities / offline-changes documents MUST live inside `LayoutState` (extending its surface) or document why it is a per-actor working buffer (per ADR-0009 amendment) — never as a parallel `Arc<RwLock<...>>` on `AppState`. Any new "save-flow needs to know X about a node" requirement reads X through `LayoutState`, not the proxy. Any new CDI-arrival seam (file-cache, bus download, future cloud restore) records into `LayoutState` via `record_captured` in the same change. Any new backend read that must observe frontend-side draft edits goes through `LayoutState::effective_*` (2026-07-03 extension). `node_registry.saved_trees` does not grow new readers outside `get_or_create` — if a new "I need the saved tree before any read" requirement appears, the right answer is `LayoutState::config_tree(key)`.
- **Last-modified**: 2026-12-13 (Spec 022 S2: Complete-only read commit through `install_read_tree`; re-read `capturedAt` write). Earlier: 2026-12-13 (Spec 022 S3: captured layer contract and intent-named tree mutators). Earlier: 2026-11-23 (E3b-0: Pending Change rows owned only by `LayoutState`; cache removed). Earlier: 2026-07-03 (draft-layer activation — `DraftLayer` gains `pending_facilities` / `pending_channels`; `sync_drafts` / `clear_drafts` / `effective_facilities` / `effective_channels` added; `save_layout_directory` refreshes the saved layer + clears drafts inline; `facility_bowties.rs` reads through the effective view; ADR-0015 extension recorded — then re-modified same day for the atomic-save fold: `save_layout_directory` now applies `LayoutEditDelta::{CreateChannel, RenameChannel, DeleteChannel}` beside facility deltas; legacy `create_channels` / `rename_channel` / `delete_channels` IPCs removed; frontend collects through the single `collectAllSaveDeltas()` facade — ADR-0002 extension recorded — then re-modified same day again for the read-side referential-integrity guarantee: `read_capture` now normalizes `facilities.yaml` slot bindings against `channels.yaml` via `facilities::normalize_facility_channel_refs`, so `LayoutState.saved` is guaranteed schema-clean; repairs surface through `LayoutDirectoryReadData.load_warnings` → `OpenLayoutResult.load_warnings` → route toast — second ADR-0002 extension recorded)
- **Last-audited**: 2026-11-25

### Notes

**Regression history (R1 / R2, 2026-06-28)**:

- **R1**: Open a saved layout (5 nodes) → connect → edit one field → Save deleted 4 of 5 nodes from disk. **R2**: Tower-LCC silently dropped on every save. Both rooted in the same architectural gap — no single owner for the open layout's persistent in-memory state, so the save flow walked per-node proxies whose `cdi_data` was naturally `None` after every reconnect.
- The R1/R2 behaviour pins live in [bowties-core/src/layout/state.rs](../bowties-core/src/layout/state.rs) (`r1_every_persisted_node_resolves_cdi_xml_after_open`, `r2_captured_cdi_resolves_for_unsaved_node`) and [bowties-core/src/layout/capture.rs](../bowties-core/src/layout/capture.rs) (fingerprint contracts: `cdi_xml_len: Some(N)` ⇒ `"len:N"`, never `"missing"`). These structurally prevent the regression class regardless of which Contributor or Consumer is added later.

**Captured-vs-saved precedence**: `LayoutState::cdi_xml(key)` and `LayoutState::config_tree(key)` always prefer the `captured` layer over the `saved` layer. The slice-1 unit tests in `layout/state.rs` pin this; it is what makes a freshly-downloaded CDI visible to the next save without an intervening persistence step.

**What `SynthesizedNodeProxy` keeps**: placeholder CDI lives in the proxy struct (`cdi_data` / `cdi_parsed` fields), not in `LayoutState`, because an unsaved placeholder has no `LayoutState` entry. This asymmetry is principled per ADR-0009's 2026-06-28 amendment — synthesized proxies are factory-produced passive holders whose fields *are* the truth.

**The deferred 3b consideration**: `LiveNodeProxy::config_tree`, `config_values`, `snip`, `pip_flags` are intentionally NOT in this seam — they are per-actor working buffers for in-progress bus operations, not duplicates of persistent state. The principle test for inclusion in this seam is "could the save flow read this out-of-sync with disk?" — these fields fail that test (the save flow's source is `LayoutState`, not the proxy).

## User-Owned Channel Lifecycle


- **Governing ADR(s)**: ADR-0013 (channel role / style / ownership / binding); ADR-0012 (draft layer); Spec 018 / S5 D2 (atomic Add-channel transaction)
- **Owner**: [app/src/lib/orchestration/facilityOrchestrator.ts](../app/src/lib/orchestration/facilityOrchestrator.ts) — ddChannelForSlot({ facilityId, slotLabel, lampRowNodeKey, rowOrdinal, name? }) for create+claim+bind, 
emoveFromSlot({ facilityId, slotLabel, channelId }) for the inverse. Both treat the channel + facility-slot mutations as a single draft transaction; attach failure rolls back the just-created channel.
- **Contributors** (sources of user-owned channel state):
  - [app/src/lib/stores/channels.svelte.ts](../app/src/lib/stores/channels.svelte.ts) — _pendingCreationDeltas bucket (distinct from the legacy _pendingCreations BOD path); `createUserOwnedChannel({ role, style, binding, name })` builds the channel with `ownership: 'user-owned'` and a freshly-generated UUID id; `removeUserOwnedChannel(id)` drops the same-session draft outright, or routes a persisted user-owned channel through `deleteChannels` so a baseline deletion lands on the next save.
  - [app/src/lib/types/bowtie.ts](../app/src/lib/types/bowtie.ts) — `LayoutEditDelta` union gains `{ type: 'createUserOwnedChannel'; channel }` (camelCase serde matches the Rust counterpart).
  - [bowties-core/src/layout/types.rs](../bowties-core/src/layout/types.rs) — `LayoutEditDelta::CreateUserOwnedChannel { channel }` variant; the `apply_layout_deltas` catch-all branch treats it as a no-op because the mutation lives in `apply_channel_deltas`.
  - [bowties-core/src/layout/channels.rs](../bowties-core/src/layout/channels.rs) — `apply_channel_deltas(doc, deltas) -> Result<(), ChannelApplyError>`; rejects duplicate id (`DuplicateChannelId`); sibling of `apply_facility_deltas`. Called by the save flow ([app/src-tauri/src/commands/layout_capture.rs](../app/src-tauri/src/commands/layout_capture.rs)) BEFORE `apply_layout_deltas` consumes the Vec.
- **Consumers** (user-visible surfaces driven by user-owned channels):
  - [app/src/lib/components/Facilities/AddChannelPicker.svelte](../app/src/lib/components/Facilities/AddChannelPicker.svelte) — modal sub-picker; lists eligible lamp rows from `effectiveLayoutStore.eligibleLampRowsForStyle('single-led-direct-lamp')` (D1 — single-merge owner per ADR-0004).
  - [app/src/lib/components/Facilities/FacilitySlot.svelte](../app/src/lib/components/Facilities/FacilitySlot.svelte) — role-branched empty-state action: producer slots show **Select channel** (S4), consumer slots show **Add channel** (this slice).
  - [app/src/lib/components/Railroad/ChannelRow.svelte](../app/src/lib/components/Railroad/ChannelRow.svelte) — renders the resulting channel under its Direct Lamp Control group with the `USER` ownership badge + lit/unlit state-dot + the lamp-indicator info-icon tooltip (AC #5 discoverability mandate).
- **Per-slice plumbing rule**: User-owned channel creation MUST go through `facilityOrchestrator.addChannelForSlot` so the create + attach pair always lands atomically. Direct calls to `channelsStore.createUserOwnedChannel` from a component layer are an antipattern — the attach would never fire, leaving an orphan draft. Per-slot deletion MUST go through `facilityOrchestrator.removeFromSlot` (it detects `ownership === 'user-owned'` and routes through `channelsStore.removeUserOwnedChannel` so the channel's lifecycle stays tied to its binding). Whole-facility deletion goes through `facilityOrchestrator.removeFacility` (formerly `deleteFacility`), which tears down bowties, deletes the facility, then removes user-owned channels — in that order so the cascade orchestrator cannot see a disappearing channel while the facility's slot bindings still reference it (the cascade's `_reconcile` processes ALL disappearing channel IDs, not just hardware-owned, and would detach/re-teardown if bindings remain). Hardware-owned channels are left alone (their lifecycle follows hardware config, not facility membership). S6 D3 adds a third mandatory consumer: the `facilityCascadeOrchestrator` deletes a facility-bound user-owned channel indirectly by staging the detach from its slot, which trips the S6 removeFromSlot hook.
- **Last-modified**: 2026-11-26 (Spec 021 S4: whole-facility delete is `facilityOrchestrator.removeFacility`; compiled facilities remove their lamp/signal channels in the staging transaction's commit); 2026-07-04 (bugfix — `deleteFacility` now iterates bound slots and deletes user-owned channels via `channelsStore.removeUserOwnedChannel`; previously only `removeFromSlot` handled channel cleanup, leaving orphaned channels on whole-facility deletion.)
- **Last-audited**: 2026-11-25

### Notes

D2 chose the atomic `CreateUserOwnedChannel` delta over the legacy split-IPC path because the regression class "transient inconsistent backend state mid-save" only goes away when both halves travel in the same journal transaction. The legacy `createChannels` IPC remains untouched for S2's hardware-owned BOD auto-create path — a follow-up slice may collapse both onto the delta path, but that work is not in scope here (see `specs/backlog.md`). The D5 deferral (manual `Lamp Selection`) is an architecturally-clean punt: the user's manual edit is what makes the lamp follow the bowtie's commands; future style-driven auto-lock will reuse this seam unchanged.

## Channel Event-ID Resolution

- **Governing ADR(s)**: ADR-0013 (channel role / style / binding); Spec 018 / S5 D6 (shape-agnostic resolver)
- **Owner**: [bowties-core/src/channel_events.rs](../bowties-core/src/channel_events.rs) — `resolve_event_ids(tree, path_prefix, role, leaf_index_map) -> HashMap<String, String>` collects EventId leaves under `path_prefix` matching `role`, indexes them by the supplied map, and reads each leaf value directly; callers pass `LayoutState::effective_config_tree` when drafts and Pending Changes must win over committed values (Spec 020 E3b-1).
- **Contributors** (sources of the per-binding path prefix):
  - [bowties-core/src/channel_events.rs](../bowties-core/src/channel_events.rs) — `resolve_connector_input_path_prefix(tree, connector, input)` (producer-side, S2 slot lookup) + `resolve_lamp_row_path_prefix(tree, row_ordinal)` (consumer-side, walks `Direct Lamp Control/Lamp#N`).
  - [app/src-tauri/src/commands/channel_events.rs](../app/src-tauri/src/commands/channel_events.rs) — `resolve_channel_event_ids` IPC command; `ChannelResolutionRequest` carries `binding` (tag-discriminated union mirroring `ChannelBinding`) + `role` + `leaf_index_map`; dispatches per `binding.kind` and returns the resolved map per channel.
  - [app/src/lib/orchestration/eventStateOrchestrator.ts](../app/src/lib/orchestration/eventStateOrchestrator.ts) — frontend payload builder; picks `role: 'producer'` for `block-occupancy` channels and `role: 'consumer'` for `lamp-indicator` channels; pulls the leaf-index map from `getStyleEventMapping(channel.style)` (using `producerLeafIndex` / `consumerLeafIndex` per role).
  - [app/src/lib/utils/channelStyles.ts](../app/src/lib/utils/channelStyles.ts) — `STYLE_EVENT_MAPPINGS` is the single source of truth for "style → state-name → leaf ordinal". Each entry carries either `producerLeafIndex` OR `consumerLeafIndex` (mutually exclusive per state).
- **Consumers** (readers of the resolved map):
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte) — calls `resolveChannelEventIds(channels)` whenever channels exist + a node tree is available; result threads into `RailroadPanel` → `ChannelsPanel` → `ChannelRow` and into `FacilityCard` → `FacilitySlot` (filled state).
  - [app/src/lib/components/Railroad/ChannelsPanel.svelte](../app/src/lib/components/Railroad/ChannelsPanel.svelte) — per-channel `channelStates` derivation pairs the resolved map with `eventStateStore` PCERs via `deriveChannelState(events, positive, negative, role)` (role discriminator picks `occupied/clear` vs `lit/unlit`).
  - [app/src/lib/components/Facilities/FacilityCard.svelte](../app/src/lib/components/Facilities/FacilityCard.svelte) — same derivation for the filled-slot display.
- **Per-slice plumbing rule**: A new `binding.kind` MUST add a sibling `resolve_<kind>_path_prefix` in [bowties-core/src/channel_events.rs](../bowties-core/src/channel_events.rs) and extend the IPC command's dispatch — never inline a new prefix walker at the call site. A new role MUST update `ChannelResolutionRole` (Rust) + the orchestrator's role mapping + the `deriveChannelState` signature in lockstep so the resolver-shape invariant (one shape-agnostic core + per-shape adapters) survives.
- **Spec 020 additions (2026-11-22)**: `resolve_signal_lcc_rg_outputs_path_prefix` (`bowties-core/src/channel_events.rs`) is an explicit contributor that returns no path, and `commands/channel_events.rs` has a matching `ChannelResolutionBinding::SignalLccRgOutputs` arm, so signal channels resolve to an empty `event_ids` map until live observation (Spec 020 E4). The frontend `eventStateOrchestrator` does not send this kind yet.
- **Last-modified**: 2026-11-22 (Spec 020 E1a additions)
- **Last-audited**: 2026-11-07

### Notes

S5 generalised what S2 had inlined for the connector-input + producer case. The shape-agnostic resolver's invariant: under a given `path_prefix`, collect leaves matching `role` (filtering out `EventRole::Ambiguous` and unmatched), then look each up in `leaf_index_map` by state name. The IPC command never returns a partial map — every channel that resolves at all returns its complete state-name → eventId mapping. Channels whose binding doesn't resolve (e.g. node tree unavailable) return an empty map so the consumer surface degrades to `unknown` rather than crashing.

## Replication Instance Traversal

- **Governing ADR(s)**: ADR-0013 (channel role / style / binding — anticipates multiple `binding.kind` values that address replicated CDI groups)
- **Owner**: [bowties-core/src/node_tree.rs](../bowties-core/src/node_tree.rs) `replication_instances(parent, name) -> Vec<&GroupNode>` + [app/src/lib/types/nodeTree.ts](../app/src/lib/types/nodeTree.ts) `replicationInstances(parent, name): GroupConfigNode[]` — the only sanctioned way to enumerate the instances of a CDI replicated group. Both encapsulate the wrapper invariant produced by `build_children`.
- **Contributors** (the wrapper invariant they encapsulate):
  - [bowties-core/src/node_tree.rs](../bowties-core/src/node_tree.rs) `build_children` — for any CDI `<group replication="N">` with stride > 0, emits a single wrapper `GroupNode { instance: 0, replicationOf: name, children: [instance1..N] }` directly under the parent. Instance groups are the wrapper's children, never the parent's. (See the `if effective_replication > 1` branch.)
  - Hand-built test fixtures sometimes emit instances as direct siblings of the parent (no wrapper). The helpers accept both shapes so fixtures don't have to mirror the build-children topology.
- **Consumers** (every reader that addresses replicated-group instances):
  - [bowties-core/src/channel_events.rs](../bowties-core/src/channel_events.rs) `resolve_lamp_row_path_prefix` — locates `Direct Lamp Control/Lamp#N` for the `lampRow` binding shape.
  - [app/src/lib/layout/effectiveLayoutStore.svelte.ts](../app/src/lib/layout/effectiveLayoutStore.svelte.ts) `eligibleLampRowsForStyle` — enumerates eligible lamp rows for the Add-channel picker; pairs each with its `getInstanceDisplayName` label (so the picker shows `"Up Main Block 5 (7)"` when the user has set Lamp Description).
  - [app/src/lib/types/nodeTree.ts](../app/src/lib/types/nodeTree.ts) `groupReplicatedChildren` — Config tab's renderer; predates the helper but encodes the same invariant (will be migrated to call `replicationInstances` if a third call site materialises).
- **Per-slice plumbing rule**: A new `binding.kind` that addresses a replicated CDI group (signal masts, aspect rows, etc. on the S6+ roadmap) MUST use `replication_instances` / `replicationInstances` and MUST NOT hand-roll wrapper detection at the call site. New test fixtures for replicated groups SHOULD use the real wrapper shape so the bug class fixed by the Spec 018 quickchange (sibling-only traversal silently returning the wrapper) cannot regress.
- **Last-modified**: 2026-06-30 (introduced — Spec 018 quickchange after Add-channel picker showed only 1 lamp for a 16-lamp Signal-LCC)
- **Last-audited**: 2026-06-30

### Notes

Before this seam existed the wrapper invariant was rediscovered (and partially encoded) in three independent places — `groupReplicatedChildren`, `resolvePillSelectionsForPath`, and the Spec 018 / S5 lamp-row enumeration. The latter two synced-up over time, but the S5 derivation and `resolve_lamp_row_path_prefix` both inspected only segment-level siblings; against the real `build_children` output that meant they each returned exactly one ordinal-1 hit (the wrapper itself). The shared helper makes the wrapper invariant a named, tested rule that future shapes inherit for free.


## Canonical Panel Migration (Spec 021 S5)

- **Governing ADRs**: ADR-0012 and ADR-0015, 2026-11-26 extensions.
- **Owner**: core `layout/panel_migration.rs::migrate` for pure conversion; `facilitiesStore` for the per-open persistence marker.
- **Contributors**: normalized facilities/channels, saved board names and bowtie metadata from `read_capture`; `LayoutState::from_loaded`; canonical saved Tauri facilities/channels listings; `offlineLayoutOrchestrator` begin-open and `saveLayoutOrchestrated` acknowledgement.
- **Consumers**: existing route toasts, Panel cards, aggregate Save/close presentation, and preserved Bowties names.
- **Rule**: no compile, event allocation, configuration draft or Sync work during conversion. First accepted same-panel block/lamp wins with explicit warning; malformed/block-less records are reported/dropped; shared blocks across panels are valid. Failed Save retains the marker; Discard keeps panels; equivalent reload stays acknowledged, actual legacy reopen re-dirties.
- **Tests**: `panel_migration_load.rs`, `commands::facilities::tests`, `RailroadPanel.migration.integration.test.ts`, `page.migration.integration.test.ts`.
- **Last-modified**: 2026-11-26
- **Last-audited**: not fully audited (bounded S5 wiring trace only)

## Facility Bowtie Lifecycle (retired 2026-11-26)

The following is historical context, not an active plumbing requirement.
Spec 021 S5 removed both composers, their API/IPC and all slot-picker callers.
Migration preserves names/events and clears only retired backlinks. Panel/ABS
use the existing compile-and-stage/removal transactions; manual bowties remain.

- **Governing ADR(s)**: ADR-0004 (ffectiveLayoutStore single-merge derivation owner); ADR-0011 (aggregate dirty signal); ADR-0012 (draft layer); ADR-0013 (channel role / style / binding); Spec 018 / S6 D1, D2, D5, D6
- **Owner**: [app/src/lib/orchestration/facilityOrchestrator.ts](../app/src/lib/orchestration/facilityOrchestrator.ts) `composeBowtiesIfWired(facilityId)` + `tearDownFacilityBowties(facilityId)` + `removeFacility({facilityId})` (Spec 021 S4 rename of the `deleteFacility` wrapper; facilities with no `panel`/`blockSignals` record take this generic teardown path). Compose is guarded by `effectiveLayoutStore.facilityStatus(facilityId) === 'Wired'`; teardown is guarded by `bowtieMetadataStore.bowtiesForFacility(facilityId)` (empty ⇒ no-op).
- **Contributors** (sources of the composition + teardown state):
  - [bowties-core/src/facility_bowties/mod.rs](../bowties-core/src/facility_bowties/mod.rs) `compose_bowtie_ops(facility, template, channels, producer_event_ids, per_node_cdi, consumer_leaf_index)` — deepest layer; owns the "two bowties per Block Indicator, event IDs adopted from the producer (D6), name derived from the state mapping" contract. Returns `Vec<CompositionOp>` where each op carries the consumer leaf path, consumer leaf space/address, producer event-id bytes, bowtie name, and `createdByFacility` back-reference.
  - [app/src-tauri/src/commands/facility_bowties.rs](../app/src-tauri/src/commands/facility_bowties.rs) `compose_facility_bowties(facility_id) -> Vec<CompositionOp>` IPC — reads facilities + channels through `LayoutState::effective_facilities()` / `effective_channels()` (drafts-over-saved view, 2026-07-03 bugfix) so freshly-added draft facilities/channels are visible; still consults `LayoutState` for the template registry and per-node CDI trees. The frontend orchestrator calls `syncLayoutDrafts` before every invocation so pending edits are mirrored into `LayoutState.drafts` first. Dispatches into `compose_bowtie_ops`.
  - [app/src/lib/api/facilityBowties.ts](../app/src/lib/api/facilityBowties.ts) `composeFacilityBowties(facilityId)` TS wrapper.
  - [app/src/lib/api/layout.ts](../app/src/lib/api/layout.ts) `syncLayoutDrafts(deltas)` / `clearLayoutDrafts()` TS wrappers — 2026-07-03 bugfix. The orchestrator calls `syncLayoutDrafts` before every compose IPC (both compose and teardown paths); Discard fires `clearLayoutDrafts`. See the **Layout In-Memory Persistence** seam for the backend half.
  - [app/src/lib/stores/bowtieMetadata.svelte.ts](../app/src/lib/stores/bowtieMetadata.svelte.ts) `createBowtie(hex, name, { createdByFacility })` propagates the back-reference through pending edits + `collectDeltas`'s `LayoutEditDelta::createBowtie` emitter; `bowtiesForFacility(facilityId)` returns the effective back-reference view (baseline + pending create — pending delete).
  - [bowties-core/src/layout/types.rs](../bowties-core/src/layout/types.rs) — `BowtieMetadata.created_by_facility: Option<String>` (D1 single back-reference site); `LayoutEditDelta::CreateBowtie { created_by_facility: Option<String> }` mirror; propagated by `apply_layout_deltas`.
  - [app/src/lib/stores/configChanges.svelte.ts](../app/src/lib/stores/configChanges.svelte.ts) — composition writes flow through this store via `configEditor.applyEdit` on the consumer leaves (D6 — never the producer's leaves).
  - [app/src/lib/layout/effectiveLayoutStore.svelte.ts](../app/src/lib/layout/effectiveLayoutStore.svelte.ts) `facilityStatus(facilityId)` (D5) — sole reader for the Wired / Incomplete pill; guards the compose invocation.
  - [bowties-core/src/layout/state.rs](../bowties-core/src/layout/state.rs) `LayoutState::record_discovered_roles()` / `discovered_roles()` / `clear_discovered_roles()` — protocol-discovered role classifications (from catalog rebuilds) flow through LayoutState instead of a stale catalog side-channel. The save flow merges `discovered_roles()` into `bowties.role_classifications` with `or_insert_with` (user-explicit classifications win). Cleared after save.
- **Consumers** (user-visible surfaces driven by facility bowtie lifecycle):
  - [app/src/lib/components/Facilities/FacilityCard.svelte](../app/src/lib/components/Facilities/FacilityCard.svelte) — status pill reads `effectiveLayoutStore.facilityStatus` (D5), no local `\` slot-fullness check.
  - The Bowties catalog panel surfaces the composed bowtie cards from `bowtieMetadataStore.getMetadata(hex)` — cards created by `composeBowtiesIfWired` appear in the draft layer immediately (revertable via Discard, persisted on Save).
  - The producer's occupancy events now drive the consumer's Lamp On / Lamp Off leaves through the bus without any Bowties-side mediation, once the composed edits reach the Signal-LCC node.
- **Per-slice plumbing rule**: Composition MUST NOT introduce any new save-flow ordering — every leaf write flows through `configEditor.applyEdit` (which the config-edit save path already picks up) and every bowtie registration flows through `bowtieMetadataStore.createBowtie` (whose `collectDeltas` already threads through the delta save path). Teardown reversal MUST go through the shared `resetComposedLeavesForFacility(facilityId)` primitive rather than open-coding leaf resets — that primitive owns the two-strategy lookup: composer-forward when the facility is still Wired (fast + precise, requires intact structure) and a metadata-driven `bowtieMetadataStore.bowtiesForFacility(facilityId)` + `nodeTreeStore.trees` scan when the facility is Incomplete at teardown time (works after ghost-binding repair or when a cascade detached first). New callers that un-Wire a facility (spec 019+ cascade sources, new lifecycle transitions) MUST invoke `tearDownFacilityBowties` and MUST NOT skip it to "avoid the search" — the search is the invariant that keeps composition side effects reversible from every state. New behavior templates that need composition MUST return their state-mapping through `BehaviorTemplate.mapping` so the same composer covers them (no per-template composition modules). **2026-07-03 addition:** every path that will call `composeFacilityBowties` MUST first call `syncLayoutDrafts(collectDeltas)` (via the orchestrator's `syncDraftsForComposition` helper) so the backend's effective view reflects frontend drafts. The Wired-guard cheaply skips both calls when the facility isn't Wired.
- **Spec 020 additions (2026-11-22)**: `BehaviorTemplate::composes_bowties()` (mapping non-empty) gates composition; `compose_bowtie_ops` and the `compose_facility_bowties` command return no ops for templates without a mapping (Automatic Block Signals). The mapping rule above applies to bowtie-composing templates only (ADR-0012 2026-11-22 extension). `applyConfigEdits` in `facilityOrchestrator.ts` is the shared applier used by `applyCompositionOps` and `createBlockSignalsFacility`.
- **Last-modified**: 2026-11-26 (Spec 021 S5 retirement)
- **Last-audited**: 2026-11-25

### Notes

D6 pins the write direction: the composed bowtie ADOPTS the producer channel's existing event IDs (never regenerates them) and writes them onto the consumer's Lamp On / Lamp Off leaves. This matches LCC's producer-identifies / consumer-subscribes contract and matches the `resolution.writeTo === 'consumer'` case that `BowtieCatalogPanel.handleNewConnection` already honours for manual bowtie creation. Teardown is the exact inverse: `generateFreshEventIdForNode` produces a new unique event ID and writes it onto the same consumer leaves, breaking the bus routing. Both compose and teardown live in the draft layer; the toolbar's Save / Discard controls apply / revert everything together via `effectiveNodeStore.dirtyBreakdown` (ADR-0011).

**2026-07-03 consolidation — `resetComposedLeavesForFacility` two-strategy lookup.** The original T13 design assumed teardown would always run against a still-Wired shape (called from `removeFromSlot` before detach), so it re-derived leaves via the backend composer and rejected the alternative "scan every node's CDI for leaves currently holding the bowtie's event id" on the grounds that the search duplicated the composer's knowledge and was slower. That assumption held for user-initiated detach but broke down for two other paths: (a) the runtime hardware-channel cascade in `_cascadeDetach`, which detaches first and then calls teardown against an Incomplete facility; and (b) the 2026-07-03 load-time repair for ghost bindings on disk (`reconcileDanglingChannelRefsOnLoad`), which cannot resurrect the ghost channel to make the composer succeed. Both paths hit the pre-2026-07-03 non-Wired teardown branch, which deleted metadata rows but never touched the composed consumer leaves; those leaves survived save+reopen and the backend's CDI-scan catalog re-produced the bowtie as an auto-discovered card, so the user saw the Bowties view change between saving and reopening the same layout. The consolidated primitive keeps the composer-forward path for still-Wired callers (unchanged behaviour, unchanged cost) and adds the metadata-driven fallback for Incomplete callers — the search is only slower in absolute terms and only runs when the facility structure isn't intact enough for the composer, which is exactly when the search is the only correct move. The runtime cascade's ordering asymmetry (`_cascadeDetach` detaches then tears down while `removeFromSlot` tears down then detaches) becomes moot: both callers converge on the same primitive and produce the same drafts.

## Hardware Channel Cascade

**Spec 021 S5 current rule:** `_cascadeDetach` stages membership detaches only.
It does not consult status, compose bowties, delete metadata or reset events.
Canonical open/list normalization means the defensive load pass normally
finds no dangling bindings. Historical teardown/repair explanations below
describe the retired Block Indicator flow, not current plumbing requirements.

- **Governing ADR(s)**: ADR-0011 (aggregate dirty signal — no new bucket needed); ADR-0012 (draft layer — cascade side effects appear next to their trigger, atomic on Save, revertable on Discard); Spec 018 / S6 D3
- **Owner**: [app/src/lib/orchestration/facilityCascadeOrchestrator.svelte.ts](../app/src/lib/orchestration/facilityCascadeOrchestrator.svelte.ts) `startCascade()` / `stopCascade()` + `reconcileDanglingChannelRefsOnLoad()`. Owns a private last-seen channel-id `Set<string>` and an `\.root` subscription to `channelsStore.channels`; on every transition it diffs the id set and drives the cascade for disappearing ids. Shares its detach + teardown side-effect logic through the private `_cascadeDetach(lostIds)` helper so the load-time repair path reuses the same seam.
- **Contributors** (sources of the cascade trigger + effects):
  - [app/src/lib/stores/channels.svelte.ts](../app/src/lib/stores/channels.svelte.ts) — the `channels` list transition is the trigger. Both the S2 legacy `deleteChannels` path (BOD daughter-board clear) and the S5 `removeUserOwnedChannel` path emit id-set changes the cascade observes.
  - [app/src/lib/stores/facilities.svelte.ts](../app/src/lib/stores/facilities.svelte.ts) `detachChannel(facilityId, slotLabel, lostChannelId)` — staged for every slot binding that referenced a disappearing channel.
  - [app/src/routes/+page.svelte](../app/src/routes/+page.svelte) — sequences `channelsStore.loadChannels()` + `facilitiesStore.loadFacilities()` with `Promise.all` on layout open, then invokes `reconcileDanglingChannelRefsOnLoad()` before `startCascade()`. This is the load-time entry point.
- **Consumers** (user-visible surfaces driven by the cascade):
  - [app/src/lib/components/Facilities/FacilityCard.svelte](../app/src/lib/components/Facilities/FacilityCard.svelte) — status pill flips Wired → Incomplete the moment the cascade lands.
  - The toolbar's Save / Discard controls surface the cascaded edits via `effectiveNodeStore.dirtyBreakdown` — the user sees "N facility edits, M bowtie edits, K config edits" appear together and can revert everything with a single Discard.
- **Per-slice plumbing rule**: Cascade side effects MUST be staged in the appropriate draft stores (`facilitiesStore`, `bowtieMetadataStore`, `configChangesStore`) so they are visible immediately, atomic on Save, and revertable on Discard. On-save "fixup" cascades that only appear at commit time are explicitly ruled out (ADR-0012 extension 2026-07-01). New cascade sources (future spec 019+ hardware seams) MUST plug into `facilityCascadeOrchestrator` via the same diff-based subscription pattern; do not create parallel Svelte effects that mutate the same draft stores. Load-time repairs of orphan slot bindings MUST also flow through the cascade orchestrator via `reconcileDanglingChannelRefsOnLoad()` so a dangling reference cleaned up on open ships as a normal `detachChannelFromSlot` draft — never a silent in-memory-only mutation. The cascade is mounted alongside `loadFacilities()` / `loadChannels()` in the layout-open lifecycle and torn down by `layoutLifecycleOrchestrator.resetForNewLayout()` — new lifecycle transitions MUST preserve both hooks.
- **Last-modified**: 2026-11-26 (Spec 021 S5: membership-only cascade)
- **Last-audited**: 2026-07-01

### Notes

D3 chose the frontend diff-based orchestrator over a backend save-flow fixup because the cascade must be visible NEXT to its trigger, not at commit time. If the user clears a BOD daughter-board on a Wired facility and the resulting detach + teardown only appeared on Save, the Discard button would silently un-Wire the facility while restoring the daughter-board — a surprising side effect. The frontend orchestrator makes the cascade a first-class part of the draft transaction: the same Discard that restores the daughter-board also restores the facility's Wired state and the composed bowtie cards. User-owned channels that disappear via `removeUserOwnedChannel` do NOT re-trigger the cascade meaningfully because their removal is already the outcome of a `removeFromSlot` call (which already ran teardown before deleting the channel) — the diff still sees the id disappear but there are no bindings to detach and no facility to tear down.

**2026-07-03 extension — load-time dangling-ref repair.** The pre-018 `list_facilities` IPC hydrates the frontend baseline from `facilities.yaml` directly and does NOT run `normalize_facility_channel_refs`. Backend readers that go through `LayoutState.effective_facilities()` (composer, catalog rebuild, sync) see the normalised view because `read_layout_capture` cleans the doc before publishing `LayoutState.saved`. That asymmetry surfaced as a three-part user-visible bug when a layout carried orphan bindings from the earlier split-write channel-save regression: the ghost id counted against the slot cap (blocking `addChannelForSlot`), the effective facility looked Wired against a phantom consumer (routing `deleteFacility` through the composer, which errored with "has no consumer channel"), and no dirty flag was set so the toast copy "Save to persist the cleanup" was a lie. `reconcileDanglingChannelRefsOnLoad` restores seam symmetry by staging a normal `detachChannelFromSlot` draft for every dangling binding at load time — the same seam the runtime cascade uses. Fixing the frontend baseline read path (routing `list_facilities` through `LayoutState.effective_facilities()`) remains as a separate backlog item; the load-time repair is orthogonal to that and stays useful even after the backend seam is symmetric, because it converts silent auto-repair into a user-visible, saveable, discardable draft edit.


## Config Draft Backend Mirror (retired 2026-11-23; partly revived 2026-12-19)

Retired by Spec 020 E3b-1 as a *write* path. Configuration drafts are not written while editing; every Save records them as Pending Changes and a connected Save writes them through the one writer. See the **Pending Changes** entry and ADR-0001 (2026-11-23 extension).

**2026-12-19 audit (Spec 022 S6):** the read-only mirror is live. `syncLayoutDraftsToBackend` (`orchestration/facilityOrchestrator.ts`) pushes the complete draft set, which is config drafts (`LayoutState::sync_config_drafts`) plus facility, channel and node-mode selection deltas (`sync_drafts`), so `effective_config_tree` / `effective_channels` / `effective_node_mode_selections` include unsaved edits. Callers: facility composition (`syncDraftsForComposition` delegates) and the debounced push in `mismatchRefreshOrchestrator`. It feeds derived reads only (composition, mismatches); it never writes to a node. See **Managed-field Mismatches**.


## Managed-field Mismatches

- **Governing ADR(s)**: ADR-0004 (2026-12-13 extension + 2026-12-19 / 2026-12-20 amendments: derived, never stored, read through the facade, one refresh owner; S8 facility expectations, can't check, pin clashes); ADR-0013 2026-12-19 and 2026-12-20 note (lamp pin is node-owned) (one core definition of constraint state); ADR-0015 2026-12-19 (`layout-state-changed`)
- **Owner**: `bowties_core::managed_fields` ([bowties-core/src/managed_fields/mod.rs](../bowties-core/src/managed_fields/mod.rs)) — `layout_expectations` (the one source: channel + facility expectations + `unchecked`; S8), `managed_field_expectations` (channels), `check_expectations` (the only compliance rule, via `profile::constraint_state::is_value_compatible`), `derive_mismatches` / `derive_layout_mismatches`, `hidden_leaf_paths`, `managed_field_summary`.
- **Contributors** (inputs to expectations and effective values):
  - Slot projection (`collect_validity_rules`) + `profile::constraint_state` — see **Style Constraint Contract**
  - `LayoutState::effective_channels` (channel `ConnectorInput` bindings), `effective_node_mode_selections` (draft node-mode deltas mirrored by `sync_drafts`), `effective_config_tree` (captured/saved → waiting Pending Changes → config drafts)
  - `syncLayoutDraftsToBackend` — the draft push (see **Config Draft Backend Mirror**)
  - `facility_check::compile_saved_facility` (S8): Fixed expectations from the pure emit stages over saved inputs; `node_read` paths (the Panel lamp pin) never become expectations; `CannotCheck` → `unchecked`
  - `facility_check::panel_pin_clashes` over `signaling::outputs::output_claimants` + `panel::compiler::classify_pin_claim` (S8, D5) → `LayoutCheck.pin_clashes` (a warning beside the expectations, never an input to them)
- **Consumers**:
  - `reread::reconcile_reread` (core) — classifies re-read changes from `check_expectations(&expectations, &fresh_tree)`
  - IPC `get_layout_mismatches` (`LayoutCheckDto { mismatches, unchecked, pinClashes }`, one revision) / `get_managed_fields` ([app/src-tauri/src/commands/reread.rs](../app/src-tauri/src/commands/reread.rs), DTOs in `reread/mod.rs`)
  - `mismatchRefreshOrchestrator.svelte.ts` → `stores/mismatches.svelte.ts` → `effectiveLayoutStore.mismatchesForNode` / `mismatchesForChannel` / `mismatchesForFacility` / `uncheckedForNode` / `uncheckedForFacility` / `pinClashesForFacility` / `mismatchAt` / `managedFieldsForNode` (`$lib/layout`)
  - User-visible: `NodeOverview.svelte` (mismatch region "Doesn't match the board" + "Managed by Bowties"), `NodeEntry.svelte` (⚠ marker; "1 mismatch" in the brief result via `nodeRereadStore` `mismatchCount`), `Railroad/ChannelRow.svelte` via `ChannelsPanel.svelte`, `ElementCardDeck/TreeLeafRow.svelte` (field chip); S8: `NodeOverview` facility rows ("Edit facility" → `orchestration/facilityEditorEntry.ts` `openFacilityEditor`, route switches to the Railroad tab) and the can't-check notice, `NodeEntry` marker for an unchecked facility, `Facilities/FacilityCard.svelte` and `Panel/PanelCard.svelte`. S8c: every facility surface reads one list, `effectiveLayoutStore.facilityWarnings(facilityId)` (mismatches, pin clashes, can't check; mismatches carry the producing part via `OwnerDto.partId`), worded only by `utils/facilityWarningText.ts` and drawn by `Facilities/FacilityWarningList.svelte` (cards) and `Facilities/FacilityEditorWarnings.svelte` (both editors, editor form). The editors' Done outcome is `utils/boardOverwrites.ts`: the facility's mismatches joined with the live dry-run edits (`facilityOrchestrator.runFacilityCheck`) on (node key, space, address), never a second comparison. Facility Status reads none of these. S8c additions: an edit's structured `FieldRole` (core `signaling/compiler.rs`: `SignalLamp { lamp, lamp_index, aspect }` / `PanelLamp { field }`, set by the emit stages) rides `NodeConfigEdit` → `Expectation` → `OwnerDto.role` → `FacilityWarning.role`; only `utils/facilityWarningText.ts` `fieldRoleText` words it, and `BlockSignals/wiringText.ts` `lampOfWarning` reads `role.lamp` (never parse the wording). `utils/facilityWarningParts.ts` `splitWarningsByPart(warnings, partIds)` places each warning at its part (ABS lamp / signal, Panel row and lamp pane); only part-less or orphaned warnings stay at the editor's top; the Done list sits beside Done.
  - Resolution (S7): `orchestration/mismatchResolutionOrchestrator.ts` `restoreMismatch` — the only Restore owner; called from the `NodeOverview` mismatch row (via `+page.svelte`) and the `TreeLeafRow` chip. It stages a config draft; it never writes the node or the store. A facility owner's draft carries `origin: { facilityId }` (S8).
- **Per-slice plumbing rule**: Never store a mismatch. Views read only through the facade getters, never `mismatchesStore` (`facadeBoundary.test.ts`). Only `mismatchRefreshOrchestrator` calls the mismatch IPCs or writes the store. `mismatchAt` is a status, never a `fieldChangeLayers` entry, and never feeds Dirty Aggregation. A new compliance check reuses `check_expectations` / `complies`; a new expectation source (S8 facilities, S9 CDI change) adds an `ExpectationOwner` variant or input, not a second checker. A new backend mutation needs no refresh hook: `LayoutState` announces it. Nothing may resolve a mismatch by silently staging the expected value: a draft carrying it hides the mismatch (FR-016), so only a user action (S7 Restore, a selection change) may stage it. Connector auto-repair is owned by `applyConnectorSelectionChange` alone; tree reloads, config reads and field edits call `refreshConnectorCompatibilityWarnings`, which stages nothing.
- **Last-modified**: 2026-12-20 (S8c)
- **Last-audited**: 2026-12-19

## Transport Health

- **Governing ADR(s)**: ADR-0017 (Transport Health broadcast + bounded FIFO writer)
- **Owner**: `TransportActor::writer_loop` ([lcc-rs/src/transport_actor.rs](../lcc-rs/src/transport_actor.rs)) — drives every publication on the `watch::Sender<TransportHealth>` via the shared `send_frame_with_timeout` helper. Field: `TransportActor` owns the sender through `TransportHandle::health_tx`; subscribers borrow the current state and `.changed().await` transitions.
- **Contributors** (paths that publish transitions):
  - `writer_loop` ([lcc-rs/src/transport_actor.rs](../lcc-rs/src/transport_actor.rs)) — drains the outbound mpsc, wraps every `w.send(&frame).await` in `send_frame_with_timeout(writer, frame, Some(&health_tx))`. Publishes `Wedged` on `SERIAL_SEND_TIMEOUT` / `TCP_SEND_TIMEOUT` (per `TransportWriter::send_timeout()`), `Healthy` on the first subsequent success. `send_if_modified` semantics deduplicate identical states.
  - `TransportHandle::send_direct` ([lcc-rs/src/transport_actor.rs](../lcc-rs/src/transport_actor.rs)) — D2 in the S1 slice card: the inline direct-write path calls the same `send_frame_with_timeout` helper with the same `health_tx`, so a stall on the bypass path also publishes `Wedged`. Retires alongside `send_direct` itself in S5; the helper survives (retains the `writer_loop` caller).
- **Consumers** (readers of the health state):
  - `TransportHandle::send` ([lcc-rs/src/transport_actor.rs](../lcc-rs/src/transport_actor.rs)) — the first Consumer (S1). Short-circuits with `Err(Error::TransportUnhealthy(reason))` when `*health_tx.borrow()` is `Wedged`; no frame is enqueued onto the mpsc. Fail-fast is unconditional so every current and future outbound caller inherits the guarantee.
  - `PeerSession` health-forwarder task ([lcc-rs/src/peer_session.rs](../lcc-rs/src/peer_session.rs)) — S2. Subscribes on construction via `TransportHandle::subscribe_health()` and pushes `PeerCommand::TransportWedged { reason }` into the session's own command mpsc on `Healthy → Wedged` transitions. The session's `run()` loop aborts the active exchange with `PeerError::TransportUnhealthy` and skips the outbound `TerminateDueToError` emission (D1 outcome — peer cleanup requires a live wire).
  - `PeerSessionRegistry` — **planned in S3+**. Currently spawns unconditionally; may consult the seam in a later slice to gate spawn on healthy transport, and (per ADR-0017 Fairness section) is the correct future home for any per-peer output prioritization.
  - `LiveNodeProxy` — **planned in S2–S6**. Surfaces health into the frontend node snapshot so the UI can distinguish "peer is quiet" from "wire is wedged".
  - UI connection-status surface — **planned in S2–S6**. `TransportHealth::Wedged` becomes a visible connection-state indicator, replacing today's "commands hang forever" symptom.
  - `transport::gridconnect_serial` blocking writer thread ([lcc-rs/src/transport/gridconnect_serial.rs](../lcc-rs/src/transport/gridconnect_serial.rs)) — **wire-I/O layer below the actor** (S9). For this transport `TransportWriter::send()` is an mpsc *enqueue*, so the actor's `SERIAL_SEND_TIMEOUT` bounds the enqueue; the actual `write_all`/`flush` runs on a dedicated OS thread (executor isolation) with a platform-specific per-write bound (Windows: DCB `WriteTotalTimeoutConstant` patched to 5000 ms; Unix: `tcdrain()` unbounded — relies on the actor enqueue-fill `Wedged` backstop). Not a health *publisher*; documented here so the enqueue-vs-write split is discoverable from the seam.
- **Per-slice plumbing rule**: Every path that owns a `TransportWriter` and issues an outbound frame MUST route through `send_frame_with_timeout` — never call `writer.send(&frame).await` directly. The helper is the seam's single publication site; adding a second write path that bypasses it would silently break the health contract. New consumers subscribe via `TransportHandle::subscribe_health()` (returns `Option<watch::Receiver<TransportHealth>>` — `None` only on the legacy `from_parts` bridge path); readers use `rx.borrow()` for the current state and `rx.changed().await` for transitions. Per-transport-kind timeouts land in `TransportWriter::send_timeout()` overrides, not as ad-hoc `tokio::time::timeout` wraps at the call site. Adding a per-peer fairness or prioritization scheme belongs in `PeerSessionRegistry` (S2+), not in the writer — the wire is physically single-lane and per-frame `SEND_TIMEOUT` already bounds each frame's drain time.
- **Last-modified**: 2026-07-18 (S9 — recorded `gridconnect_serial` blocking writer thread as the serial wire-I/O layer; documented the enqueue-vs-write timeout split and per-platform per-write bound per ADR-0017 §2026-07-18 extension)
- **Last-audited**: 2026-07-07

### Notes

**Why `watch` over `broadcast`** (S1 decision D1, 2026-07-07): `watch::Sender::send_if_modified` gives deduplication for free (repeat `Healthy` after `Healthy` is a no-op), the "latest value is always readable via `borrow()`" property gives late subscribers a correct initial state without a `resubscribe` dance, and there is exactly one seam owner (the writer task). The `broadcast + current_health()` shape from the earlier contract draft required a parallel atomic to give late subscribers the current value, which is a second source of truth for the same fact.

**Fairness is explicitly not a transport-layer concern** (ADR-0017 Fairness section): the single-shared-FIFO writer is deliberate because the wire is physically single-lane, per-frame `SEND_TIMEOUT` bounds each frame's contribution to head-of-line blocking, and per-peer prioritization would push shared-resource scheduling into the wrong layer. If future work needs peer-fairness (e.g., a slow peer starving a chatty one), the correct seam is a scheduling policy inside `PeerSessionRegistry` deciding *which* per-peer session gets to enqueue next — not a redesign of the writer.

**Test coverage** (`lcc-rs/src/transport_actor.rs` `#[cfg(test)] mod tests`):
- `writer_bounded_send_emits_wedged_on_stall` — writer task publishes `Wedged` within `SERIAL_SEND_TIMEOUT + slack` when the writer stalls; concurrent `subscribe_all()` doesn't deadlock.
- `writer_returns_to_healthy_after_stall_clears` — clearing the stall and pushing another frame publishes `Healthy` exactly once (`send_if_modified` dedup).
- `send_short_circuits_with_transport_unhealthy_when_wedged` — `TransportHandle::send()` returns `Err(Error::TransportUnhealthy)` in <50ms when health is `Wedged`, without enqueuing.
- `send_direct_wedges_and_returns_transport_unhealthy_on_stall` — D2 assertion: `send_direct` participates in the seam via the shared helper.

The parametric stall variant on `MockTransportWriter` (`MockTransport::stall_handle() -> Arc<AtomicBool>`) is the shared fixture; new regression tests for wedge-adjacent bugs should reuse it.

**Serial transport model + enqueue-vs-write timeout split** (S9 decision, 2026-07-18, ADR-0017 §2026-07-18 extension): `gridconnect_serial` uses blocking OS reader/writer threads (kept for **executor isolation** — a stuck serial syscall never starves a tokio worker, on every platform — *not* the earlier unproven "Windows async unreliable" claim). Because `TransportWriter::send()` is an mpsc enqueue on this transport, the actor's `SERIAL_SEND_TIMEOUT` (500 ms) bounds the **enqueue**, not the wire write; it fires only once the queue backs up behind a stuck thread. The per-write bound is platform-specific (Windows 5000 ms DCB; Unix `tcdrain()` unbounded), so the actor's enqueue-fill `Wedged` detection is the uniform cross-platform observable backstop. A known Unix gap (writer thread exits on transient `write()` `TimedOut`; `tcdrain` blocks unbounded under sustained CTS back-pressure) is deferred to a `kind/idea` follow-up, to be validated on Mac/Linux hardware. `slcan_serial` remains async (`tokio_serial::SerialStream`), so `tokio-serial` stays a dependency regardless.


## Automatic Block Signals Progressive Proposal

- **Governing ADR(s)**: ADR-0001 (2026-11-22 extension: facilities reach hardware through Save), ADR-0005 (2026-11-22 version policy), ADR-0012 (2026-11-22 extension: compiled facility intent; 2026-11-24: Logic placement moves out of the record), ADR-0013 (2026-11-08 and 2026-11-22 extensions), ADR-0015 (facts from the effective view), ADR-0020 (board Logic placement)
- **Owner**: `app/src-tauri/src/signaling/mod.rs` supplies authoritative effective-layout, profile and output-ownership facts for the preview; `app/src-tauri/src/signaling/compose.rs` (`compose_block_signals`) supplies the same facts plus free mast/Logic slots and calls the pure compiler. `app/src/lib/orchestration/facilityOrchestrator.ts` `stageBlockSignalsFacility` (via `createBlockSignalsFacility` / `updateBlockSignalsFacility`) owns Done; `removeBlockSignalsFacility` owned removal (E2b) until Spec 021 S4 replaced it with the kind-agnostic `previewFacilityRemoval` / `removeFacility` over backend `compose_facility_removal` (ADR-0012 2026-11-26).
- **Contributors**: `bowties-core/src/signaling/chain.rs` owns signal blocks, per-direction chains, stable signal identity (facility, entrance block, direction), next signals and rules; `bowties-core/src/signaling/mod.rs` owns the request/response types and the pure `signal-indication` role/style/binding projection (`project_signal_binding`, reused by the compiler); `bowties-core/src/signaling/compiler.rs` turns a Line of any number of blocks on one board plus node facts into CDI-path edits, signal resources, placement and blocking issues (terminal recipe: Mast + Rules 1/2/3 + one Logic conditional; E3 internal recipe: a `Group` occupancy rung + a `Last (Single)` rung reading a Track Circuit bound to the next signal's mast Link Address; joined blocks (a following signal turned off) add one `Group` Stop rung per protected block, `SignalPlan::logic_length` is the one demand-length rule; Track Circuit and `Last (Single)` written before the `Group` rung; vacated Logic and dropped circuits released after the recipe), `release_slots` turns release targets (a facility's claimed slots, or E2c's untracked owners) into reset edits (the only slot-reset path), `untracked_release_targets` expands a released mast into its matched same-node Logic, and `merge_release_edits` merges release and recipe edits (recipe wins); `bowties-core/src/signaling/logic_placement.rs` `plan_logic_placement` (E3a) is the only code that picks Logic slots: it keeps placed groups, takes the lowest free run for new ones, and blocks a board whose unowned Logic has an undefined Function value or an unterminated `Group` run; `bowties-core/src/signaling/facts.rs` `overlay_releases` applies a request's named releases to a copy of the effective trees before any fact is derived (E2c); `bowties-core/src/signaling/emit.rs` (S8) is the pure recipe stage `compile_block_signals` calls after planning, shared with `facility_check::compile_saved_facility`; `bowties-core/src/signaling/outputs.rs` derives output owners through the lenient `output_claimants` scan (S8 D5; `signal_outputs_from_configuration` is its strict wrapper, one owner per mast across its rules) and attributes mast-owned outputs to the facility claiming that mast (`attribute_output_facilities`); `bowties-core/src/signaling/slots.rs` extracts mast/Logic facts from the effective tree and resolves compiler paths to (space, address) through one `LeafPathIndex`; `bowties-core/src/layout/facilities.rs` holds the `blockSignals` record (each signal's `resources`: board, mast, Track Circuits), the facilities document's per-board `logicPlacement`, the `SetLogicPlacement` delta and `check_block_signals_agreement`; `slots::facility_claimed_slots` combines a facility's masts, placed Logic and Track Circuits for removal; `bowties-core/src/behavior_templates.rs` registers `automatic-block-signals` (one unbounded `signals` slot, no mapping); `bowties-core/src/channel_events.rs` resolves typed detection event facts (and reports no observable events for `signalLccRgOutputs` until E4); the Signal-LCC profile declares the two-driver RG appearance map; `app/src/lib/stores/blockSignalsEditor.svelte.ts` and `app/src/lib/orchestration/blockSignalsEditorOrchestrator.ts` own steps, Wiring choices and the generation-guarded preview and compose check; `facilitiesStore.setBlockSignalsRecord` (whole-record replace with no-op suppression); `channelsStore.rebindChannel` (`setChannelBinding`, E2a).
- **Consumers**: `facilityDiagramOrchestrator.ts` fetches the same preview for each saved facility (request = the `line` of IPC `get_facility_edit_seed`, the core `facility_check::saved_block_signals_input` mapping, which the editor's `startEdit` also seeds from; S8) so the Railroad card's diagram never derives signals itself; `app/src/lib/components/Facilities/FacilitiesSection.svelte` opens the editor; `BlockSignalsEditor.svelte` with `BlocksStep`/`AspectsStep`/`AppearanceStep`/`WiringStep` render the steps and emit `blockSignalsEditorActions` (WiringStep's details card for a pin used outside Bowties confirms Release and use, E2c); `TrackDiagram.svelte` (layout in `trackGeometry.ts`) is the shared drawing; `FacilityCard.svelte` lists an ABS facility's signals and offers Edit (E2a); its Delete opens `BlockSignalsRemoveDialog.svelte` (E2b, sequenced by `FacilitiesSection.svelte`, which calls `removeBlockSignalsFacility` and offers removal without resetting the board on refusal), which opens the editor through `startEditBlockSignalsEditor`; the Railroad channels panel groups `signalLccRgOutputs` channels under "Signal LCC" (`ChannelRow`/`ChannelsPanel`, lamp names via `utils/signalOutputLabels.ts`); the Save toolbar, unsaved-changes breakdown and close prompts through the facilities, channels and config buckets. Tests: `RailroadPanel.integration.test.ts` ("Done to Discard (E1a-T1)"), `RailroadPanel.edit.integration.test.ts` (E2a edit → rebind → Discard; E2b remove → Discard and remove without resetting; helpers in `railroadPanelTestSupport.ts`), `BlockSignalsRemoveDialog.test.ts`, `api/signaling.test.ts`, `bowties-core/tests/block_signals_identity.rs`, `blockSignalsEditorOrchestrator.test.ts`, `facilityOrchestrator.test.ts`, `BlockSignalsEditor.test.ts`, `AppearanceStep.test.ts`, `WiringStep.test.ts`, `bowties-core/tests/block_signals_compiler.rs`, `bowties-core/tests/block_signals_layout_roundtrip.rs`, `signaling::slots` unit tests. Visual reference: `specs/proposals/signaling-ux/signaling-facilities-storyboard.html#line-blocks`, `#line-signals`, `#line-appearance`, `#line-wiring` (E1a differences recorded in Spec 020 `slices.md`).
- **Invariant**: A preview and a compose check are side-effect-free: no facility/configuration draft, channel, claim, persistent state or bus write. Only Done stages, and only after a fresh compose (facility/channel drafts synced first, the wiring node's unsaved configuration edits in the request) reports zero blocking issues; a needed mast or Logic slot that is in use, or claimed by another facility, is a blocking issue, never an overwrite, unless the request names its untracked owner in `release` (E2c); a named owner that a facility claims or that owns nothing is `releaseInvalid`. Released owners are staged with the facility on Done, never at confirmation. Recompiling an existing facility (compose with its facility ID) keeps each signal's recorded mast and its placed Logic group, and ignores pins owned by any mast the facility holds (typed `SignalOutputOwner`); a saved signal no longer derived is dropped: its mast, Track Circuits and Logic are reset in the recipe and Done removes its channel; a missing recorded mast or Logic, or a different wiring node, is `ClaimedSlotUnavailable`. Signals may be on different boards (E5): each signal's mast and Track Circuit come from its own board, the planner runs once per board, and a receiver takes the next signal's mast Link Address from that signal's board. Masts and Track Circuits are never re-picked; Logic moves only through the planner (ADR-0020). Done stages each affected board's placement (`SetLogicPlacement`) with the record. Done stages the facility with its `blockSignals` record, one `signal-indication` channel per signal bound to the `signals` slot (record channel IDs and slot set must agree), and the compiled edits through `configEditor.applyEdit`; a failure rolls all of it back. ABS never runs bowtie composition. Options outside the release scope cannot reach Done. Removal resets only the facility's masts and placed Logic (edits ⊆ claims ∪ placement) and stages each board's placement without its groups, is refused when the release cannot be resolved unless the modeler chooses to leave the board, and is staged as ordinary drafts that Discard restores. Signal identities are scoped to the editor's facility ID (kept as the saved facility ID) and keyed by entrance block and governed direction, except that a derived signal protecting the same block as a saved signal keeps the saved ID (one-to-one). Editing a saved facility rebinds its existing channels in place (same channel ID) and never creates a second facility. The list order is the user's. Cancel/layout reset invalidates an in-flight preview or check.
- **Spec 021 additions (2026-11-25)**: claims are produced by `claimed_slots_where(facilities, channels, …)`, which now adds `ClaimedSlotKind::DirectLamp` rows for panel lamps (via `bowties_core::panel::panel_lamp_rows`); every caller passes `effective_channels()` (app `signaling/mod.rs` `proposal_facts_from_layout`, `signaling/compose.rs` compose and removal, app `panel/mod.rs`). `attribute_output_facilities` names the panel for `DirectLamp(row)` owners, and `overlay_releases` refuses a named release of a claimed row, so the ABS Wiring step shows panel pins as owned. Panel is a second Consumer of the same facts: `panel_wiring_facts` and `compose_panel` (app `panel/mod.rs`, read-only) reuse `proposal_facts_from_layout` and the shared `signaling::occupancy_events`. The ABS staging pipeline in `facilityOrchestrator` now runs on the shared staging transaction (ADR-0012 2026-11-25). Tests: `signaling::compose` `a_direct_lamp_row_held_by_a_panel_is_facility_owned_and_cannot_be_released_by_abs`, `bowties-core/tests/panel_compiler.rs`.
- **Spec 021 S4 additions (2026-11-26)**: panel `panel_wiring_facts` and `compose_panel` accept `release` and read the same overlay facts (`ProposalFacts.release_edits` / `release_issues` now `pub(crate)`); panel edits release the saved rows no lamp keeps through `release_slots`; one removal command `compose_facility_removal` returns `claims` that `FacilityRemoveDialog` lists. Release UI shared by both Wiring steps.
- **Last-modified**: 2026-12-20 (Spec 022 S8: plan/emit split, core record mapping and editor seed, lenient output claimants); 2026-11-26 (Spec 021 S4: panel releases, dropped-row resets, facility-level removal); 2026-11-25 (Spec 021 S1: panel Direct Lamp claims, second facts consumer, staging transaction); 2026-11-25 (Railroad card diagram: a second preview consumer per saved facility); 2026-11-24 (E3a: board Logic planner, per-signal resources, per-board placement; E2c: named releases of untracked owners through the overlay and `release_slots`; E2b: removal through `release_slots` and `removeBlockSignalsFacility`; earlier: E1a compose/Done/record, E2a own-claim recompile, saved identity, edit mode, rebind, pin-owner attribution)
- **Last-audited**: 2026-11-25

## Unexpected Connection Termination

- **Governing ADR(s)**: ADR-0017 (2026-07-29 extension), ADR-0016 (aggregate-owned task lifecycle), ADR-0011 (frontend disconnect transition ownership)
- **Owner**: `ConnectionSession` ([app/src-tauri/src/connection_session.rs](../app/src-tauri/src/connection_session.rs)) — owns connection-scoped resources and the termination supervisor. `claim_session` atomically selects exactly one cleanup owner between explicit disconnect and unexpected loss; `publish_session_and_supervise` publishes the aggregate before the watcher can claim it.
- **Contributors**:
  - `TransportActor::reader_loop` ([lcc-rs/src/transport_actor.rs](../lcc-rs/src/transport_actor.rs)) — publishes one `TransportTermination::ReaderError` for an unexpected receive error. The explicit shutdown branch publishes nothing.
  - `TransportHandle::send` / `send_direct` — consume the current terminal value and fail fast with `Error::TransportTerminated`, preventing new work from entering a dead session.
  - `AppState::set_connection_with_dispatcher` / `disconnect` ([app/src-tauri/src/state.rs](../app/src-tauri/src/state.rs)) — establish the supervised aggregate or explicitly claim it without emitting loss.
- **Consumers**:
  - Backend termination supervisor — claims and cleans the aggregate, then emits one `lcc-connection-lost { reason }` event. It checks the watch receiver's current value before awaiting `changed()` so an already-published failure is not missed.
  - `SyncSessionOrchestrator.connectionLost` ([app/src/lib/orchestration/syncSessionOrchestrator.svelte.ts](../app/src/lib/orchestration/syncSessionOrchestrator.svelte.ts)) — applies the existing offline fallback without invoking backend disconnect again; duplicate/concurrent notifications are ignored.
  - Main route ([app/src/routes/+page.svelte](../app/src/routes/+page.svelte)) — owns only Tauri listener registration and delegates the payload to the orchestrator.
- **Per-slice plumbing rule**: Terminal transport exits MUST publish through `TransportTermination`; do not encode them as recoverable `Wedged` health or special-case OS error numbers. Connection-scoped resources MUST live in `ConnectionSession` and teardown MUST begin by claiming the aggregate. New frontend loss handling MUST delegate to `SyncSessionOrchestrator.connectionLost` rather than duplicate fallback sequencing in a route or store.
- **Last-modified**: 2026-07-29 (introduced — USB removal discovered after suspend now converges through typed transport termination, aggregate cleanup, and offline fallback)
- **Last-audited**: 2026-07-29

### Notes

Reader termination and writer health are intentionally separate. `Wedged` can recover after a later successful send; `ReaderError` is terminal because the session cannot receive again without reopening the transport and allocating a new alias. Automatic reconnect is therefore outside `lcc-rs` and is not part of this seam.

The focused regression surfaces are `lcc-rs/src/transport_actor.rs`, `app/src-tauri/src/connection_session.rs`, `app/src/lib/orchestration/syncSessionOrchestrator.svelte.test.ts`, and `app/src/routes/page.route.test.ts`.



## Peer Session Ownership

- **Governing ADR(s)**: ADR-0016 (Per-peer session actor ownership)
- **Owner**: `PeerSessionRegistry` ([lcc-rs/src/peer_session_registry.rs](../lcc-rs/src/peer_session_registry.rs)) — sole spawner of `PeerSession` actors keyed by `NodeID`. Runs a background spawn-watcher task subscribed to the transport inbound broadcast that calls `PeerSession::spawn` on the three NodeID-carrying MTIs (VNI 0x19170, InitializationComplete 0x19100, AliasMapDefinition 0x10701). Repeat observations dispatch `PeerCommand::AliasChanged` to the existing session — never a re-spawn. Internal map: `tokio::sync::RwLock<HashMap<NodeID, PeerSessionHandle>>` with read-check → drop-guard → build-outside-lock → write-lock-double-check discipline (per `tokio-rwlock-self-deadlock` guardrail).
- **Contributors** (paths that trigger spawn / lifecycle events):
  - `spawn_watcher_loop` ([lcc-rs/src/peer_session_registry.rs](../lcc-rs/src/peer_session_registry.rs)) — the only production caller of `PeerSession::spawn`. Qualifies inbound broadcast frames by MTI and dispatches spawn or `AliasChanged`. `broadcast::error::RecvError::Lagged(_)` on the qualifier subscription is skipped and the loop continues (missing an observation is safe — the next VNI/AMD re-establishes state).
  - `AppState::set_connection_with_dispatcher` ([app/src-tauri/src/state.rs](../app/src-tauri/src/state.rs)) — constructs the registry when the transport comes up and publishes it to `AppState::sessions` + `NodeRegistry::set_peer_sessions`. `AppState::disconnect` calls `sessions.shutdown().await` (ADR-0016 §2026-07-14 extension) which aborts the spawn-watcher `JoinHandle` and clears the sessions map so the transport-handle refcount collapses to zero and the OS serial handle releases before reconnect.
  - `PeerSessionRegistry::shutdown` ([lcc-rs/src/peer_session_registry.rs](../lcc-rs/src/peer_session_registry.rs)) — the aggregate's explicit termination entrypoint. `.take()`s the `Mutex<Option<JoinHandle<()>>>`, calls `abort()`, awaits the aborted result, then clears the sessions map. Matches the pattern used by `TransportActor::shutdown` and `LccConnection::shutdown_responders`; completes the discipline across the three aggregates in the connection stack.
  - `PeerSessionRegistry` demux task + `route_frame` ([lcc-rs/src/peer_session_registry.rs](../lcc-rs/src/peer_session_registry.rs)) — S7 (ADR-0016 §2026-07-18 extension). Demultiplexes the retained `subscribe_all()` bus into one bounded per-peer `mpsc::Sender<InboundEvent>` (`INBOUND_CAPACITY = 256`) keyed by **source alias** (`routes: RwLock<HashMap<u16, Route>>`, `Route { tx, pending_drops }`). On channel-full it drops + increments `pending_drops` and delivers a coalesced `InboundEvent::Lagged(pending)` before the next successful frame; a broadcast-level lag signals every route. Route registration is atomic with session-entry insert (lock order **sessions → routes**); `AliasChanged` re-keys route + `entry.alias`. Construction-window = DROP (unregistered source alias discarded). This supersedes D3 for CDI: sessions no longer subscribe to the bus directly, so cross-peer fan-out amplification is structurally gone.
  - `PeerSession::handle_inbound_lag` ([lcc-rs/src/peer_session.rs](../lcc-rs/src/peer_session.rs)) — S7. On `InboundEvent::Lagged` with an active `CdiDownload`: bounded in-place recovery (reset assembler + re-issue same-cursor read via `send_next_chunk_request`, cumulative `lag_recovery_count` = `config.max_retries`), then abort through the fault-nature cleanup gate on exhaustion. SNIP/PIP retain abort-and-continue; idle is ignored.
  - `PeerSession::on_cdi_frame` + `PeerSession::send_next_chunk_request` ([lcc-rs/src/peer_session.rs](../lcc-rs/src/peer_session.rs)) — per-session CDI Contributors added in S3 (ADR-0018). Own the CDI multi-chunk state machine: MemoryConfigRead request build/send, reply reassembly + ACK, DR-with-resend-OK retry, OIR-terminal classification, per-chunk timing capture. Live inside `ActiveExchange::CdiDownload`. **2026-07-14 extension (ADR-0018)**: reply-identity check on `ReadReply::Success` (mismatched `address` vs `address_cursor` → ACK+discard+continue, no cursor advance, no fatal error); assembler-error recovery via `assembler.clear_source(self.alias)` when a stray `DatagramMiddle` arrives with no matching `First` in the current generation → keep the exchange in-flight, no `TerminateDueToError`.
  - `PeerSession::on_memory_read_frame` / `on_memory_write_frame` (+ `send_read_request` / `send_write_request`) ([lcc-rs/src/peer_session.rs](../lcc-rs/src/peer_session.rs)) — per-session config Contributors added in S4 (ADR-0018 §2026-07-18 extension). Single-datagram memory primitives living inside `ActiveExchange::MemoryRead` / `MemoryWrite`: read = one memory-config read round-trip (arbitrary `AddressSpace::from_u8`, reply-identity guard, sole-ACK-owner, returns `(Vec<u8>, MemoryReadTiming)`); write = RequestWithNoReply (`DatagramReceivedOk` = success, resend-OK DR retry to `WRITE_MEMORY_MAX_RETRIES`). Concurrent ops serialise via the unified `mem_pending` FIFO. D1=A: CDI-element batch planning stays app-side; only the single datagram exchange is in the actor.
- **Consumers** (callers that fetch a `PeerSessionHandle` and dispatch protocol commands):
  - `LiveNodeProxy::handle_query_snip` / `handle_query_pip` ([bowties-core/src/node_proxy.rs](../bowties-core/src/node_proxy.rs)) — fetch-per-call (D2). When `sessions: Some(Arc<PeerSessionRegistry>)`, the proxy calls `sessions.get(node_id).await` and delegates to `session.query_snip()` / `query_pip()`. When `sessions: None` (test paths without a registry, or pre-S2 wiring) it falls back to the free-function shim `lcc_rs::query_snip` / `pip::query_pip`. The proxy never caches a `PeerSessionHandle` — the registry is the sole source of truth.
  - Tauri `query_snip_single` / `query_snip_batch` / `query_pip_single` / `query_pip_batch` ([app/src-tauri/src/commands/discovery.rs](../app/src-tauri/src/commands/discovery.rs)) — indirect consumers via `NodeProxyHandle::query_snip` / `query_pip`, which dispatch through `LiveNodeProxy` above.
  - `PeerSession` health-forwarder task ([lcc-rs/src/peer_session.rs](../lcc-rs/src/peer_session.rs)) — per-session Consumer of the Transport Health seam (see above); dispatches `PeerCommand::TransportWedged` into its own command mpsc.
  - `commands::cdi::download_cdi` ([app/src-tauri/src/commands/cdi.rs](../app/src-tauri/src/commands/cdi.rs)) — Consumer added in S3 (ADR-0018). Resolves `PeerSessionHandle` via `state.sessions.read().await.get(node_id)` (fetch-per-call) and dispatches `PeerCommand::DownloadCdi` via the typed `handle.download_cdi(config)` method. Returns `CdiCompletion { bytes, stats }` synchronously — no `cdi-progress` event surface. `commands::cdi::cancel_cdi_download` iterates every registered session via `registry.snapshot_handles()` and dispatches `PeerCommand::Cancel` to each (S3 T6 sub-decision (ii) — global-cancel semantic preserved without an `AtomicBool` at the app layer).
  - `commands::cdi` config read/write + `commands::sync_panel` targeted read/write ([app/src-tauri/src/commands/cdi.rs](../app/src-tauri/src/commands/cdi.rs), [app/src-tauri/src/commands/sync_panel.rs](../app/src-tauri/src/commands/sync_panel.rs)) — Consumers added in S4 (D2=ii full closure). `read_config_value` / `read_all_config_values` / `read_memory_with_retry` / `write_config_value` (+ 2 more write sites) and the sync_panel targeted read (~485) + write (~958) all resolve a `PeerSessionHandle` via `AppState::peer_session(node_id)` (the single DRY fetch-per-call resolver) and dispatch `handle.read_memory(...)` / `handle.write_memory(...)`. Grep invariant: zero `batch_reader` and zero bare-`conn.read_memory` / `conn.write_memory` hits remain in `app/src-tauri`. The dead `BatchReader` machinery was deleted from `lcc-rs::discovery`.
  - `EventRouter` ([lcc-rs/src/event_router.rs](../lcc-rs/src/event_router.rs) — new in S6) — **planned in S6**. Bus-scoped peer of `PeerSessionRegistry`, subscribed to the same transport inbound broadcast; classifies event-report MTIs and fans out independently of sessions.
- **Per-slice plumbing rule**: `PeerSession::spawn` has exactly one production caller — the spawn-watcher task in `peer_session_registry.rs`. Grep for `PeerSession::spawn` across the workspace: any hit outside `peer_session_registry.rs` or `#[cfg(test)]` / `tests/**` violates the invariant. New protocol handlers (SNIP, PIP, CDI, config r/w, event routing) MUST add themselves as Consumers of an existing `PeerSessionHandle` fetched from the registry, never construct a session directly. The typed convenience methods on `PeerSessionHandle` (`query_snip`, `query_pip`, `download_cdi`, `read_memory`, `write_memory`, `cancel`) drop the registry read guard before the send/await — a raw `.command()` dispatch is also available for registry-internal control frames (`PeerReinitialised`, `AliasChanged`, `TransportWedged`).
- **Last-modified**: 2026-11-20 (#28: SNIP/PIP `handle_deadline` resends the request, up to 3 attempts at 2 s each. `QueryOutcome { Complete, NotSupported, Timeout }` is the typed session result. Only Complete and NotSupported are served from cache, in `PeerSession::cached_snip`/`cached_pip` and, mirrored, in `LiveNodeProxy` `CachedQueryStatus::is_final`. Timeout is never cached, so Refresh and re-query reach the wire. `issue_snip_request`/`issue_pip_request` are the only SNIP/PIP issue paths, including the parked-query drain. ADR-0016 §2026-11-20.) Previously 2026-07-18 (S4 — config read/write migrated onto the actor as `ActiveExchange::MemoryRead` / `MemoryWrite` single-datagram primitives (`PeerSessionHandle::read_memory` / `write_memory`); `commands/cdi.rs` + `commands/sync_panel.rs` rewired via `AppState::peer_session`; dead `BatchReader` deleted from `lcc-rs::discovery`; closes the dual-path CDI-vs-config interleave regression [D1=A + D2=ii, ADR-0018 §2026-07-18]. Also S7 — inbound delivery moved to registry-owned per-peer `mpsc` demux; `InboundEvent::Lagged` drives bounded in-place CDI recovery; `abort_active` gate recast to `PeerError::is_our_fault_live_wire()`; D3 superseded for CDI)
- **Last-audited**: 2026-07-07

### Notes

**Sole-spawner qualification** (ADR-0016 invariant 3): only three MTIs carry a full NodeID and trigger session creation — `VerifiedNode` (0x19170), `InitializationComplete` (0x19100), and `AliasMapDefinition` (0x10701). Frames that carry only an alias (PCER, `EventReportWithPayload`, addressed exchange frames) never spawn a session. Delaying spawn to AMD-only would drop initialisation-time peers that announce via VNI before their first AMD; three-frame qualification with `AliasChanged` idempotence covers all observed lifecycles.

**Alias renegotiation is a peer-lifetime event, not a peer-identity event** (ADR-0016 rejected alternative): the registry is keyed by `NodeID`, not `(NodeID, alias)`. A second observation with a new alias updates `self.alias` in place inside the existing session via `PeerCommand::AliasChanged` — the actor task, its mpsc command channel, its inbound broadcast subscription, and its cached SNIP/PIP all survive. If the alias changes mid-exchange, the exchange is aborted with `PeerError::AliasChanged { old, new }` because the old alias is no longer routable; caches survive (they are value snapshots, not exchange state).

**Inbound lag policy** (ADR-0016 D3, superseded for CDI by the §2026-07-18 extension / S7): sessions no longer subscribe to the shared bus — the registry demux delivers a per-peer `InboundEvent::Lagged(pending)` only on its own bounded channel overflow (fan-out amplification is structurally gone). On `InboundEvent::Lagged` with an active `CdiDownload`, the session does **bounded in-place recovery** (reset assembler + re-issue same-cursor read, cumulative `lag_recovery_count` = `config.max_retries`) and aborts through the fault-nature cleanup gate — emitting exactly one `TerminateDueToError` — only on exhaustion. SNIP/PIP retain the original D3 abort-and-continue (`PeerError::Protocol`, caches preserved). The cleanup gate is `PeerError::is_our_fault_live_wire()` (not the old `matches!(err, Cancelled | Rejected)` allowlist), so any our-fault-live-wire abort emits cleanup; `Timeout` still emits via `handle_deadline` (exactly-once).

**Mid-exchange `Wedged`** (ADR-0016 D1): a per-session health-forwarder task translates the Transport Health seam's `Healthy → Wedged` transition into `PeerCommand::TransportWedged { reason }` on the session's own command mpsc. The `run()` loop aborts the active exchange with `PeerError::TransportUnhealthy` and **skips** the outbound `TerminateDueToError` cleanup emission — peer cleanup requires a live wire, and enqueuing on a wedged transport would hit the fail-fast in `TransportHandle::send()` anyway. Command-entry state is remembered via `last_known_wedge_reason` for S3+ fast-path use.

**SNIP/PIP finality rule** (ADR-0016 §2026-11-20, #28): `PeerSession` decides whether a SNIP/PIP answer is final. Complete and NotSupported are cached. Timeout is reported to the waiters but is not cached. A lost request is resent by `handle_deadline`, up to `SNIP_MAX_ATTEMPTS`/`PIP_MAX_ATTEMPTS` times. `LiveNodeProxy` keeps its own SNIP/PIP snapshot for the `DiscoveredNode` facade. It must use the same finality rule through `CachedQueryStatus::is_final`, never a stricter one: before #28 the proxy cached Timeout, which made one lost frame permanent for the session. Guards: `lcc-rs/tests/peer_session_snip_pip.rs` (`lost_*_request_is_resent_*`, `exhausted_snip_attempts_are_not_cached_*`, `parked_snip_query_after_timeout_*`, `not_supported_is_explicit_and_terminal_*`) and `bowties-core/src/node_proxy.rs` tests (`snip_query_after_timeout_reaches_session_again`, `pip_query_after_timeout_reaches_session_again`, `final_snip_and_pip_statuses_are_served_from_cache`).

**F4 depth audit — `LiveNodeProxy` retained** (S2 slice exit, 2026-07-07): after moving SNIP/PIP coalescing into `PeerSession`, `LiveNodeProxy` still owns bounded app-layer responsibility: `last_seen` / `last_verified` / `connection_status` observation, the `NodeProxyHandle::Live | Synthesized` polymorphism required by ADR-0009, the `DiscoveredNode` snapshot facade that fuses SNIP cache + app-layer state, externally-driven SNIP/PIP cache updates from `EventRouter`, and delegation to the session for protocol calls. These are app-layer concerns not protocol concerns; folding into `NodeRegistry` would collapse two distinct roles. No follow-up idea issue.

**Test coverage** (`lcc-rs/tests/peer_session_snip_pip.rs`):
- `cold_query_snip_returns_data` / `cold_query_pip_returns_flags` — round-trip through the session.
- `two_concurrent_query_snip_coalesce_to_single_wire_request` / `two_concurrent_query_pip_coalesce_to_single_wire_request` — coalescing verified by outbound-frame counting.
- `snip_cache_hit_makes_no_wire_request` — cache hit emits no additional outbound frame.
- `peer_reinitialised_clears_snip_and_pip_caches` — `PeerCommand::PeerReinitialised` clears both caches; subsequent queries re-emit wire requests.
- `alias_changed_updates_outbound_destination` — `PeerCommand::AliasChanged` updates the session's outbound destination in place with no duplicate spawn.
- `registry_spawns_on_vni_and_updates_alias_on_amd` / `registry_spawns_on_init_complete_and_amd` — spawn qualification for all three NodeID-carrying MTIs.
- `registry_delivered_handle_supports_query_snip` — a handle fetched from the registry (spawned via AMD) supports typed queries end-to-end.
- `broadcast_lagged_aborts_active_exchange_and_preserves_caches` — abort-then-cache-survives contract.
- `inbound_lag_aborts_active_pip_and_preserves_snip_cache` (S7) — a real `InboundEvent::Lagged` during an active PIP aborts it (`PeerError::Protocol`) while the seeded SNIP cache survives.
- `cancel_returns_cancelled_error` — `PeerCommand::Cancel` returns promptly with `PeerError::Cancelled`.

S7 (2026-07-18) added, in `lcc-rs/tests/peer_session_cdi.rs`: `cdi_mid_download_lag_recovers_in_place_and_completes` (AC1+AC3 — mid-CDI lag resets the assembler, re-issues the same cursor, completes with correct bytes, zero `TerminateDueToError`) and `cdi_sustained_lag_storm_exhausts_recovery_then_cleans_up` (AC2 — the 4th lag with `max_retries=3` exhausts recovery → abort + exactly one `TerminateDueToError` to the correct dest alias). In `lcc-rs/tests/peer_session_registry.rs`: `construction_window_frame_before_route_is_dropped` (the DROP contract, proven via a registered sync peer establishing happens-before). In `lcc-rs/src/peer_session.rs` `classifier_tests`: `is_our_fault_live_wire` covers live-wire faults and excludes wire-dead / peer-initiated.

## Pending Changes

- **Governing ADR(s)**: ADR-0001 (Save stages Pending Changes before bus writes; one writer), ADR-0015 (2026-11-23 E3b-0 extension: `LayoutState` single owner)
- **Owner**: `LayoutState.pending_changes` ([bowties-core/src/layout/state.rs](../bowties-core/src/layout/state.rs)); row type `PendingChange` ([bowties-core/src/layout/pending_changes.rs](../bowties-core/src/layout/pending_changes.rs)); on disk `offline-changes.yaml` (legacy name).
- **Contributors**:
  - `commands/sync_panel.rs` — `set_pending_change` (ID-preserving upsert), `revert_pending_change`; removals after `build_sync_session` / `apply_sync_changes`; `apply_write_effects` (shared by the Sync Panel and Save) applies a writer outcome to `LayoutState`, the trees, the snapshot baseline and disk, and emits `node-tree-updated` per changed node (`cdi.rs` `emit_node_tree_updated`); `build_sync_session` routes already-applied rows through it too. The IPCs need only an open layout (no offline gate, E3b-1).
  - `commands/bowties.rs` — bowtie metadata rows (`upsert_pending_change`).
  - `commands/layout_capture.rs` `save_layout_directory` — writes the rows to disk and sets them on `LayoutState`.
  - `commands/layout_capture.rs` `save_layout_with_bus_writes` — Phase 2 writes the rows this Save recorded (`recordedChangeIds`) through `write_recorded_changes` (E3b-1).
  - Writer: `bowties-core/src/sync/writer.rs` (`classify_session`, `apply_changes`, `write_recorded_changes`, behind `MemoryPort`; reads planned by `sync/read_plan.rs`) decides which rows are already applied, clean, conflict, applied, read-only or failed; the adapter applies its outcome.
  - Frontend: `pendingChangesStore` ([app/src/lib/stores/pendingChanges.svelte.ts](../app/src/lib/stores/pendingChanges.svelte.ts)) holds persisted, saved and draft rows; `recordDraftsToBackend` records each draft with `set_pending_change` before every Save and returns the IDs the Save writes, with the draft's `origin`.
  - Row origin (Spec 020 E5): `facilityOrchestrator` `stageComposedEdits` / `applyConfigEdits` tag facility drafts `{ facilityId }`; `configChangesStore.set(key, value, origin?)` keeps it beside the draft and clears it on a hand edit.
- **Consumers**:
  - Sync Panel (`SyncPanel.svelte`, `syncPanel.svelte.ts`, `syncSessionOrchestrator.svelte.ts`).
  - `LayoutState::effective_config_tree` (pending Config rows overlay the stored value).
  - Bowtie catalog overlay (`commands/bowties.rs`, backlog: move onto the effective view).
  - Field markers (`TreeLeafRow` shows "Not written: <reason>" for failed/conflict rows via `resolveLeafNotWrittenMessage`; `PillSelector`, `NodeEntry`, `SegmentEntry` via `pendingChangesStore`), `OfflineBanner` pending count, Dirty Aggregation buckets, the Save toolbar waiting line, `UnsavedChangesDialog`, the Save result notice (`saveProgressStore.finish`).
  - Facility card per-board outcome: `utils/facilityWriteOutcome.ts` → `effectiveLayoutStore.facilityWriteOutcome` → `FacilityCard` "Waiting" pill and lines (rows whose `origin` names the facility).
  - "Still waiting" is one predicate: `PendingChangeStatus::is_waiting` (Rust) and `isWaitingPendingChange` ([app/src/lib/utils/pendingChangeStatus.ts](../app/src/lib/utils/pendingChangeStatus.ts)). Draft rows (never classified) keep `status === 'pending'`.
- **Per-slice plumbing rule**: No copy of the rows outside `LayoutState`. Configuration reaches the bus only through `sync/writer.rs` (Sync Panel and Save); a new reader of a row's outcome reads the row, not a parallel status.
- **Last-modified**: 2026-11-24
- **Last-audited**: 2026-11-25

### Notes
A connected Save writes only the rows it recorded (D1); earlier, skipped or failed rows wait for the Sync Panel. The Save writes with no pre-read or readback; verification is Spec 020 E4.
