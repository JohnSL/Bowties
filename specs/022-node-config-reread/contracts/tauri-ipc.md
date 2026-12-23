# Tauri IPC Contract: Re-Read Node Configuration

All payloads use camelCase over IPC. Command modules own validation and error translation. The workflow lives in `app/src-tauri/src/reread/`, and the pure logic in `bowties-core/src/reread/`. Names are placements, and `/design` confirms them.

## Commands

### `reread_node_config`

```ts
invoke<RereadResult>('reread_node_config', { nodeId: string, readId: string, timeoutMs?: number })
```

The command reads the whole node into a buffer and reconciles it (R1, R3). After that, it does exactly one of three things:

| Outcome | Action |
|---|---|
| `hasLayoutChanges` | Writes the fresh tree, read time and dispositions into the node's captured layer (R5); the node becomes unsaved |
| No changes, node persisted in the layout | Writes `capturedAt` to `nodes/<key>.yaml` (R6) |
| No changes, node not persisted | Updates captured data in memory only |

The command never writes to the node (FR-023).

```ts
type RereadResult =
  | { kind: 'complete'; outcome: RereadOutcomeDto; staged: boolean; capturedAtPersisted: boolean;
      nodeSnapshot?: NodeSnapshot | null }   // the whole persisted snapshot when capturedAtPersisted (S2)
  | { kind: 'failed'; reason: RereadFailure; message: string }
  | { kind: 'cancelled' };

type RereadFailure =
  | 'offline' | 'timeout' | 'readError'   // an incomplete read (missing bytes) is readError (S2)
  | 'cdiNotCached' | 'notEligible' | 'busy' | 'noLayout';
```

Guarantees:

- On `failed` or `cancelled`, `LayoutState`, the proxy tree, Pending Changes and the files are all unchanged (FR-008, SC-003).
- `busy` is returned while any configuration read is running (R2).
- `notEligible` is returned when the backend can check the condition itself: the node is a placeholder, unknown, or already has unsaved captured changes.

```ts
interface RereadOutcomeDto {
  nodeKey: string;
  valuesRead: number;
  cdiChanged: boolean;
  changes: GroupedChangeDto[];
  addedPaths: string[];
  removedPaths: string[];
  dispositions: { changeId: string; status: 'alreadyApplied' | 'conflict'; reason?: string }[];
  bowtieEffects: { eventIdHex: string; name?: string; kind: BowtieEffectKind }[];
  bowtieRemovals: string[];          // the frontend stages these as bowtie metadata delete deltas
  hasLayoutChanges: boolean;
}

interface GroupedChangeDto {
  path: string; space: number | null; offset: string | null;   // null when the path exists on one side only (S2)
  oldValue: string | null; newValue: string | null;
  group: 'unmanaged' | 'managedCompatible' | 'mismatch';
  hidden: boolean;
  owner?: OwnerDto;
  elementPath: string[];             // for configFocusStore navigation to the element card
}
```

### `cancel_config_reading` (existing)

Amended in S2 (D2): `invoke('cancel_config_reading', { readId: string })`. It cancels only the read with that id, whether a first read or a re-read; a cancel for an id that has not started yet is remembered once. `read_all_config_values` also takes `readId`. The frontend orchestrators create the id. It is checked between batches. Cancelling a queued re-read is frontend-only.

### `get_layout_mismatches`

```ts
invoke<LayoutCheckDto>('get_layout_mismatches')
```

Derived on demand (R10). Amended in S8 (D2, D3, D5): the result is a check, not a bare list. All three lists are empty when no layout is open.

```ts
interface LayoutCheckDto {
  mismatches: MismatchDto[];          // Channel- and facility-owned
  unchecked: UncheckedFacilityDto[];  // saved facilities whose expectations could not be built
  pinClashes: PinClashDto[];          // panel lamps whose pin another owner also selects (informational)
}

interface UncheckedFacilityDto {
  facilityId: string; name: string;
  nodeKeys: string[];                 // the nodes the facility's saved inputs name
  reason: 'recordInconsistent' | 'signalWiringMissing' | 'logicGroupMissing' | 'blockChannelMissing'
        | 'occupancyEventsMissing' | 'aspectEventsMissing' | 'linkAddressMissing' | 'nodeTreeMissing' | 'unsupportedScope';
  detail: string;
}

interface PinClashDto {
  facilityId: string; entryId: string; nodeKey: string; pin: number;
  owner:
    | { kind: 'mast'; mast: number; facilityId?: string; facilityName?: string }
    | { kind: 'samePanel'; row: number }
    | { kind: 'outsideRow'; row: number }
    | { kind: 'facility'; facilityId: string; facilityName: string };  // a Direct Lamp row another facility owns
}
```

```ts
interface MismatchDto {
  nodeKey: string;
  path: string; space: number; offset: string;
  elementPath: string[] | null;      // null for fieldMissing
  kind: 'valueBreaksRule' | 'fieldMissing';
  effectiveValue: string | null;
  rule: { kind: 'fixed'; value: string } | { kind: 'restricted'; allowed: string[] } | { kind: 'notIn'; denied: string[] };
  owner: OwnerDto;
  restoreValue: string | null;       // null means Restore is not offered
  resolutions: ('restore' | 'changeSetup' | 'leave')[];
}

type OwnerDto =
  | { kind: 'facility'; facilityId: string; name: string }
  | { kind: 'channel'; channelId: string; name: string; style: string };
```

### `get_facility_edit_seed`

```ts
invoke<FacilityEditSeed>('get_facility_edit_seed', { facilityId: string })
```

Added in S8. Read-only. What the facility editor opens on for a saved facility, over the effective view, so the editor shows what it shows today. The JSON is the compose request shape, so the frontend seeds without mapping. A missing layout, a missing facility or a missing record is rejected with an error string.

```ts
type FacilityEditSeed =
  | { kind: 'blockSignals'; line: BlockSignalsRequest; wiring: SignalWiring[] }
  | { kind: 'panel'; entries: {
      entryId: string; blockId: string; blockName: string;
      litWhen?: 'occupied' | 'clear';             // the entry's own override
      lamp?: { nodeKey: string; output: number }; // omitted when the row's Lamp Selection is unset or unreadable
    }[] };
```

### `get_managed_fields`

```ts
invoke<ManagedFieldSummaryDto>('get_managed_fields', { nodeKey: string })
```

Returns the node overview's "What Bowties manages on this node" list (FR-029): `{ owners: { owner: OwnerDto; fields: { path: string; label: string }[] }[] }`.

### Save and Discard (existing commands, extended behaviour)

- `save_layout_with_bus_writes` and `save_layout_directory` commit the captured layer into saved for every node (R5): snapshot config and offsets, `capturedAt` (the read time), `cdiRef`, and dispositions into `pending_changes`. Snapshots are built from LayoutState, captured over saved, not from separate proxy trees. The commands take no new argument.
- `discard_captured_changes`: **new**, `invoke<void>('discard_captured_changes')`, called from the `layoutEditParticipants` discard entry. It drops the captured tree, read time, `cdiRef` and dispositions of every saved node.
- `list_unsaved_captured_nodes`: **new**, `invoke<string[]>('list_unsaved_captured_nodes')`. It returns the node keys for which `has_unsaved_capture` is true. The `capturedChanges` dirty bucket rehydrates from it, and otherwise follows `RereadResult.staged`.

### `update_menu_state` (existing, extended)

New argument `can_reread_config: bool`, which drives Tools > "Re-read Configuration for Selected Node" (`menu-reread-config`).

## Events

### `node-reread-progress`

```ts
{ nodeId: string; elementsRead: number; totalElements: number; percentage: number }
```

Sent per batch while a re-read runs. This event is separate from `config-read-progress`, so the first-read acquisition listener does not react to it.

### `layout-state-changed`

Emitted by the backend after any write that changed the open layout state:
a layout opened, closed or replaced, or any `LayoutState` mutator ran
(`LayoutState::revision()` moved). Backend writers all go through
`AppState::layout_write`; its guard emits once on drop, after the lock is
released, and emits nothing when the write changed nothing.

```ts
interface LayoutStateChanged {
  /** App-wide monotonic counter, not a LayoutState revision. Apply latest-wins. */
  revision: number;
}
```

The event carries no layout data. The frontend refetches whatever views it
shows (for example `get_layout_mismatches`) and discards a response whose
triggering `revision` is older than the newest one seen.

### `menu-reread-config`

Sent from `on_menu_event` (`lib.rs`) and mapped in `menuListeners.ts` to the `rereadConfig` handler. The handler re-reads the selected node.

## Frontend API module

`app/src/lib/api/reread.ts` provides typed wrappers: `rereadNodeConfig`, `getLayoutMismatches`, `getManagedFields`, `discardCapturedChanges`, `listUnsavedCapturedNodes` and `listenRereadProgress`.
