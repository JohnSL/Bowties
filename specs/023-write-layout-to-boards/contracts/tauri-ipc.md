# Tauri IPC Contract: Write Layout to Boards

Payloads use camelCase. `commands/board_write.rs` owns the boundary; the workflow lives in `app/src-tauri/src/board_write/`; the pure logic lives in `bowties-core`.

## `compare_layout_to_boards` (slices 1 and 2)

```ts
invoke<CompareResult>('compare_layout_to_boards', { runId: string })

type CompareResult =
  | { kind: 'complete'; boards: BoardDto[] }
  | { kind: 'cancelled' }
  | { kind: 'failed'; message: string };       // no layout, not connected, or another read is running

type BoardDto = { nodeKey: string } & (
  | { status: 'compared'; differences: FieldDifferenceDto[]; notComparableCount: number }
  | { status: 'skipped'; reason: string }
  | { status: 'notRead'; reason: string }
);

interface FieldDifferenceDto {
  path: string[];
  space: number;
  offset: string;                  // "0x00000010"
  elementType: LeafType;           // for display only
  boardValue: string;
  layoutValue: string;
}
```

Nothing is written to any board, `LayoutState` or the layout files, and no `layout-state-changed` or `node-tree-updated` event results.

The frontend checks for unsaved changes before calling, and supplies the layout and board names shown in the dialog. It resolves board names with `resolveNodeName`.

## `write_layout_to_boards` (slice 3)

```ts
invoke<WriteResult>('write_layout_to_boards', { runId: string })

type WriteResult =
  | { kind: 'finished'; boards: BoardWriteDto[] }
  | { kind: 'failed'; message: string };       // nothing was written

interface BoardWriteDto {
  nodeKey: string;
  total: number;                   // differences found by the comparison
  written: number;
  failures: { path: string[]; message: string }[];
  updateCompleteError?: string;
}
```

- Writes the differences of the last completed comparison, which it consumes.
- Fails without writing when there is no comparison to use, the layout is no longer the one compared, or a configuration read is running.
- Each board that accepted a write gets one Update Complete after its last write.
- `LayoutState`, Pending Changes and the layout files are not changed.

## `cancel_config_reading` (existing, unchanged)

`invoke('cancel_config_reading', { readId: runId })` cancels a comparison. Writes are not cancellable.

## Event: `board-write-progress`

```ts
type BoardWriteProgress = { runId: string; stage: 'reading' | 'writing' } & (
  | { kind: 'started'; nodeKeys: string[] }                              // the boards about to be read or written, in order
  | { kind: 'advanced'; nodeKey: string; done: number; total: number }   // fields within this board; 0 when it starts
  | { kind: 'finished'; nodeKey: string; succeeded: boolean }
);
```

`started` is sent once per stage, after skipped boards have been left out. A cancelled run sends no `finished` for the board it stopped on.

## Menu

- Event `menu-write-layout-to-boards`: sent by the Tools item, which exists only when `BOWTIES_ADVANCED=1`.
- `update_menu_state` gains `canWriteLayoutToBoards`, ignored when the item does not exist.
