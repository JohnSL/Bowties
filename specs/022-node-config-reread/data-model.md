# Data Model: Re-Read Node Configuration

This feature adds no layout file, no schema version and no migration (FR-028a). Everything new below is in memory: derived values, a backend draft entry, or frontend session state. Rust names are given; TypeScript mirrors them in camelCase over IPC.

## Persisted (existing, unchanged shape)

### NodeSnapshot (`nodes/<key>.yaml`, `bowties-core/src/layout/node_snapshot.rs`)

| Field | Change in this feature |
|---|---|
| `captured_at` | Set to the re-read time after a successful re-read. It is written immediately when nothing changed (R6), and otherwise on Save. |
| `capture_status` | Set to `Complete`, because a successful re-read is always complete. |
| `cdi_ref` | Replaced on Save when the CDI changed (R8). |
| `config` (path → `{value, space?, offset?}`) | Replaced by the fresh tree on Save, with offsets taken from the current CDI. |

### PendingChange (`layout/pending_changes.rs`)

The type is unchanged. A re-read can set `status` to `AlreadyApplied` or `Conflict`, and can set `error` to the conflict reason. These are staged, then persisted on Save (R7).

### LayoutFile.bowties

The type is unchanged. An entry can be removed through the existing bowtie metadata delete delta (R9).

## Derived (never stored)

### Expectation

| Field | Type | Notes |
|---|---|---|
| `node_key` | NodeKey | |
| `path` | String | CDI path, in the same form as the snapshot keys |
| `space`, `offset` | u8, u32 | Resolved from the current CDI, for staging Restore |
| `rule` | `Fixed(value)` \| `Restricted { allowed: Vec<value> }` \| `NotIn { denied: Vec<value> }` | `AllowValues` with one value gives `Fixed` |
| `owner` | `Facility { facility_id, name }` \| `Channel { channel_id, name, style }` | One expectation per owner. If two owners expect the same field, both are reported. |
| `restore_value` | value? | Fixed: the value. Restricted: the first allowed value. NotIn: `None`, so Restore is not offered. |

Built by `managed_field_expectations(layout, node_key)` (R4). It is recomputed whenever it is needed.

### Mismatch

| Field | Type | Notes |
|---|---|---|
| `expectation` | Expectation | |
| `kind` | `ValueBreaksRule { effective_value }` \| `FieldMissing` | `FieldMissing` applies when the path is not in the node's current CDI (FR-037) |
| `resolutions` | set of `Restore`, `ChangeSetup`, `Leave` | `Restore` is never offered for `FieldMissing` (FR-019). No "accept the node's value" choice exists for any field, and FR-022 forbids it for facility fields. |

**Invariant**: a mismatch exists if and only if the expectation fails against `effective_config_tree(node)`. That tree is captured over saved, with Pending Changes and config drafts on top. A Pending Change or draft that carries the expected value therefore hides the mismatch (FR-016).

### ManagedFieldSummary (overview list, FR-029)

This summary groups the node's expectations by owner. For example: Logic 1–6 and Track Circuits 1–2 belong to facility *North Main ABS*, and Lamp rows 3–8 to facility *Yard Panel*.

### Event usage

`BTreeMap<EventIdHex, BTreeSet<(NodeKey, Role)>>` over the effective trees of every layout node, including offline and placeholder nodes. It feeds bowtie effects and FR-033.

## Reconciliation (pure, `bowties-core/src/reread/`)

### RereadInput

| Field | Notes |
|---|---|
| `node_key` | |
| `previous` | Path-keyed leaves of the saved snapshot, or of the captured tree when the node has never been saved |
| `fresh` | Path-keyed leaves of the fresh read |
| `cdi_changed` | bool |
| `expectations` | Vec<Expectation>, computed against the fresh tree's CDI |
| `waiting_pending_changes` | The node's Pending Changes where `is_waiting()` is true |
| `event_usage_before`, `event_usage_after` | Layout-wide event usage, with the node's tree swapped for the fresh one in the "after" set |
| `stored_bowties` | Entries with `created_by_facility` |

### RereadOutcome

| Field | Notes |
|---|---|
| `values_read` | Leaf count |
| `changes: Vec<GroupedChange>` | |
| `added_paths`, `removed_paths` | Filled only when `cdi_changed` is true |
| `dispositions: Vec<PendingChangeDisposition>` | `{ change_id, status: AlreadyApplied \| Conflict, reason? }` |
| `bowtie_effects: Vec<BowtieEffect>` | |
| `bowtie_removals: Vec<EventIdHex>` | |
| `has_layout_changes` | True when any value differs, or there are dispositions, removals or CDI changes. False selects the `capturedAt`-only write (R6). |

### GroupedChange

`{ path, space, offset, old_value, new_value, group, hidden, owner? }`, where `group` is `Unmanaged`, `ManagedCompatible` or `Mismatch`.

Classification takes the fresh value against the node's expectations (FR-011 to FR-014):

| Condition | Group |
|---|---|
| No expectation | `Unmanaged` (`hidden` is set when a hide constraint applies) |
| Expectation satisfied | `ManagedCompatible` |
| Expectation broken | `Mismatch` |

### BowtieEffect

`{ event_id_hex, name?, kind }`, where `kind` is one of `GainedProducer`, `LostProducer`, `GainedConsumer`, `LostConsumer`, `Appeared`, `Disappeared` or `StoredEntryRemoved`.

## Captured layer contract (in memory, `LayoutState.captured`)

*Revised in `/design` on 2026-12-13, replacing the earlier `RereadDraft` layer. See research R5.*

**Rule**: the captured layer holds actual values read from the bus that are not yet saved. There is no new layer.

### CapturedNode (existing type, extended)

| Field | Change |
|---|---|
| `tree` | The fresh annotated tree from a complete read, written only after the read completes. Already the base for `get_node_tree` and `effective_config_tree` (captured over saved). |
| `captured_at` | **New.** The read time. Save copies it into the snapshot. |
| `cdi_ref` | **New.** Set when the node's CDI changed (R8). Save moves it into the snapshot. |
| `dispositions` | **New.** Pending Change dispositions from a re-read (R7), applied on Save. |

Derived predicate: `has_unsaved_capture(key)` is true when the node has a saved snapshot and its captured tree differs from the saved values (compared by path), or when `dispositions` is not empty. The frontend `capturedChanges` dirty bucket mirrors the keys for which it is true.

| Transition | Effect |
|---|---|
| A complete re-read with changes | Writes `tree`, `captured_at`, `dispositions` and possibly `cdi_ref`; the node becomes unsaved |
| A complete re-read with no changes | Updates only the saved `captured_at` and writes that node file (R6); the node stays saved |
| A confirmed bus write | Updates saved and captured together; the node never becomes unsaved |
| Save | Commits captured into saved: snapshot config and offsets, `capturedAt`, `cdiRef`, and dispositions into `pending_changes` |
| Discard | Drops the captured `tree`, `captured_at`, `cdi_ref` and `dispositions` for saved nodes, which fall back to the saved snapshot |

## Frontend session state

### NodeRereadState (`nodeRereadStore`, per node key, session only, never marks the layout unsaved)

| Variant | Data |
|---|---|
| `idle` | |
| `waiting` | queue position |
| `reading` | `{ elementsRead, totalElements, percentage }` |
| `succeeded` | `{ at, summary: RereadOutcome summary, flashUntil }` |
| `failed` | `{ at, reason }` |
| `cancelled` | `{ at }` |

Transitions:

```text
idle|succeeded|failed|cancelled --request--> waiting --dequeue--> reading
waiting --cancel--> cancelled
reading --complete--> succeeded
reading --cancel--> cancelled
reading --error/offline/timeout--> failed
failed|cancelled --Retry--> waiting
```

The row shows the result line until `flashUntil` passes, then shows the model text again. While the node has a mismatch, the row keeps its marker (FR-006).

### Eligibility (pure)

Inputs: `online`, `placeholder`, `readingOrQueued`, `beingWritten`, `hasUnsavedEditsForNode`, `acquisitionRunning`, and `selected` (Tools menu only).

Output: `{ enabled, reason }`. The reason codes are `offline`, `placeholder`, `alreadyReading`, `beingWritten`, `unsavedEdits`, `acquisitionRunning` and `noSelection`.

### Dirty Aggregation

A new bucket, `capturedChanges`, counts the nodes for which `has_unsaved_capture` is true. It takes part in discard (`layoutEditParticipants`, which calls `discard_captured_changes`) and lifecycle reset.
