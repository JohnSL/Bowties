# Layout facade: effective view store + save orchestrator behind one import surface

## Context

ADR-0002 made the backend the sole owner of layout file data. ADR-0003 unified value/role resolution at the **leaf** level via `resolveValue`/`resolveRole` helpers in `app/src/lib/utils/displayResolution.ts`. S2b wired six divergent call sites through those helpers.

After S2b, three bugs remained and all share one root cause:

1. **Bowtie diagram goes blank during save (and sometimes stays blank).** `EditableBowtiePreviewStore` in `bowties.svelte.ts` has fast/slow paths gated on `configChangesStore.hasDraftsForNode`. Drafts are not cleared after a persisted offline save, so the preview is stuck on the slow path while tree/catalog are mid-rebuild.

2. **ElementPicker shows "?" badges and no role filtering when offline.** `PickerTreeNode` reads `leaf.eventRole` directly for filtering and badges. Offline, the saved `roleClassifications` in `layoutStore.layout` never reach the tree, so `leaf.eventRole` is null. `resolveRole` exists but is only called in `handleSelect`, not in the filter/badge code.

3. **Deleting a bowtie leaves a stale card on screen until save.** Both `_buildPreviewFromCatalog` and `_buildPreviewWithTreeScanning` iterate the catalog without consulting `bowtieMetadataStore`'s pending `delete:${eventIdHex}` edits.

The pattern is the same as S2b's pre-fix state, one level up: each display surface re-derives an "effective view" from raw inputs (`bowtieCatalogStore`, `layoutStore`, `bowtieMetadataStore`, `configChangesStore`, `nodeTreeStore`) and each omits a different layer. Leaf-level helpers cannot prevent this because the divergence is at the bowtie-list and slot-filter levels, not just at the leaf.

A secondary problem: components import four different stores to read display data and a fifth module to perform writes. There is no single entry point that says "this is how the UI talks to layout state," so new components reach for whichever store they discover first.

## Decision

**Introduce a `$lib/layout` facade module as the only layout-state import surface for components.** Internally the facade composes two implementations that stay separate because they have opposite shapes:

1. **`effectiveLayoutStore`** — a Svelte 5 `$derived` read model that projects (`bowtieCatalogStore`, `layoutStore`, `bowtieMetadataStore`, `configChangesStore`, `nodeTreeStore`) into the single set of values the UI renders:
   - `effectiveBowties` — bowtie cards with pending deletions removed and pending entry edits merged.
   - `effectiveRole(nodeId, path)` — replaces `leaf.eventRole` for every display and filter site (subsumes `resolveRole`).
   - `effectiveValue(nodeId, path)` — subsumes `resolveValue` from ADR-0003.
   - `slotsByRole(nodeId, role)` — pre-filtered slot lists for the ElementPicker.
   - `isSlotFree(nodeId, path)` — replaces ad-hoc occupancy checks.

2. **`saveLayoutOrchestrator`** (existing, extended) — owns the multi-step save workflow and the state transitions that surround it. Specifically, it clears `configChangesStore` drafts that have been persisted and atomically swaps the catalog so the read model never observes an intermediate blank state.

The facade module re-exports the read API from `effectiveLayoutStore`, the write entry points from the orchestrator, and a small set of edit-recording commands (record a bowtie deletion, record a role classification, record a draft value) that delegate to the existing edit-layer stores. Components import only from `$lib/layout`.

The four edit-layer stores (`bowtieMetadataStore`, `configChangesStore`, `bowtieCatalogStore`, `layoutStore`) become **internal**. They keep their current responsibilities (recording edits, holding rebuilt catalogs, holding loaded layout files) but are not imported by routes or components.

## Considered options

- **Stay with helper functions (extend `displayResolution.ts`).** Add `resolveEffectiveBowties`, `resolveRoleFilter`, `isBowtiePendingDeletion` next to the existing helpers and wire every call site. Rejected: S2b was this approach and three new divergent sites still surfaced. Helpers do not prevent new code from reading raw stores; the structural guarantee is missing. The helper count will keep growing.

- **One combined `layoutStore` module owning both reads and writes.** Put the derived projection and the async save workflow in the same module. Rejected: reads (reactive, fine-grained, synchronous) and writes (coarse, async, transactional) have opposite shapes. A combined module becomes a god-object, forces awkward compromises between Svelte `$derived` and async orchestration, and violates the durable boundary in `product/architecture/code-placement-and-ownership.md` between stores and orchestrators.

- **Backend-authoritative effective view.** Move projection into Rust; frontend mirrors the result. Rejected: drafts-in-progress are inherently UI state. IPC round-trips for every keystroke or filter recompute would either be noisy or require debouncing that interferes with responsive editing. ADR-0002 deliberately keeps drafts on the frontend until save time.

## Consequences

- Components and routes import from `$lib/layout` only. The four edit-layer stores are not part of the public surface.
- The fast/slow path branch in `EditableBowtiePreviewStore` collapses into a single derivation in `effectiveLayoutStore`. `configChangesStore` drafts contribute through the same merge regardless of save state.
- `PickerTreeNode` filter and badge code calls `effectiveRole`/`slotsByRole` instead of reading `leaf.eventRole`. The "?" badge appears only when the effective role is genuinely unknown.
- `saveLayoutOrchestrator` clears persisted drafts on successful save completion. The read model never sees a window where catalog has been rebuilt but drafts still mask it.
- `resolveValue`/`resolveRole` from ADR-0003 become the **internals** of `effectiveLayoutStore`. They do not move; the facade exposes the higher-level API.
- Tests targeting `EditableBowtiePreviewStore`'s preview shape retarget to `effectiveLayoutStore`. Tests for the orchestrator's transition rules stay where they are.
- The aiwiki `owners.md` Stores section gains a "Layout facade" subsection that names the public surface and lists the internal stores it composes.

## Invariants

Structured testable rules for the `/design` audit. Each invariant resolves to OK / Drift / Unknown with file:line evidence.

- `$lib/layout` is the only layout-state import surface for components and routes. The four edit-layer stores (`bowtieMetadataStore`, `configChangesStore`, `bowtieCatalogStore`, `layoutStore`) are not imported by files under `app/src/lib/components/**` or `app/src/routes/**`. Audit: grep imports of those store paths from those directories.
- All display sites for bowtie cards, role filters, slot occupancy, and effective values read through `effectiveLayoutStore`'s composed projections (`effectiveBowties`, `effectiveRole`, `effectiveValue`, `slotsByRole`, `isSlotFree`) — never directly from raw stores. The fast/slow path branch in `EditableBowtiePreviewStore` does not return; any new equivalent is a regression.
- Write entry points (including draft-recording commands like "record a bowtie deletion", "record a role classification", "record a draft value") are re-exported through the facade. Components do not call edit-layer store mutation methods directly.
- (2026-11-26) The import boundary covers all eight edit-bearing stores — the four above plus `channelsStore`, `facilitiesStore`, `connectorSelectionsStore` and `pendingChangesStore` — including type-only, dynamic and relative-path imports from production files under `app/src/routes/**` and `app/src/lib/components/**`. Audit: `app/src/lib/layout/facadeBoundary.test.ts` (test files and `*TestSupport.ts` seeding helpers are exempt).
- (2026-11-26) Facade reads are getter-only domain projections; facade writes are named commands. `$lib/layout` never re-exports a raw edit store. Audit: grep `index.ts` for `export { …Store }` of an edit store.

- (2026-12-13, Spec 022; holds once slice S6 lands) Mismatches on managed fields are derived on demand from expectations (Style Constraint Contracts, and `compile_saved_facility` output) and `LayoutState::effective_config_tree`. They are never stored. Display sites read them only through `effectiveLayoutStore` (`mismatchesForNode` / `ForFacility` / `ForChannel`). Facility Status does not read them. Audit: grep the layout documents for any persisted mismatch field; grep components for mismatch reads that bypass the facade.

When extending this ADR, add or amend invariants in this section rather than scattering them across the file.

## 2026-11-26 extension: enforced boundary with read projections and named commands

Spec 021 S6 closed the F8 drift (16 route/component files imported edit stores directly; the route read raw per-store dirty flags). Decisions:

- **Surface shape.** `$lib/layout` exposes getter-only, domain-grouped projections (`layoutSession`, `bowtieCatalogView`, `channelsView`, `facilitiesView`, `connectorSelectionsView`, `pendingChangesView`) and separately named command delegates. Rejected: re-exporting the raw stores — path-only compliance that leaves mutation authority in every consumer.
- **Enforcement.** A Vitest guard scans production source via `import.meta.glob` raw imports. Rejected: an ESLint `no-restricted-imports` rule — the app has no ESLint setup, so it would add a new lint subsystem to the validation gate.
- **Scope.** All eight Dirty Aggregation contributors, not only the original four, so no equivalent bypass remains.
- **Discard.** Toolbar Discard moved out of `SaveControls` into `discardLayoutEdits()` (see ADR-0012 2026-11-26 extension).

## 2026-12-13 extension: mismatches are derived, never stored (Spec 022)

**Context.** A **Managed field** is a field whose value Bowties expects, because a
Facility produced it or a Channel's Style Constraint Contract fixes or restricts
it. After a re-read, an outside tool may have left a managed field breaking that
expectation: a **Mismatch**.

**Decision.** Mismatches are derived the same way Facility Status is. A pure core
function compares the expectations with the effective values (captured over saved,
then Pending Changes, then config drafts). A Pending Change or draft that carries
the expected value therefore means there is no mismatch. Facility expectations come
from `compile_saved_facility`, which compiles from the facility record and channel
bindings with no allocation, release or outside-owner facts, so a drifted node
cannot erase its own expectation. The layout is authoritative for managed fields,
and the node is authoritative for every other field.

Rejected: storing each facility's produced values in `facilities.yaml`. It stores
derived data, needs a migration for existing layouts, and goes stale when inputs
from another node change. Also rejected: reusing the editor's
`compose_from_layout`. It is a proposal workflow that returns no edits when any
issue exists, so a drifted pin could hide its own mismatch.

**Consequences.** Mismatches persist across reopen and clear by themselves. They
are refreshed from one owner. Facility Status stays structural.

### 2026-12-19 amendment: how S6 delivered channel mismatches

- **Derivation (core).** `bowties_core::managed_fields`:
  - `managed_field_expectations` builds a channel's expectations from the slot projection, the effective node-mode selections and the effective channels (ADR-0013 2026-12-19).
  - `check_expectations` / `derive_mismatches` / `derive_layout_mismatches` compare them with `effective_config_tree`.
  - `managed_field_summary` groups them by owner.
  - `reconcile_reread` uses `check_expectations` against the fresh tree, so a re-read change is classified as Unmanaged, ManagedCompatible or Mismatch by the same compliance rule.
- **Reads.** IPC `get_layout_mismatches` and `get_managed_fields`. The frontend reads only through `effectiveLayoutStore.mismatchesForNode` / `mismatchesForChannel` / `mismatchAt` / `managedFieldsForNode`. `mismatchAt` is a per-field *status*: it is never an entry in `fieldChangeLayers`, and Dirty Aggregation never counts it.
- **One refresh owner.** `mismatchRefreshOrchestrator` is the only caller of those IPCs and the only writer of `mismatchesStore`. Its two inputs:
  - a debounced push of the complete draft set (config drafts, plus facility, channel and node-mode selection deltas) through `syncLayoutDraftsToBackend`;
  - the backend `layout-state-changed` event (ADR-0015 2026-12-19).
  Pushes and fetches are serialized, latest revision wins, and it is a `layoutScopedParticipants` member.
- **Relation to the rejected option.** The draft push feeds a derived diagnostic. It is not the "backend-authoritative effective view" rejected above: the editing view stays frontend-owned, and nothing is pushed per keystroke (pushes are debounced and carry the complete set).
- **Facility side.** `mismatchesForFacility` and the facility expectations arrive with S8.

### 2026-12-20 amendment: Restore is a draft (S7)

- **Owner.** `mismatchResolutionOrchestrator.restoreMismatch` is the only Restore owner. It stages `MismatchDto.restoreValue` as an ordinary config draft through `configEditor.applyEdit`, so Restore follows ADR-0012 like any other edit: Save promotes it to a Pending Change, and the existing writer writes it. Because a draft carrying the expected value takes part in the derivation, the mismatch clears after the debounced draft push, with no separate clean-up. Discard brings it back.
- **Guard.** Restore is refused while any re-read runs (FR-004a), as Sync Panel Apply is. It runs only on a user action, never from a tree reload or config read (FR-023).
- **Reads.** `mismatchAt` also returns the underlying `MismatchDto`, so the field chip can offer Restore. It is still a status, not a `fieldChangeLayers` entry.
- **Tests.** `mismatchResolutionOrchestrator.test.ts` (staging, guards), `routes/page.route.test.ts` (overview Restore stages the draft and the refetched empty set clears the surfaces; disabled while re-reading), `NodeOverview.test.ts`, `TreeLeafRow.test.ts`.

### 2026-12-20 amendment: facility expectations, "can't check" and pin clashes (S8)

- **What a saved facility produces.** `bowties_core::facility_check::compile_saved_facility` is the one owner. The ABS and Panel compilers are split into a plan stage (allocation, claims, owner checks, release) and a pure emit stage (`signaling/emit.rs`, `panel/emit.rs`). The proposal compile runs plan then emit, with unchanged output. The saved compile runs emit only, over the saved record, resources, Logic placement and `lampRow` rows. The emit input has no field for slot flags, output owners, Logic Function values or hardware evidence, so drift anywhere on the board (on the facility's own fields, or an outside Logic slot or row) cannot erase an expectation.
- **One record mapping.** `saved_block_signals_input` and `saved_panel_input` map a saved record and its bindings to compile input. The saved compile uses them, and so do the editors' `startEdit` and the facility diagram, through IPC `get_facility_edit_seed` (after `syncDraftsForComposition`). The seed reads the full effective view, so the editors open exactly as before. The frontend has no copy of the mapping.
- **No expectation on a path the compile reads.** The emit stage declares node-read paths. An expectation is never derived from one, because Save would turn it into "accept" (FR-022). The Panel lamp pin (Lamp Selection) is the one case: the pin belongs to the node (ADR-0013 2026-11-25), so changing it outside Bowties is an ordinary change. Lamp On, Lamp Off and Lamp Description keep Fixed expectations. Amended 2026-12-21 (Spec 022 S8e): an ABS signal lamp's Lamp Selections in the mast rules are node-read too, because signal lamp pins belong to the board (ADR-0013 2026-12-21); the mast's unused appearance slots keep their Fixed expectations.
- **One check result.** `managed_fields::layout_expectations` combines channel and facility expectations with `unchecked` facilities (a typed reason, and the nodes the saved inputs name). `derive_layout_mismatches` returns `LayoutCheck { mismatches, unchecked, pin_clashes }`, and IPC `get_layout_mismatches` returns all three under one revision. `reconcile_reread` reads the same source. Facility mismatches offer Restore, change the setup ("Edit facility") and leave; there is no accept for any owner. The frontend reads `mismatchesForFacility`, `uncheckedForNode` / `uncheckedForFacility` and `pinClashesForFacility` through the facade. Facility Status reads none of them.
- **Pin clashes are a warning, not a mismatch.** `signaling/outputs.rs` `output_claimants` lists every claimant of every pin. `signal_outputs_from_configuration` is its strict wrapper, with the same errors for the proposal. `panel/compiler.rs` `classify_pin_claim` names the owner kind for both `check_lamp` and `facility_check::panel_pin_clashes`. Clashes come from the effective tree, whatever made the change, and never feed the expectations.
- **Restore origin.** `restoreMismatch` passes `{ facilityId }` as the draft's origin for a facility owner, so the Pending Change is tied to the facility.
- **Rejected.** An intent view of the pin (saved, then Pending Changes, then drafts, without captured): Save would commit the captured pin and the mismatch would vanish. Persisting the pin in `lampRow`: it reverses ADR-0013, and pin changes outside Bowties should be accepted. A Verify-mode flag on the existing compilers: drift leakage would be guarded only by convention. Two record mappings pinned by fixtures: they would catch only the cases the fixtures enumerate.
- **Tests.** `bowties-core/tests/facility_check.rs` (parity with the proposal compile, drift robustness, can't-check reasons, the mappings, facility expectations, pin clashes), the `block_signals_compiler.rs` and `panel_compiler.rs` emit tests, the `app/src-tauri` `reread` and `facility_seed` tests, `mismatchFacade.test.ts` (the reads; Facility Status unchanged), `mismatchResolutionOrchestrator.test.ts`, the editor orchestrator tests, and `routes/page.route.test.ts`.

## 2026-12-20 extension: one facility warning list; Done's outcome is a join (Spec 022 S8c)

- **One list, one wording.** `effectiveLayoutStore.facilityWarnings(facilityId)` is the one list of a facility's warnings: its mismatches, its Panel pin clashes and its "can't check" notice, as a typed union. It is built from the existing filters over the one check result. `utils/facilityWarningText.ts` is the only place that words them, for a card or (with Done's outcome) for an editor. Its exhaustive switch makes a new warning kind fail to compile until it has wording. The facility cards and both editors render the same list, so the editor always shows what the card warns about.
- **Part attribution is domain data.** A produced edit carries `part_id` (an ABS signal ID or a Panel entry ID) from the emit stage. The facility expectation and the mismatch owner DTO (`partId`) carry it through, and the facade names the part from the record. Display names never cross the IPC.
- **Done's outcome is a join, not a comparison.** `utils/boardOverwrites.ts` joins a facility's mismatches with the editor's dry-run edits on (node key, space, address). An edit that writes the mismatch's restore value "puts back"; any other value "changes to". There is no second board-against-saved comparison, so the node-read Panel lamp pin (never a mismatch) is never listed, and the editor's own new values are not reported as reverts.

## 2026-12-20 extension: one pin-claimant record; one pin map vocabulary (Spec 022 S8d)

- **One record says who uses a pin.** Core `signaling::PinClaimant` (`mast { mast, facility, partId = signalId, lamp }` / `directLamp { row, facility, partId = entryId, description }`) is produced once by `attribute_output_facilities`. The ABS preview's output hosts (`claimants`), the Panel `panel_wiring_facts` pins (`PinFact.claimants`) and the pin-clash check (`PinClash.claimant`) all carry it. The Tauri layer no longer re-classifies claims, and no layer recovers identity by parsing the "Mast N" display string (kept only for `ReleaseRequest` and preview diagnostics).
- **One vocabulary, worded in the frontend.** `utils/pinOwnerText.ts` names every claimant: another facility's part with the facility in parentheses ("B3 East · Red (Test)", "B4 (Test Panel)"), an outside lamp as "Outside Bowties · …". The facade resolves part names (`claimantPartName`); display names still never cross the IPC. `utils/pinView.ts` maps a pin to its `PinGrid` state, who line, sub-label and aria text and holds the one legend table; each editor passes only its context (facility, part noun, pins held in its draft). `utils/wiringIssueText.ts` words blocking wiring issues through the same naming.
- **One way to show part messages.** `Facilities/FacilityPartMessages.svelte` draws an editor part's messages by typed severity (blocking first as alerts, then warnings) in the selected part's pane, and owns the rule that a blocking clash hides the matching pin-clash warning.

## 2026-12-21 extension: board facts ride the layout check (Spec 022 S8e)

- **A board-derived fact shown beside saved data comes from the layout check, not the saved inventory.** A Signal channel's lamp pins belong to the board (ADR-0013 2026-12-21), so the Railroad channel row reads them from core `LayoutCheck.signal_board_pins` (the channel-id join done in core), shipped in `LayoutCheckDto.signalBoardPins`, held by `mismatchesStore` and read through `effectiveLayoutStore.signalBoardPins(channelId)`. One refresh owner (`mismatchRefreshOrchestrator`) keeps it current after Done, Discard and rollback. `list_channels` stays the saved inventory. Rejected: attaching the pins to the channel listing (stale after Done; its only refresh, `channelsStore.loadChannels`, resets the baseline) and a sibling IPC and store (two results that can disagree).
- **A "can't check" the editor already explains is not repeated.** `CannotCheckReason::SignalLampMixed` names a lamp set to several board pins. The editors drop that `unchecked` from their top block because the lamp pane's blocking `signalLampMixed` issue says the same thing with the action to take (`utils/facilityWarningParts.ts` `explainedByEditor`). Cards and the overview still show it.
- **A clash the edit already resolves is not shown in the editor.** A pin-clash warning about a part whose lamp the edit has moved to another pin is dropped from that editor, and so is a mixed-lamp can't-check once the edit picks that lamp's pin (`utils/facilityWarningParts.ts` `withoutResolvedByEdit`, fed the editor's holds). The card keeps it until Done stages the move; then the layout check over the effective tree clears it.
- **Cards summarise; editors explain.** A facility card shows one attention summary and a mark on each affected part (`utils/facilityAttention.ts`); the full wording stays in the editors' part panes and the board overview.
