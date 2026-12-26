# Research: Write Layout to Boards

**Date**: 2026-12-24 | **Plan**: [plan.md](plan.md) | **Spec**: [spec.md](spec.md)

Findings come from reading the current code on branch `023-write-layout-to-boards`. No bus trace or bench run was made.

Revised on 2026-12-24 for the reduced, experimental scope. The cuts are listed in the spec under "Possible future enhancements".

## R1. Comparison reads into a buffer and never touches `LayoutState`

**Decision**: The comparison reuses the read stage (`build_read_plan`, `read_config_stage`), which returns a `ReadBuffer` and writes no layout state. It then compares the buffer with the layout values in a new pure function. It takes only the read lock on `layout_state`. It never calls `install_read_tree`, `install_reread`, `record_captured`, `download_cdi` or `get_cdi_xml`.

**Rationale**: Those five put board data into the captured layer, which either marks the layout unsaved or is folded in by the next Save (FR-020, ADR-0012, ADR-0015). `download_cdi` and `get_cdi_xml` look harmless, but both record the CDI in the captured layer.

**Alternatives considered**: Running a re-read and discarding the result. Rejected: it changes the revision, emits `node-tree-updated`, and may stamp `capturedAt` in the layout files.

## R2. Layout values come from the saved snapshot plus waiting Pending Changes

**Decision**: For each writable field, the layout value is:

1. the `plannedValue` of the waiting Config Pending Change at the same node, space and address, otherwise
2. the saved snapshot entry whose **path and address both** match the field, otherwise
3. none: the field is counted as "could not be compared".

A value that does not convert to the field's type, or an integer that does not fit its size, is also "could not be compared".

**Rationale**: `config_tree` and `effective_config_tree` prefer the captured layer, so they can hold board values. The saved snapshot cannot.

Requiring path and address to agree matters because of commit `2ec0ad2`, which fixed fields after floats and actions being misaddressed. A layout captured before that fix can hold, under the right path, a value read from the wrong address. `merge_snapshot_path_values` matches by path first and would accept it. Writing it would put another field's bytes into this one.

The same rule covers same-named sibling fields. The snapshot keeps only the last of them (`insert_config_leaf` overwrites), so the others fail the address check instead of receiving the wrong value.

**Alternatives considered**: Match by path only (accepts misread values). Match by address only (accepts a value decoded as a different field).

## R3. Establishing that the field definitions match

**Decision**: A board's field definitions match the layout's when its manufacturer, model and software version are the same as those saved with the layout. No CDI is downloaded.

- The board side comes from `PeerSessionHandle::query_snip`. The session keeps the reply until Bowties disconnects, so the check normally uses the identity collected after connecting.
- The layout side is the saved snapshot's manufacturer, model and `cdiRef.version`.
- If any of the three differs, the board is skipped as `definitionsDiffer`.
- If either side has no manufacturer, model or version, or no CDI is available for the layout's node, it is skipped as `definitionsUnknown`.
- If the board does not answer the identity request, it is reported as not read.
- The CDI for both comparing and writing comes from the existing `resolve_cdi_xml`.

**Rationale**: A CDI is not known to change without a new version number (confirmed by the product owner, 2026-12-24). Bowties already depends on this: its CDI cache is keyed by manufacturer, model and version. A stricter rule here would cost a download per board to guard against a case that is not expected.

**Accepted limits**:

- Firmware under development whose CDI changes without a version change is not detected.
- Firmware updated while Bowties stays connected is not detected. `PeerCommand::PeerReinitialised` would clear the saved reply, but nothing in production sends it, so a restarted board keeps its old identity until the next connection. Accepted by the product owner on 2026-12-24 for the experimental version, and listed in the spec under "Possible future enhancements".
- A board unplugged after it was identified still passes the identity check. It is reported as not read when its configuration is read (slice 2).

**Alternatives considered**:

- Download each board's CDI and compare it with the layout's copy. Detects the case above, but slows every first comparison.
- Download only when the versions differ, to allow a board whose CDI did not change. Not needed: capturing the board again and saving the layout has the same result.

## R4. When two values are equal

**Decision**: Add one rule to `bowties_core::field_codec`: the board already holds the layout value when its decoded value equals the layout value, **or** equals the layout value after an encode and decode at the field's size.

**Rationale**: `field_codec` owns bytes-to-value conversion (ADR-0018). The rule handles decimals stored approximately, text cut to fit, and bytes after a string's terminator. The first half matters for a string that fills its field with no terminator: the encoder always reserves a terminator, so writing the same text back would drop its last character.

**Note**: The backlog item "Float values may show a false conflict in the Sync Panel and on re-read" needs the same rule. This feature adds the helper; moving `classify_sync_row` to it stays with that item.

## R5. Which fields are compared

**Decision**: Every leaf with a stored value (integer, string, event ID, float), except those that are read-only. Read-only means any of:

- the leaf or any enclosing group is read-only in the CDI,
- the board profile declares it read-only (new profiles cover the live status fields of the TCS LT-50, CS-105 and B-106; see F1 in the [plan](plan.md#findings)),
- the board refused a write to it from Save or Sync to Bus in this session (the in-memory mark the writer already sets).

Action, blob and unknown elements are never read or written. Two CDI entries at the same space and address are one field, so it is written once.

**Rationale**: FR-005. Group-level read-only hints exist only on groups in the tree, so the walk must carry them down to the leaves.

## R6. Writing: a new entry point inside the one writer

**Decision**: Add `write_board_fields` to `bowties_core::sync::writer`. It takes one board's node key, its field differences and a progress callback, and returns the written count and failures. The shared conversion and write step takes a resolved field (node, space, address, type, size, value) instead of a `PendingChange`. Save and the Sync Panel find the type and size in the CDI. This command uses the ones it compared with, so a field cannot be compared one way and written another (S3 review, 2026-12-24).

**Rationale**: ADR-0001 allows no second writer, and this command must not create Pending Changes (FR-020).

**Alternatives considered**: Building temporary `PendingChange` values and calling `write_recorded_changes`. Rejected: no progress, no way to leave an unresponsive board, and it returns row and tree updates that this command must not apply.

## R7. A write changes nothing in the layout

**Decision**: The command applies none of the writer's layout effects. Pending Changes, the saved snapshot, the in-memory tree and the files stay as they were. Update Complete is still sent, once per board that accepted a write. It is part of `apply_write_effects` today, so that step is extracted and shared.

**Rationale**: The layout already holds the values that were written, so there is nothing to record. A Pending Change whose value is now on the board is classified as `AlreadyApplied` by the next Sync to Bus, which clears it and moves the saved value through the existing path. This also makes "the layout is never changed" one simple rule for both halves of the command.

**Accepted consequence**: a field that a board refuses is not remembered, so it shows as a difference again.

## R8. When a write fails

**Decision**: A permanent refusal (`PeerError::Rejected` with a permanent error code) is recorded and the board's next field is tried. Any other failure, including a temporary refusal, is recorded and ends that board; the run goes on to the next one. Writes cannot be cancelled.

**Rationale**: FR-016. An unresponsive board costs one 3 s timeout instead of one per field. A lost connection needs no handling of its own: each remaining board fails at its first write.

**How it is told apart**: `MemoryPort::write_memory` returns a typed failure: read-only, refused or other. `lcc-rs` says what an error code means. This replaces a search for "1083" in the error text (F4 in the [plan](plan.md#findings)).

A field that cannot be sent at all, because the board is gone or the value does not convert, is not a refusal, so it ends the board.

## R9. Keeping other work out while it runs

**Decision**: Compare and write each hold the existing `ConfigReadGuard` for their whole run, so they cannot overlap each other, a first read or a re-read. The run id doubles as the cancel id for a comparison. No automatic sync session is built while the dialog is open.

**Rationale**: The guard is already there. The sync session case happens in normal use, because boards restart after Update Complete and are rediscovered. Keeping only the panel closed is not enough: building the session can clear Pending Changes and rewrite layout files. The dialog is modal; other menu commands are left to the tester.

## R10. The backend keeps the comparison

**Decision**: The backend holds the last completed comparison. The write command uses it, after checking that `LayoutState::instance_id` is unchanged.

**Rationale**: Only differences that were shown can be written (FR-014), and the frontend never sends configuration data (ADR-0002).

## R11. Unsaved changes

**Decision**: The frontend checks `effectiveNodeStore.isDirty`, the only complete signal (ADR-0011), and asks the tester to save or discard.

**To check on the bench**: a new board whose configuration was read, but which is not saved in the layout, counts as unsaved.

## R12. Which boards are listed

**Decision**: Every node in the layout. A node is online when it is registered and has a peer session on the current connection, which is the check the writer already makes before each write.

A board that was seen and then unplugged still has a session. It is reported as not read rather than offline.

## R13. Hiding the command

**Decision**: `lib.rs` reads `BOWTIES_ADVANCED` once in `setup` and passes a boolean to `build_app_menu`. The Tools item is created only when the value is exactly `1`. Its handle is an `Option`, and `update_menu_state` skips it when absent.

**Rationale**: FR-001 and SC-005. When the item does not exist there is no event, shortcut or frontend state to hide. The IPC commands remain registered: the spec says that this is not a security control.

## R14. Protocol behaviour

**Decision**: No new kind of message. Reads, writes, the identity request and Update Complete all use existing operations, so ADR-0019 needs no new JMRI citation.

**Changed on 2026-12-24 (S3 review)**: `lcc-rs` misread the result of a write that a board answers later. That is fixed in its own commit and recorded in ADR-0018. `lcc-rs` also classifies refusals now.
