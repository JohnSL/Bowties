# Layout module owns all companion-dir file structure

## Context

ADR-0001 → ADR-0004 reshaped the **save data flow** so the backend is the sole owner of layout file *content*: deltas in, persisted `LayoutFile` out. The backend command surface (`commands/layout_capture.rs`, `commands/sync_panel.rs`, `commands/cdi.rs`) became the only path that mutates layout files.

That fixed *who decides what to write*. It did not fix *who knows the on-disk shape*. Before S2d, knowledge of the companion-directory layout — that node snapshots live under `<base>.layout.d/nodes/<UPPER_HEX>.yaml`, that offline edits live in `offline-changes.yaml`, that bowtie metadata lives in `bowties.yaml`, that CDI XML lives under `cdi/` — was duplicated across three command modules. Each call site independently constructed `derive_companion_dir_path(...).join("nodes").join(...)` and called the low-level `write_yaml_file` directly:

- `commands/sync_panel.rs` re-derived companion paths in 3 places to persist `offline-changes.yaml` and per-node snapshot baselines.
- `commands/cdi.rs` re-derived companion paths in 2 places to merge snapshot values into freshly-built node trees and to persist snapshot updates after live writes.
- `commands/layout_capture.rs` re-derived companion paths to load single snapshots and to resolve CDI XML during offline catalog rebuild.

This duplication was load-bearing for the next slice (S2e). The Dropbox/OneDrive sharing-violation failure reported by a user is rooted in the directory-rename step at the end of `save_directory_atomic`. The intended fix is a write-ahead journal with in-place file writes (no `.staging` directory rename). For that journal to be reliable, **every** file write into a layout must flow through it. With path/format knowledge duplicated in three command modules, any single bypass — including the partial-update writes that already exist — would silently break recovery.

## Decision

**The `layout/` module is the sole owner of the companion-directory file structure.** It exposes an intent-shaped public API in `layout/mod.rs`:

- `save_capture(base_file, &LayoutDirectoryWriteData)` — full layout save.
- `read_capture(base_file) -> LayoutDirectoryReadData` — full layout read.
- `read_node_snapshot(base_file, canonical_node_id) -> NodeSnapshot` — single-node read.
- `update_offline_changes(base_file, &[OfflineChange])` — partial update of `offline-changes.yaml`.
- `update_node_snapshots(base_file, &[NodeSnapshot])` — partial update of one or more node snapshot files; other snapshots untouched.
- `resolve_cdi_xml_for_snapshot(base_file, snapshot, app_data_dir) -> String` — CDI lookup (global cache first, layout `cdi/` second).

All path derivation (`derive_companion_dir_path`, `derive_node_file_path`, `derive_companion_dir_name`), filename constants (`BOWTIES_FILE`, `OFFLINE_CHANGES_FILE`, `EVENT_NAMES_FILE`, `NODES_DIR`), low-level YAML I/O (`write_yaml_file`, `read_yaml_file`), and the directory-swap primitive (`save_directory_atomic`) are `pub(crate)` and visible only inside `layout/`. The single-file `load_file`/`save_file` helpers (used by `commands/bowties.rs` for stand-alone `.bowties.yaml` documents — a different format that does not use a companion directory) remain `pub`. The global app-data CDI cache path (`cdi_cache_path`) also remains `pub` because it is not part of the per-layout structure.

The partial-update APIs go through the same write code path as the full save. Today that path is "write_yaml_file → temp + flush + rename". After S2e it will be "write_yaml_file → journaled in-place write". Either way, **every** mutation of a layout file flows through one place.

## Considered options

- **Leave path derivation public and add a code-review rule.** Rejected: this is the status-quo that produced the bug. Code review does not survive multi-session AI development or contributor turnover, and the next sharing-violation regression would not be detectable from a diff that "looks reasonable".

- **Move only `update_offline_changes` and `update_node_snapshots` to the layout module but leave path helpers public.** Rejected: the journal in S2e still has bypass paths, which defeats the point. The cost of also making the path helpers `pub(crate)` is zero — no caller outside `layout/` has a legitimate reason to know the on-disk layout.

- **Expose the partial-update APIs as new backend commands directly.** Rejected: this confuses *IPC boundary* with *file-structure ownership*. The frontend never asks for partial updates — it asks for "save my edits" or "apply this sync result". The backend command modules decide *when* to update; the layout module decides *how*.

## Consequences

**Positive**
- S2e's journal can be introduced as a single change inside `layout/mod.rs` (and the existing internals it routes through) and instantly covers every persistence path, including the partial-update writes done during sync apply and live-write snapshot baseline updates.
- New backend commands that need to read or write layout data have one obvious entry point and cannot accidentally introduce a divergent path.
- The `layout/` module is now a deep module by the Ousterhout definition: a small public surface (six intent-shaped functions) hides a large amount of implementation (YAML serialization, atomic directory swap, CDI cache fallback, schema-version validation, companion-directory naming for both legacy and current suffix conventions).
- Test coverage: the partial-update APIs share the round-trip property "read what was written, regardless of which API wrote it" with the full save — encoded in `layout::tests` so any future refactor preserves it.

**Negative**
- Callers that need both a snapshot read and a CDI resolution against the same companion directory pay a tiny duplicated `derive_companion_dir_path` call (currently a string-format on the file stem). Negligible.
- `LayoutManifest::new` still takes a `companion_dir: String` parameter, but `save_capture` overrides it from the base-file name. The command surface now passes an empty string. A future cleanup may remove the parameter entirely, but doing so was out of scope for S2d's no-behavior-change refactor.

## Status

Accepted (2026-05-23) — slice S2d.

## 2026-06-20 extension: Folder-identity model (breaking change)

The layout storage model changed from "base file + companion directory" to
"the layout IS a folder." The `derive_companion_dir_path` / `derive_companion_dir_name`
functions are removed. The layout's identity is now its directory path.

**On-disk structure** (inside the layout folder):
- `manifest.yaml` — layout manifest (was previously the `.layout` base file outside the companion dir)
- `bowties.yaml` — bowtie metadata
- `offline-changes.yaml` — offline edit queue
- `event-names.yaml` — event name cache
- `nodes/` — per-node snapshot YAML files
- `cdi/` — CDI XML files
- `.save-in-progress` — journal marker (ADR-0006, unchanged)
- `.restore/` — journal recovery directory (ADR-0006, unchanged)

**Key changes:**
- `LayoutManifest` no longer has a `companion_dir` field (schema v4).
- `known-layouts.json` and `recent-layout.json` store folder paths.
- IPC commands (`save_layout_directory`, `open_layout_directory`) accept folder paths.
- Frontend pickers use directory dialogs, not file dialogs.

**Breaking:** Existing `.layout` files and `.layout.d/` companion directories are
not supported. Users must recreate layouts. No migration path is provided.

## 2026-06-27 extension: facilities.yaml joins the intent-shaped API

### Context

Spec 018 adds a new layout file `facilities.yaml` (per-layout, sibling of
`channels.yaml` and `bowties.yaml`) carrying facility CRUD state and slot
bindings. The same single-owner principle applies: no other module knows
this file exists, and no other write path may touch it.

### Decision

The `layout/` module's intent-shaped public API grows two functions:

- `read_facilities(folder) -> FacilitiesDocument` — full read of
  `facilities.yaml`. Treats a missing file as "no facilities" (the default
  for any layout created before Spec 018 lands on disk).
- `update_facilities(folder, &FacilitiesDocument)` — full write of
  `facilities.yaml` through the existing journaled writer. Partial-update
  semantics are not required: facility persistence is small (tens of
  entries) and the save workflow already replaces the whole document
  after applying deltas.

`FacilitiesDocument`, `Facility`, `FacilitySlot`, and the
`schemaVersion: "1.0"` marker live in `bowties-core/src/layout/facilities.rs`,
which is `pub(crate)` to keep file-structure knowledge inside the layout
module. The path constant (`FACILITIES_FILE`) and the YAML serde shape
are not exported. Callers see only the two intent-shaped functions above,
mirroring the existing pattern for channels and bowtie metadata.

The save workflow (`save_layout_directory`) calls `update_facilities`
after applying facility deltas; the load workflow calls `read_facilities`
during layout open and routes the result through the `facilitiesStore`
draft-layer baseline (ADR-0012).

### Consequences

- Adding `facilities.yaml` does not introduce a new write code path —
  it flows through the same journaled writer as every other layout file.
- A future facility schema change (e.g., adding a `notes` field) is a
  single change inside `layout/facilities.rs` plus a `schemaVersion`
  bump, with no command-layer churn.
- The "no migration" stance (Spec 018 FR-009, pre-1.0 single-user
  context) is honoured by treating a missing `facilities.yaml` as "zero
  facilities" rather than as an error.

## 2026-06-28 extension: stateful `LayoutState` sibling (ADR-0015)

### Context

The intent-shaped file functions above (`save_capture`, `read_capture`,
`read_node_snapshot`, `update_offline_changes`, `update_node_snapshots`,
`update_channels`, `update_facilities`, `resolve_cdi_xml_for_snapshot`) own *file*
structure. They do not own *in-memory* structure. The R1/R2 silent-save regressions
(see [ADR-0015](0015-backend-layout-state-single-owner.md)) traced to scattered
in-memory caches across `LiveNodeProxy`, `node_registry.saved_trees`, and
`AppState.offline_bowtie_data`, none of which had the complete picture.

### Decision

The `layout/` module's public surface grows a stateful sibling type, `LayoutState`,
living in `bowties-core/src/layout/state.rs`. It owns the single in-memory
projection of one open layout in three layers (`saved` mirrors disk, `captured`
carries fresh-from-bus data not yet persisted, `drafts` mirrors frontend-side
edits awaiting save). The file-IO functions remain unchanged; `LayoutState` is
built by `LayoutState::from_loaded` consuming the same `LayoutDirectoryReadData`
shape `read_capture` returns, and `LayoutState::save()` (to be filled in as the
save flow continues to absorb channel/facility CRUD) will go through the same
journaled writer.

The `layout/` module is now a deep module in two senses: it hides the on-disk
structure (the original ADR commitment), and it hides the in-memory three-layer
projection (the ADR-0015 commitment). Both are visible to the rest of the backend
only through intent-shaped functions and the `LayoutState` query / mutation
surface. See ADR-0015 for the full surface, invariants, and rationale.

## 2026-11-22 extension: layout version policy

A layout folder carries three version markers: `manifest.yaml`
`schemaVersion` (`LAYOUT_SCHEMA_VERSION` in `layout/manifest.rs`) and the
per-document `schemaVersion` in `facilities.yaml` and `channels.yaml`.
Only the manifest is checked when a layout opens.

Rules:
- **Bump on any change that an older Bowties would mishandle,** including
  new fields. Serde ignores unknown fields, so an older build would open a
  newer layout, drop the new data, and lose it on its next save. Bump the
  manifest version and the affected document's version together.
- **Accept older, reject newer.** `validate()` accepts any manifest
  version from the oldest supported one up to the current one, and
  rejects a newer one with a message that the layout was made by a newer
  Bowties. Versions 1 to 4 required an exact match; Spec 020 E1 moves to
  this policy with version 5, accepting 4 and 5. Shipped builds that
  require an exact match already refuse version 5.
- **No migration code** while Bowties is pre-1.0 unless a slice needs
  one. An older document must still deserialize with serde defaults.
- Tests cover a newer version rejected and the oldest supported version
  opening.

## 2026-11-25 extension: manifest version 6

Spec 021 S1 adds the optional `panel` record to facilities and the
`SetPanelRecord` delta. Under the version policy above, `LAYOUT_SCHEMA_VERSION`
becomes 6 and the facilities document `schemaVersion` becomes "3.0". Versions
4 to 6 open; 7 is refused with the "newer Bowties" message. Older facilities
files ("1.0", "2.0") still deserialize; the reader checks only the manifest.
Guarded by `bowties-core/tests/panel_layout_roundtrip.rs` and the manifest
unit tests.

## 2026-12-26 extension: manifest version 7

Spec 024 S2 saves a facility's signal type (`settings.signalType`) and adds the
channel style `three-lamp-signal`. An older Bowties would ignore the type, read a
three-lamp signal as a two-LED one and could write that to a board. So
`LAYOUT_SCHEMA_VERSION` becomes 7, the facilities document becomes "4.0" and the
channels document becomes "3.0". Versions 4 to 7 open; 8 is refused.

Each signal record also saves `run`, whether it follows the block list or runs
against it (Spec 024 S7, under the same version 7). A missing `run` reads as with
the list.

A missing `signalType` reads as `searchlightTwoLed`, so an older layout opens
unchanged and with nothing to save. An edit now stamps the current version on a
channels document that already has an older one; before, only a document with no
version was stamped. A no-op edit still stamps nothing. Guarded by the manifest
and channels unit tests and `bowties-core/tests/block_signals_layout_roundtrip.rs`.

## 2026-12-26 extension: Save As is a folder copy

Save As used to run an ordinary save into an empty folder. A save writes
only what the app holds in memory and builds on what is already in the
target folder, so the new layout lost data.

Save As now copies the whole layout folder and continues in the copy:

- `layout/copy.rs` owns the copy, so knowledge of the folder's contents
  stays in this module. Every file is copied, including ones Bowties does
  not know about, except the root `.git` folder and the journal files
  (`.save-in-progress`, `.restore/`). An interrupted save on the source is
  rolled back first (ADR-0006).
- `manifest.yaml` `layoutId` is rewritten to the new folder name.
- The target must be new or empty and must not overlap the source.
- The app switches to the copy, then saves the unsaved edits into it. The
  original stays as last saved. If that save fails, the copy stays open.
- Save As never writes to the boards, even when connected. Unsaved
  configuration edits become Pending Changes in the copy.

Rejected: rebuilding the folder from in-memory state, because every new
companion file would have to be remembered there too.
