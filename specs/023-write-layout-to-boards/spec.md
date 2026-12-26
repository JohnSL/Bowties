# Feature Specification: Write Layout to Boards

**Feature Branch**: `023-write-layout-to-boards`
**Created**: 2026-12-24
**Status**: Implemented, experimental. Some bench checks were not run; see S3 in [slices.md](slices.md)
**Input**: User description: "Write Layout to Boards: a hidden command (shown only when an environment variable such as BOWTIES_ADVANCED=1 is set at launch) that compares every online board with the open layout's configuration (saved values plus pending edits), shows a per-board difference summary with checkboxes and an explicit overwrite confirmation, writes only the differing fields through the existing single configuration writer, reports written/failed/read-only per board, and offers 'Compare again' to verify. Boards are matched by node ID; offline, placeholder, partly captured, or CDI-mismatched boards are skipped and listed. Board values must never become layout changes. Two slices: compare and preview (read-only) first, then writing."

**Scope change (2026-12-24)**: reduced to an experimental tool for the maintainer's own testing. Where this differs from the input above, this document applies. What was cut is listed under [Possible future enhancements](#possible-future-enhancements).

## Context

A tester keeps several layout files that use the same physical boards and wants to switch the boards from one layout to another quickly. Today **Sync to Bus** writes only **Pending Changes**, so opening layout B while the boards hold layout A's configuration leaves nothing to send. **Re-read Configuration** goes the wrong way: followed by Save, it replaces layout B's values with layout A's.

**Governing rule**: for this command the open layout is authoritative, and the command never changes it. Values read from the boards are used only for comparison.

**Who it is for**: one tester who knows what the command does and can reset the boards. It is hidden unless advanced mode is turned on at launch. It must still never damage a layout file or put a value in the wrong field, because resetting a board fixes neither the layout nor a misleading test.

**Terms used here**

- **Layout value**: the value a field should have according to the open layout: the planned value of its waiting Pending Change if there is one, otherwise its saved value.
- **Difference**: a field whose value on the board is not its layout value.
- **Comparison**: the result of reading the boards and finding every difference.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Compare the boards with the open layout (Priority: P1)

The tester opens a layout, connects, and chooses Write Layout to Boards. Bowties reads each matching online board and shows how many fields differ from the layout, with the individual differences available to inspect. Boards that cannot be compared are listed with the reason. Nothing is written.

**Why this priority**: It answers "do these boards match this layout?" and is useful before writing exists. It covers the first two slices.

**Independent Test**: Capture a layout, change two fields on one board with another tool, then run the command. That board shows two differences with the correct values, every other board shows none, and neither the boards nor the layout changed.

**Acceptance Scenarios**:

1. **Given** boards that hold another layout's configuration, **When** the comparison finishes, **Then** each compared board is listed with its name and number of differences, and the open layout's name is shown.
2. **Given** a completed comparison, **When** the tester expands a board, **Then** each difference shows the field, the value on the board, and the layout value.
3. **Given** a waiting Pending Change for a field, **When** the comparison runs, **Then** the board is compared with the planned value.
4. **Given** every compared board matches, **When** the comparison finishes, **Then** Bowties says so.
5. **Given** a layout board that is offline, a placeholder, only partly captured, or on different firmware, **When** the comparison finishes, **Then** it is listed as skipped with a line saying why.
6. **Given** a board that stops responding while it is being read, **When** the comparison finishes, **Then** it is listed as not read, and the other boards' results are still shown.
7. **Given** a comparison in progress, **When** the tester cancels, **Then** reading stops.
8. **Given** a finished or cancelled comparison, **When** the tester closes the dialog, **Then** the layout, its Pending Changes, its unsaved-changes state and its files are unchanged.

---

### User Story 2 - Overwrite the boards with the layout (Priority: P1)

After reviewing the comparison, the tester presses a button that states what will happen, such as "Overwrite 3 boards". Bowties writes the fields that differ, reports the outcome for each board, and offers Compare again.

**Why this priority**: This is the purpose of the feature. It is the last slice because it depends on the comparison.

**Independent Test**: Program boards with layout A, open layout B, run the command and overwrite. After the boards restart, Compare again shows no differences.

**Acceptance Scenarios**:

1. **Given** three boards with differences, **When** the tester presses "Overwrite 3 boards", **Then** only their differing fields are written.
2. **Given** a comparison with differences, **When** the tester has not pressed the button, **Then** nothing has been written.
3. **Given** a write in progress, **When** the tester watches the dialog, **Then** it shows which board is being written and how far it has progressed.
4. **Given** a board refuses a field, **When** the run finishes, **Then** the failure is shown and the board's other fields were still attempted.
5. **Given** a board stops answering partway through, **When** a write to it fails, **Then** the rest of that board is left and the run goes on to the next board.
6. **Given** a field with a waiting Pending Change, **When** its planned value is written, **Then** the Pending Change is still waiting afterwards, and the next Sync to Bus finds it already applied and clears it.
7. **Given** a finished run, **When** the tester chooses Compare again, **Then** a fresh comparison replaces the earlier results, and overwriting again writes only what still differs.

---

### User Story 3 - Keep the command hidden (Priority: P2)

Users who have not turned on advanced mode never see the command.

**Independent Test**: Launch with and without the environment variable, and confirm that the menu item appears only when it is set.

**Acceptance Scenarios**:

1. **Given** the variable is not set, **When** Bowties starts, **Then** no visible entry point for the command exists.
2. **Given** `BOWTIES_ADVANCED=1` is set, **When** Bowties starts, **Then** the Tools menu contains Write Layout to Boards….
3. **Given** no layout is open or there is no connection, **When** the tester opens the Tools menu, **Then** the item is disabled.

### Edge Cases

- **Unsaved changes**: the command does not start, and asks the tester to save or discard them first.
- **Connection lost while writing**: each remaining board fails at its next write. Reconnecting and running the command again finishes the job.
- **Field with no saved value, or whose saved value belongs to a different address**: never written. The board shows how many fields could not be compared.
- **Fields that trigger an action or are declared read-only**: never written.
- **Values the board stores approximately** (for example decimals): not a difference when the board already holds the nearest value it can store.
- **Two boards of the same model**: matching uses node ID only.
- **Boards restarting after a write**: the Sync Panel does not open over the dialog.

## Requirements *(mandatory)*

### Functional Requirements

**Availability**

- **FR-001**: The command MUST be visible only when the environment variable `BOWTIES_ADVANCED` is `1` at launch, in development and release builds.
- **FR-002**: When visible, the command MUST appear in the Tools menu as "Write Layout to Boards…" and MUST be enabled only when a layout is open and Bowties is connected.
- **FR-003**: The command MUST NOT start while the layout has unsaved changes, or while another configuration read is running.

**Comparison**

- **FR-004**: The comparison MUST match boards to the layout by node ID only and MUST read current values from the boards.
- **FR-005**: The comparison MUST cover every writable field that has a layout value, including event IDs, names and descriptions, and MUST exclude read-only and action fields.
- **FR-006**: A saved value MUST be used only when it was saved for the same field at the same address. Otherwise the field MUST be counted as not comparable.
- **FR-007**: Two values MUST be treated as equal when writing the layout value would leave the board's stored value unchanged.
- **FR-008**: A layout board MUST be skipped when it is offline, is a placeholder, was only partly captured, or is not confirmed to have the same manufacturer, model and software version as in the layout.
- **FR-009**: A board that could not be read completely MUST be reported as not read and MUST NOT be overwritten.
- **FR-010**: Every layout board MUST be listed as compared, skipped or not read, with a reason when it was not compared.
- **FR-011**: The results MUST show the layout's name and, for each compared board, its differences (field, board value, layout value) and its number of fields that could not be compared.
- **FR-012**: The comparison MUST show progress and MUST be cancellable.

**Writing**

- **FR-013**: Writing MUST start only from a button that states the action and the number of boards. The dialog MUST state that the boards' current values will be lost.
- **FR-014**: Only the differences found by the comparison MUST be written, and only if the same layout is still open.
- **FR-015**: All writes MUST go through the existing configuration writer (ADR-0001).
- **FR-016**: A field that the board refuses MUST NOT stop the board's other fields. Any other write failure MUST end that board and move on to the next.
- **FR-017**: Each board that accepted a write MUST be told once, after its last write, that its update is complete.
- **FR-018**: Writing MUST show progress. The results MUST show, for each board, how many of its differences were written, how many failed, and the failure messages.
- **FR-019**: After a write, the dialog MUST offer Compare again. It MUST NOT run by itself, because boards may be restarting.

**Protecting the layout**

- **FR-020**: Neither comparing nor writing may change the open layout, its Pending Changes, its unsaved-changes state or its files.

### Key Entities

- **Board Comparison**: one layout board's result: compared, skipped or not read, with its differences or the reason.
- **Field Difference**: one field on one board: its label and location, the value on the board, and the layout value.
- **Board Write Result**: one board's written and failed counts, with failure messages.

None of these is saved.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: The tester can switch every eligible online board to the open layout with one command and one confirmation.
- **SC-002**: After an overwrite with no failures and a restart of the boards, Compare again reports zero differences.
- **SC-003**: Switching from layout A to B and back to A leaves every compared field holding layout A's value.
- **SC-004**: The layout's files are identical before and after both comparing and writing.
- **SC-005**: Without advanced mode, no visible part of Bowties reveals the command.

## Delivery Slices

1. **See which boards can be compared**: Story 3, without reading any configuration.
2. **See what differs**: Story 1. The dialog has no overwrite button.
3. **Overwrite the boards**: Story 2.

## Assumptions

- The tester uses the same physical boards for each layout, and each layout file holds a full capture of them.
- The tester can reset the boards, and re-running the command is the recovery method for an interrupted write.
- The tester does not close the layout, disconnect or exit while a run is active. Bowties does not prevent it.
- A board with the same manufacturer, model and software version as in the layout has the same field definitions. A CDI that changes without a new version number is not detected.
- The tester does not update a board's firmware while Bowties is connected, or reconnects afterwards.
- Advanced mode is a way to hide the command, not a security control.

## Dependencies

- The existing configuration writer and its rules (ADR-0001).
- Issue #32 (Pending Changes keep stale memory offsets after a CDI change) is not fixed by this feature. Boards with different firmware are skipped.

## Possible future enhancements

Cut from the experimental version. Review this list before offering the command to users.

| Enhancement | What the experimental version does |
|---|---|
| **Required before release:** keep signal and track circuit links working when a board's own link addresses have changed, for example after a factory reset | Does not compare the addresses the board sets itself (Signal LCC masts and Tower LCC+Q Tx circuits), so a board can show "Matches" when they differ from the layout. The linked Track Circuits get the layout's old copies, so a signal may never show approach (yellow). Avoid factory resets, or bring the layout up to date first. Suggested steps, not yet tested: re-read the boards, save, restore the linked fields, then Sync to Bus |
| Choose which boards to overwrite, with a checkbox for each | Overwrites every board that differs |
| Cancel a write, and report what was not attempted | Runs to the end; an unresponsive board is left at its first failure |
| Clear a Pending Change once its value is written, and save that to the layout | Leaves it waiting for the next Sync to Bus |
| Mark a field read-only when the board refuses the write | Reports a failure; the field differs again next time |
| Block Open, Close, Save, Sync to Bus, Disconnect and Exit during a run | Relies on the tester |
| Detect that the layout or its values changed between comparing and writing | Checks only that the same layout is open |
| Warn that boards may hold a mix of two configurations after an interrupted write | Shows counts and failures only |
| List online boards that are not in the layout | Omits them |
| Distinct, translatable skip and failure reasons | One line of text |
| Detect a CDI that changed without a new version number | Trusts the version |
| Notice that a board's firmware was updated while Bowties stayed connected | Uses the identity the board gave after connecting, until the next connection. After a firmware update, disconnect and reconnect before running the command |
| Keep a sync run that is already under way when the dialog opens from finishing over it | Holds back only automatic runs that have not started. The case needs a waiting Pending Change and opening the command within a second or two of boards being discovered |
| Show the text of mapped choices beside their numbers | Shows the stored value |
| Settle the ADR rules that this command departs from (ADR-0001, ADR-0015, ADR-0016) | Treated as an exception; listed in the [plan](plan.md#adr-exceptions) |
| Handle layouts saved by 0.4.2 or earlier, whose text may be cut off or garbled | Sends the saved text as it is |
| Compare boards whose CDI has action elements, which are always saved as partly captured | Skips them |
| Recognise live status fields on any board | Knows only the TCS LT-50, CS-105 and B-106 |

Not planned in any version so far: choosing individual fields, backing up the boards' previous values, moving values to a board with different firmware or node ID, verifying automatically after a write, writing when a layout opens, a visible setting for advanced mode, and end-user documentation.
