# Research: Re-Read Node Configuration

Phase 0 decisions for [spec.md](spec.md). Each entry gives the decision, why, and what else was considered. Code references are to the current tree (2026-12-13) and are confirmed again in `/design`.

## R1 Read into a buffer, then reconcile

**Decision**: Split the body of `read_all_config_values` (`app/src-tauri/src/commands/cdi.rs` ~L2204) into two parts:

- A **read stage**. It builds the read plan, reads every batch through `state.peer_session(...)`, and returns the raw bytes keyed by space and address. It sends progress through a sink and changes no state.
- A **commit stage**. This is the existing merge into `LayoutState`, the proxy tree update and the `node-tree-updated` event.

The first-read path calls both stages, so its behaviour does not change. Re-read calls only the read stage, builds a fresh tree, and hands that tree to reconciliation (R3).

**One annotated tree build** (design F-R2): building the tree, merging values and applying profile annotations become one function. The first read and re-read both use it. Today the read path builds the tree with `build_node_config_tree` and does not apply annotations (backlog item "Profile-annotation timing race on live proxy trees"), so this fixes that item instead of copying it.

**Re-read completeness rule**: a re-read is complete only when there is no `abort_error`, `failed_reads == 0`, and the read was not cancelled. Any other result is a failure (FR-008) and nothing is staged. Today's first read counts element failures and carries on. Re-read must not do that.

**Why**: the existing read only touches layout state at node end (cdi.rs ~L2607–2627), so the seam already exists. Reusing the read stage keeps one read loop (DRY). If re-read went through the commit stage, a successful read would overwrite the captured layer before classification, which would break Discard (FR-005 of US1) and SC-003.

**Alternatives rejected**:

- *A second read loop for re-read.* It would duplicate batching, the timeout and diagnostics.
- *Commit, then diff against a copy.* It mutates the captured layer and the proxy tree before the user accepts anything, and Discard would have to undo the write-through, which ADR-0012 rejects.

## R2 One frontend owner for the queue, and a backend single-flight guard

**Decision**:

- A new `nodeRereadOrchestrator` (`app/src/lib/orchestration/`) owns the queue in request order, runs one re-read at a time, and owns cancel, Retry and the per-node states (waiting, reading, succeeded, failed, cancelled).
- The backend command reads one node. It refuses with `Busy` while any configuration read is running. That covers the first-read acquisition session too, through a single-flight flag next to `config_read_cancel` (`app/src-tauri/src/state.rs` ~L128).
- Cancelling a **queued** re-read only removes it from the frontend queue. Cancelling the **running** re-read calls the existing `cancel_config_reading`. That command is checked between batches, so cancel takes effect within one batch timeout (≤ 3 s, `READ_MEMORY_TIMEOUT_MS`).

**Why**:

- FR-005a asks for global one-at-a-time. ADR-0016 serialises exchanges per peer only.
- Open idea #18 (frontend intent single owner for per-peer commands) points to one frontend owner for the intent.
- The backend guard protects the shared `config_read_cancel` flag from two concurrent reads.

**Alternatives rejected**: a backend queue. It would duplicate per-node UI state in the backend, and Waiting and cancel-from-queue are pure UI concerns.

## R3 One pure reconciliation owner in `bowties-core`

**Decision**: add a new pure module, `bowties-core/src/reread/`. Its entry point is `reconcile_reread(input) -> RereadOutcome`, and its inputs are:

- the previous snapshot tree, and the fresh tree,
- whether the CDI changed,
- the expectations for the node (R4),
- the node's waiting Pending Changes,
- event-ID usage for the whole layout, before and after (R9).

`RereadOutcome` holds the grouped changes, the Pending Change dispositions (R7), the bowtie effects and removals (R9), and the CDI added and removed fields (R8).

The Tauri workflow module `app/src-tauri/src/reread/` gathers the inputs from `LayoutState`, calls the reconciler, and stages the result (R5).

**Why**: FR-015 says classification must not depend on the trigger. A pure function of its inputs gives that, and it is the single place later triggers call: re-read all, reconcile on open, the reboot hint. Code placement puts pure domain logic in `bowties-core`.

**Comparison key**: the CDI path, using the snapshot path keys from `flattened_config_entries` (`layout/node_snapshot.rs` ~L276). It is used whether or not the CDI changed, so there is one comparison path.

## R4 Managed-field expectations, derived from the layout setup

**Decision**: add a new pure function, `managed_field_expectations(layout, node_key) -> Vec<Expectation>`, placed with the reconciler or in a sibling `bowties-core/src/managed_fields/`; `/design` picks one. It has two sources.

1. **Channels.** Take every channel bound to a pin on the node that has a Style. Resolve the Style Constraint Contract rules to concrete paths through the existing resolver (`profile/resolver.rs`, `collect_validity_rules` in `profile/mod.rs`). Map each rule:

   | Rule | Expectation |
   |---|---|
   | `AllowValues` with one value | **Fixed** |
   | `AllowValues` with several values | **Restricted** (the allowed set) |
   | `DenyValues` | **Restricted** (complement: "not in" the denied set) |
   | `HideSection` | no expectation (FR-014) |
   | `ReadOnly` | no expectation; no shipped rule uses it |

2. **Facilities.** Use a new core owner, `compile_saved_facility(layout, facility_id)` (design F-R1). It builds the compile input from the facility record and channel bindings: `SignalResources` (node, mast, track circuits), `logic_placement`, the signals' `signalLccRgOutputs` bindings, and the panel lamp channels' `lampRow` bindings. It then compiles with **no allocation, no release, and no detection of pins owned outside Bowties**. Every produced edit for the node is **Fixed** (FR-013), and its owner is the facility.

**Why not reuse `compose_from_layout`** (confirmed in `/design`, 2026-12-13): compose is the editor's *proposal* workflow. It gathers pin-owner and outside-owner facts from the effective trees, including the node itself, and returns **no edits at all** when any issue exists (`compose.rs` ~L141–150). A drifted claimed pin could raise an issue and silently erase the expectations that should flag it.

Today the record-to-input mapping exists only in the frontend editors (`blockSignalsEditorOrchestrator.startEdit`, and the same for the panel). `compile_saved_facility` becomes the one owner of that mapping, and the editors' `startEdit` rebuilds from it.

Claimed slots already come from the records (`claimed_slots_where`, `signaling/slots.rs` ~L283).

Regression test: a drifted claimed row or mast still yields the original expectation.

**Rejected: storing each facility's produced values** in `facilities.yaml`. That stores derived data (ADR-0004), needs a migration for existing layouts, and goes stale when inputs from another node change (occupancy events).

**Why**: the proposal says "existing declarations, not a new rule system". The compilers are already pure and on demand, and nothing is stored, as ADR-0004 requires.

**Fix-and-hide check (spec Assumptions)**: confirmed that there are none. `RR-CirKits.shared-daughterboards.yaml` has 63 constraint rules: 54 `allowValues` and 9 `hideSection`. No target path and ordinal set carries both a value rule and a hide. So the "show the hidden field on a mismatch" behaviour is not built in this feature. Classification still treats hidden fields without an expectation as unmanaged.

**Restore value for a Restricted field**: the first allowed value in contract order. The overview shows that value before the modeler confirms. The pre-drift value is not kept after Save, so it cannot be the target.

## R5 A re-read writes into the captured layer, which becomes the honest "actual, unsaved" layer

*Revised in `/design` on 2026-12-13. The earlier backend-held `RereadDraft` layer is rejected below.*

**Model**: a node's configuration values sit in a two-by-two grid. One axis is actual (on the node) versus planned (to write). The other is saved versus unsaved.

| | Saved | Unsaved |
|---|---|---|
| **Actual** | saved snapshot | **captured layer** |
| **Planned** | Pending Changes | config drafts |

Every cell already exists. Re-read needs no new layer.

**Decision**: the captured layer (`LayoutState.captured`, `layout/state.rs`) gets an explicit contract.

- It holds **actual values read from the bus that are not yet saved**.
- For a node that has a saved snapshot, the node is unsaved exactly when its captured values differ from the saved snapshot, or when the captured layer carries Pending Change dispositions or a newer `capturedAt` with changes.
- **Only a read creates such a difference.**
  - A bus write that the writer confirmed updates saved and captured together, and the saved side is already persisted through its Pending Change, so it never looks unsaved.
  - Today `config_tree_mut` falls through to the **saved** tree when no captured tree exists. Its writers mutate whichever tree they find:
    - the single-value read at `cdi.rs` ~L1863,
    - the write-backs at `cdi.rs` ~L2688 and ~L2729,
    - the Sync apply update at `sync_panel.rs` ~L611.
  - These writers must follow the rule above.
- **Save** commits captured into saved for every node and builds snapshots from LayoutState (captured over saved). The proxy trees are no longer a separate source. `capturedAt` is stamped at **read** time, not save time. Pending Change dispositions (R7) are applied.
- **Discard** drops the captured trees and dispositions of saved nodes, so they fall back to the saved snapshot. Nodes discovered in this session but never saved keep today's behaviour.
- **Re-read** writes the fresh, annotated tree (R1) into the captured layer, and only after a complete read. `get_node_tree` already returns captured over saved, `effective_config_tree` already uses that base, and `node-tree-updated` already refreshes the frontend. So no new value layer is needed in the frontend or the backend.
- Frontend Dirty Aggregation gains one bucket, `capturedChanges`, which mirrors the node keys the backend reports as different. It is discarded through `layoutEditParticipants` and reset by `layoutLifecycleOrchestrator`.
- Bowtie removals (R9) go through the existing bowtie metadata draft deltas, so the same Save or Discard covers them.

**Verified**: the first-read acquisition does **not** re-read saved nodes on connect. Layout open marks them as read (`offlineLayoutOrchestrator.ts` ~L165), and `getUnreadConfigEligibleNodes` (`configReadOrchestrator.ts` ~L37) skips them. So the contract creates no silent unsaved changes on connect.

**Delivered as**: a REFACTOR slice ("Captured layer contract") before re-read accepts changes. Its invariant is that behaviour does not change. It is guarded by the existing save, sync and offline Pending Change regression tests, plus a new test: a confirmed write never marks the layout unsaved.

**Rejected**:

- *A backend-held `RereadDraft` layer* (the first plan). It would be a second "actual, unsaved" layer beside captured. It would also need changes to `get_node_tree`, the save precedence (the proxy over the draft) and the frontend tree loading, and it would leave the captured layer's mixed contract in place.
- *Write the snapshot immediately.* This violates ADR-0012 and FR-010.
- *Store the re-read as config drafts.* The writer would then send the node's own values back to it.

## R6 Write `capturedAt` alone after a re-read with no changes

**Decision**: add a journaled single-node write. It is a `SavePlan` holding one `nodes/<key>.yaml` target and runs through `layout/journal.rs::execute` (ADR-0006). The backend calls it inside the re-read workflow when the outcome has no configuration differences, no dispositions and no bowtie removals. It updates the saved snapshot's `captured_at` in memory and writes nothing else. The layout stays saved (FR-028b).

If the node is not persisted in the layout (discovered only, not yet saved), nothing is written. Its captured data updates in memory as it does today, because the whole node is already unsaved.

**Why**: the journal already handles partial target lists and leaves unchanged files alone. FR-024 guarantees the node has no unsaved edits, so writing its file cannot persist anyone's draft.

## R7 Pending Change dispositions use address identity when the CDI is unchanged

**Decision**: a Pending Change is identified by node, space and offset (`layout/pending_changes.rs`). When the CDI is unchanged, the address identifies the field, which satisfies FR-025's "by field identity". The reconciler maps each waiting Pending Change of the node like this:

| Case | Disposition |
|---|---|
| The fresh value equals the planned value | **AlreadyApplied** (committed and counted, as with "already on the board" in `sync/classifier.rs`) |
| The fresh value differs from both the baseline and the planned value | **Conflict**, with the reason "changed on the node to X" |
| The fresh value equals the baseline | Unchanged; the change stays Pending |
| The CDI changed (FR-026a) | **Conflict** for every waiting change, with the reason "node's firmware/CDI changed" |

The dispositions are held with the node's captured layer and persisted on Save. Discard drops them. The writer is unchanged.

**Why**: this uses the same three-way rule as the writer (`sync/writer.rs` ~L279), so the meaning is shared. Path-based addressing stays in issue #32.

## R8 CDI change detection

**Decision**: the CDI has changed when the node's current CDI identity differs from the snapshot's `cdi_ref`. The current identity is the cache key from the fresh SNIP (mfg, model, software version) plus the CDI fingerprint. On a change:

- read with the current CDI (`get_cdi_from_cache`, cdi.rs ~L1501),
- compare by path,
- list the fields that appear only in the new CDI as added and those only in the old one as removed,
- treat a managed field that no longer exists as a mismatch of kind `FieldMissing`,
- on Save, move `cdi_ref`, the offsets and the CDI XML.

If the current CDI is not cached, the re-read fails before reading, with the reason "the node's current CDI isn't downloaded — use Re-download CDI for Selected Node". This matches the existing `resolveConfigReadPreflight`.

**Why**: FR-036 says do not block. Nothing compares fingerprints today, so this is new code, and it belongs in the backend workflow.

## R9 Bowtie effects and orphan removal

**Decision**:

- Add a pure helper that maps event ID to the set of nodes using it. It covers every layout node, including offline and placeholder nodes, through `signaling/facts.rs::effective_trees`, using the same event-slot classification the catalog uses.
- The reconciler compares the re-read node's producer and consumer event sets before and after. From that it reports gained or lost producers and consumers, and bowties that appeared or disappeared.
- It proposes removing stored `LayoutFile.bowties` entries that meet all three FR-033 conditions. Entries with `created_by_facility` set are never removed.
- The frontend stages each removal as the existing bowtie metadata delete delta.

**Why**: the catalog (`bowtie/catalog.rs` `merge_layout_metadata` ~L643) turns unused stored entries into empty Planning cards, and FR-033 exists to prevent that. Using the existing delete delta keeps Save and Discard behaving as one unit.

**Catalog refactor** (design F-R3): the event-usage helper becomes the catalog's source too. That retires the catalog's private Pending Change overlay (`commands/bowties.rs` ~L385) and resolves the backlog item "Bowtie catalog reads configuration through the effective view". It is delivered as a REFACTOR slice before the bowtie slice.

## R10 Mismatches are derived in the backend and read through the facade

**Decision**: add a pure function, `derive_mismatches(layout) -> Vec<Mismatch>`. It compares the expectations (R4) with `LayoutState::effective_config_tree`, which already layers captured over saved, then Pending Changes, then config drafts. Nothing is stored.

- IPC: `get_layout_mismatches` and `get_managed_fields(node_key)`.
- Frontend: a store keeps the last result. `effectiveLayoutStore` exposes `mismatchesForNode`, `mismatchesForFacility` and `mismatchesForChannel`, and is the only read surface (ADR-0004 facade).
- **One refresh owner** (design F-R4, an acceptance criterion of the mismatch slice): the refetch hangs off one place that already sees every change to layout state. That is the existing draft-sync point plus the layout lifecycle and `node-tree-updated` events. If that is not enough, the fix is one backend "layout changed" signal, not more triggers spread across orchestrators.

**Why**:

- Expectations need the backend compilers (R4).
- FR-016 needs Pending Changes and drafts counted, and only `effective_config_tree` has all the layers.
- Because the result is derived, it survives reopen and clears by itself (SC-004, SC-005).
- Facility Status is untouched (FR-018).

**Alternatives rejected**: deriving in the frontend. It would duplicate the compilers or ship every expectation to the frontend.

## R11 Eligibility is one pure rule used by every entry point

**Decision**: add a pure helper, `rereadEligibility(inputs) -> { enabled, reason }`, in `app/src/lib/utils/`. Its inputs are online, placeholder, reading or queued, being written, has unsaved edits for the node, and acquisition running. The overview button, the sidebar context menu and `menuEnableState.canRereadConfig` all use it, and the reason becomes the tooltip.

Its inputs come from these owners:

| Input | Source |
|---|---|
| Unsaved edits for the node | `effectiveNodeStore.hasUnsavedEditsForNode(key)`: `configChangesStore.hasDraftsForNode(key)` or an unsaved captured change for the node (`capturedChanges` bucket, R5). Facility- and channel-staged edits are config drafts carrying an origin, so they are covered. |
| Being written | A small `configWriteActivity` state, set by the Save-with-bus-writes and Sync apply orchestrators with the node keys of the batch in flight. No such flag exists today. |

**Why**: FR-002 and FR-004 need the same rule at three entry points (DRY).

## R12 UI placement

**Decision**:

- The config route chooses `NodeOverview` when a node is selected with no segment; otherwise it shows `SegmentView`. Today `SegmentView` shows "Select a segment…" at ~L228.
- `configSidebarStore` gains `selectNode` (select, and expand if collapsed). `toggleNodeExpanded` stops selecting and becomes chevron-only. Keyboard and double-click are handled in `NodeEntry`.
- Extract a shared `ContextMenu` component from the ad hoc menu in `NodeList.svelte` (~L328), because the sidebar row becomes its second caller.
- Row progress: `NodeEntry` replaces `NodeLabel`'s second line with a progress bar, "Waiting…" or the brief result, at a fixed height.
- Progress uses a distinct `node-reread-progress` event, so the first-read listener (`+page.svelte` ~L1020) is not affected.
- The menu adds item `menu-reread-config` and arg `can_reread_config` (`menu.rs`, `lib.rs` `update_menu_state` and `on_menu_event`, `menuListeners.ts`).
- In the Sync Panel, Apply is disabled with a `title` tooltip while a re-read is running or queued (FR-004a). Restore on mismatches follows the same rule.

## R13 Restore and change-the-setup

**Decision**:

- **Restore Bowties' values** stages config drafts through `configChangesStore.set(key, value, origin)`. Facility fields carry origin `{ facilityId }`. Channel fields carry **no origin** (design F5): `PendingChangeOrigin` has only `facility_id`, and nothing would read a `channelId` (YAGNI). Save then writes them through the existing writer (ADR-0001). The effective tree includes drafts and Pending Changes, so the mismatch becomes an ordinary Pending Change straight away (FR-016, US3-3).
- **Change the setup** navigates to the facility editor, or to the channel's unbind action. No new workflow is needed.
- Nothing is offered for `FieldMissing` (FR-019), and nothing accepts the node's value for a facility field (FR-022).

**Owner**: a small `mismatchResolutionOrchestrator`.

## Constitution note

Principle VI (TCP-only) is stale relative to the shipped transports. This feature adds no transport or protocol behaviour and emits no new message in `lcc-rs`: it reuses memory-config reads through the existing peer session. So the gate is unaffected, and there is no JMRI-alignment emit site to cite (ADR-0019).
