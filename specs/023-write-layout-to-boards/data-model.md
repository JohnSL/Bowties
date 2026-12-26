# Data Model: Write Layout to Boards

**Date**: 2026-12-24 | **Research**: [research.md](research.md) | **IPC shapes**: [contracts/tauri-ipc.md](contracts/tauri-ipc.md)

Nothing here is saved to disk. No layout file format changes.

## Domain types (`bowties-core`)

### FieldDifference (`board_compare`)

| Field | Type | Notes |
|---|---|---|
| `path` | list of strings | Snapshot path form |
| `space`, `address` | u8, u32 | Unique within a board |
| `element_type`, `size` | leaf type, u32 | The definition that was compared, and that a write encodes with |
| `board_value` | string | Decoded from the bytes read |
| `layout_value` | string | See rule below; also the value to write |

**Layout value** (R2): the waiting Config Pending Change's planned value; otherwise the saved snapshot value whose path and address both match; otherwise none.

**Difference** (R4): the board does not already hold the layout value under the `field_codec` rule.

### BoardFields (`board_compare`)

Result of the pure comparison for one board: `differences` (ordered by space, then address) and a `not_comparable` count. A field is not comparable when it has no layout value, when the layout value does not fit the field, or when the board's bytes do not decode.

### BoardWriteResult (`sync/writer.rs`)

`written` count and `failures` (field and message). The two may add up to less than the board's number of differences, because a board is left at its first failure that is not a refusal (R8).

## Workflow types (`app/src-tauri/src/board_write`)

### BoardComparison

One per layout board: `Compared` (differences and count), `Skipped` (text) or `NotRead` (text). Only `Compared` boards with differences are written.

Reasons for skipping, first match wins: placeholder; no CDI; partly captured; offline; manufacturer, model or version unknown; manufacturer, model or version differs.

### LastComparison (held in `AppState`)

The layout's `instance_id` and the board comparisons. A new comparison replaces it and a write consumes it.

## Frontend state (`boardWriteStore`)

```text
closed ──▶ comparing ──▶ compared ──▶ writing ──▶ written
               ▲             │                       │
               └─────────────┴────compare again──────┘
```

- With unsaved changes, the command goes to `blocked` instead of `comparing`: a message and Close only. Nothing is sent to the backend.
- A cancelled or failed comparison goes to `failed`, with a message and Compare again.
- Closing is allowed in every phase except `comparing` and `writing`.
- `isOpen` is true in every phase except `closed`. `syncSessionOrchestrator` reads it and builds no automatic sync session while it is true.
- The overwrite button appears in `compared` when at least one board has differences.
