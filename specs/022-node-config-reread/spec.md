# Feature Specification: Re-Read Node Configuration

**Feature Branch**: `022-node-config-reread`
**Created**: 2026-12-06
**Status**: Draft
**Input**: User description: "based on proposal.md" — see [proposal.md](proposal.md) (2026-12-05/06 brainstorm; all decisions resolved).

## Context

Bowties captures a node's configuration into the layout and from then on works from that snapshot. Modelers also change nodes with other tools (JMRI, manufacturer tools), and Bowties does not notice. Many fields are **managed** by Bowties — produced by a **Facility** (its **Claimed Resources**) or fixed, restricted or hidden by a **Channel**'s **Style Constraint Contract** — so an outside edit can silently break block detection or a signaling facility.

This feature lets a modeler re-read one node's configuration, see what changed, accept what is harmless, and see **mismatches** where a managed field no longer satisfies what Bowties expects. Bowties never silently overwrites the node and never silently gives up what it manages.

**Governing rule**: for managed fields the layout is authoritative and the node can drift from it; for every other field the node is authoritative.

## Clarifications

### Session 2026-12-06

- Q: Can a modeler re-read several nodes at the same time? → A: No. One re-read runs at a time, and Re-read is disabled for every other node while it runs. *(Revised 2026-12-19: the earlier answer queued later requests with "Waiting…" on their rows; the queue was dropped as low value. Re-reading all nodes is later work.)*
- Q: Is the last-read time and result saved in the layout, and do failed reads update it? → A: Only the last successful read is saved, using the node file's existing `capturedAt` / `captureStatus` fields (no new file, no migration). The full re-read summary and failed or cancelled results are session-only and never mark the layout unsaved.
- Q: When a re-read finds no changes, how is the new last-read time saved? → A: It is metadata, not configuration: `capturedAt` is written to that node's file immediately and the layout stays saved. After a re-read with changes it is saved with those changes on Save (Discard restores the previous time).
- Q: What happens when the node's CDI changed (e.g. firmware upgrade) since the snapshot? → A: Do not block. Read with the node's current CDI, compare by CDI path, and move the snapshot to the new `cdiRef` and offsets. Report added and removed fields and that the CDI changed; a managed field that no longer exists is a mismatch. Saved Pending Changes for that node become conflicts for Sync Panel review instead of being matched. Path-based write addressing and CDI migration are a separate issue.
- Q: What happens when a re-read and a configuration write involve the same node? → A: Disable rather than wait. Re-read is disabled for a node while it is being written. Sync Panel Apply and Restore are disabled while any re-read is running, with a tooltip saying why. The writer is unchanged.
- Q: Should re-read be allowed while the layout has unsaved edits for the node? → A: No. Re-read is disabled for a node with unsaved edits (including unsaved changes from an earlier re-read) until they are saved or discarded. Saved Pending Changes not yet written to the node do not block re-read.
- Q: Is a managed field a mismatch while a Pending Change is waiting to write the expected value? → A: No. Mismatches compare expectations with the effective values (snapshot plus Pending Changes, as `LayoutState::effective_config_tree` provides); a field whose Pending Change carries the expected value is an ordinary Pending Change, not a mismatch.
- Q: What resolutions does a mismatch offer when the managed field no longer exists on the node (CDI change)? → A: No Restore; explain that the node's firmware no longer has the field. Offer only changing the setup (edit the facility or unbind the channel) or leaving it unresolved.
- Q: What counts as "unsaved edits" that disable re-read for a node? → A: Any unsaved change that touches this node — its field edits, unsaved re-read changes, and unsaved Pending Changes staged by facility or channel edits. Saved Pending Changes (including offline changes) and unsaved edits that do not touch the node do not block.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Re-read a node and see what changed (Priority: P1)

A modeler changed a node with another tool. They select the node in Bowties, choose Re-read Configuration, watch progress on the node's sidebar row, and get a summary of what changed. Changes to unmanaged fields are accepted into the layout as unsaved changes.

**Why this priority**: Without it, Bowties works from stale values whenever another tool is used. This is the core capability; everything else builds on it.

**Independent Test**: Change an unmanaged field (e.g. a user description) on a node outside Bowties, re-read the node, and confirm the summary lists the change, the layout snapshot shows the new value, and the layout is marked unsaved.

**Acceptance Scenarios**:

1. **Given** an online node nobody changed, **When** the modeler re-reads it, **Then** the summary reports "No changes" and the layout stays saved.
2. **Given** an online node whose unmanaged field was changed in another tool, **When** the modeler re-reads it, **Then** the change is accepted, listed in the summary with a link to its element card, and the layout becomes unsaved.
3. **Given** a node being re-read, **When** the read is in progress, **Then** the second line of the node's sidebar row shows a progress bar, the node name stays visible, and the row height does not change.
4. **Given** a re-read just finished, **When** the result is known, **Then** the row's second line briefly shows the result ("No changes", "3 changed", "1 mismatch") before the model text returns.
5. **Given** the modeler discards unsaved changes after a re-read, **When** the discard completes, **Then** the layout returns to its previous saved snapshot.

---

### User Story 2 - Partial reads never corrupt the layout (Priority: P1)

If the read does not complete — the node goes offline, a timeout occurs, or the modeler cancels — nothing from the partial read is applied.

**Why this priority**: A partial read covers an unpredictable subset of fields; reconciling it would mix stale and fresh values. Data integrity is a precondition for shipping Story 1.

**Independent Test**: Start a re-read and cancel it (or disconnect the node) mid-read; confirm the snapshot is unchanged. A cancel shows nothing further; a failure shows its reason; in both cases Re-read is enabled again.

**Acceptance Scenarios**:

1. **Given** a re-read in progress, **When** the modeler presses Cancel, **Then** the layout snapshot for that node is unchanged, no mismatches change, and the overview and sidebar row return to their state before the read, with no "cancelled" message, and Re-read is enabled again.
2. **Given** a re-read in progress, **When** the node goes offline or the read times out, **Then** the snapshot is unchanged and the overview and row show the failure with its reason, and Re-read is enabled again.
3. **Given** a failed or cancelled re-read, **When** the modeler presses Re-read Configuration, **Then** a fresh full re-read starts. There is no separate Retry action.

---

### User Story 3 - Mismatches on managed fields (Priority: P1)

When an outside change breaks what a facility or channel requires, Bowties shows a mismatch on the node overview, on the node's sidebar row, and on the affected facility card or channel row, and offers resolutions.

**Why this priority**: This is what distinguishes Bowties from a plain "refresh": it protects the layout's facilities from silent breakage.

**Independent Test**: Change a field claimed by a facility (e.g. a Logic conditional) in another tool, re-read, and confirm the mismatch appears in all three places while Facility Status is unchanged; then Restore and confirm the mismatch clears after the write.

**Acceptance Scenarios**:

1. **Given** a managed field changed on the node to a value that breaks its rule, **When** the re-read completes, **Then** a mismatch is shown on the node overview, a marker on the sidebar row, and a warning on the facility card or channel row (e.g. "Doesn't match the board"); Facility Status does not change.
2. **Given** a restricted channel field changed to another value in its allowed set, **When** the re-read completes, **Then** the change is accepted and listed in the summary as a managed field, with no mismatch.
3. **Given** a mismatch, **When** the modeler chooses Restore Bowties' values, **Then** Pending Changes are staged (the mismatch then shows as a Pending Change, not a mismatch) and written by the existing configuration writer; once the node holds the expected value nothing remains, without any separate clean-up.
4. **Given** a mismatch on a channel field, **When** the modeler unbinds the channel (or edits a facility) so Bowties now expects the node's value, **Then** the mismatch disappears.
5. **Given** an unresolved mismatch, **When** the modeler closes and reopens the layout, **Then** the mismatch is still shown.
6. **Given** a mismatch on a facility field, **When** the modeler views resolutions, **Then** there is no "accept the node's value" choice for that field.

---

### User Story 4 - Node overview (Priority: P2)

Selecting a node row shows a node overview in the editor area with identity, last-read time and result, the Re-read Configuration button, the last result summary, mismatches, and what Bowties manages on that node. The overview button is the only entry point *(revised 2026-12-19: the right-click and Tools entry points moved to Out Of Scope)*.

**Why this priority**: Gives the action a discoverable home and tells modelers what not to change in other tools. Story 1 can be demonstrated without it; this story completes the UX.

**Independent Test**: Select an online node, confirm the overview content, then start a re-read from the overview button; confirm it is disabled, with a reason, for offline and placeholder nodes.

**Acceptance Scenarios**:

1. **Given** a node row is selected with no segment selected, **When** the editor area renders, **Then** it shows the node overview: name, manufacturer, model, hardware and software versions, Node ID; when the configuration was last read and its result; the Re-read Configuration button; the last result summary; mismatches with resolutions; and a list of what Bowties manages on this node, naming the owning facilities or channels.
2. **Given** an offline or placeholder node, any node already being read, a node being written, or a node with unsaved edits, **When** the modeler views the overview, **Then** Re-read Configuration is disabled with a tooltip saying why.

---

### User Story 5 - Sidebar selection separated from expansion (Priority: P2)

Clicking a node row selects it (and expands it if collapsed) but never collapses it. The chevron toggles expansion. Left/right arrows collapse/expand; double-click toggles.

**Why this priority**: Needed so selecting a node to see its overview does not hide its segments. Small and independent.

**Independent Test**: Click an expanded node row and confirm it stays expanded and is selected; click the chevron and confirm it collapses.

**Acceptance Scenarios**:

1. **Given** an expanded node row, **When** the modeler clicks the row, **Then** the node is selected and stays expanded.
2. **Given** a collapsed node row, **When** the modeler clicks the row, **Then** the node is selected and expanded.
3. **Given** any node row, **When** the modeler clicks the chevron, **Then** expansion toggles.
4. **Given** a focused node row, **When** the modeler presses Left or Right arrow, **Then** the node collapses or expands; double-click toggles.

---

### User Story 6 - Bowtie effects and orphan clean-up (Priority: P3)

The re-read summary reports bowties that gained or lost a producer or consumer, appeared, or disappeared. A stored bowtie name whose event ID is no longer used by any node because of this re-read is removed along with the re-read's other changes.

**Why this priority**: Bowtie setup is an advanced path; most behavior comes from facilities. Still needed so the layout file is not left with orphaned bowtie entries.

**Independent Test**: Change an event ID used only by a named bowtie on the re-read node so no node uses the old ID; re-read and confirm the summary reports the effect and the removal, Save persists it, and Discard restores it.

**Acceptance Scenarios**:

1. **Given** an event ID used only by a bowtie changed on the node, **When** the re-read completes, **Then** the change is accepted (unmanaged) and the summary reports the bowtie effect.
2. **Given** the re-read node used a named bowtie's event ID before, no node in the layout (including offline and placeholder nodes) uses it afterward, and the bowtie was not created by a facility, **When** the re-read completes, **Then** the stored bowtie entry is removed with the re-read's changes, no empty Planning card remains, and the summary says so.
3. **Given** that removal is pending, **When** the modeler discards changes, **Then** the bowtie entry is kept.
4. **Given** a Planning bowtie the modeler created, or a bowtie created by a facility, **When** any re-read completes, **Then** it is never removed by the re-read.

---

### Edge Cases

- **Node has unsaved edits** (field edits, unsaved changes from an earlier re-read, or unsaved Pending Changes staged by a facility or channel edit): re-read is disabled for that node until the modeler saves or discards; the tooltip says why. Saved Pending Changes not yet written to the node do not block re-read.
- **Saved Pending Change the node already matches**: treated as applied, the same way the Sync Panel handles "already on the board" (committed and counted, never dropped silently).
- **Saved Pending Change whose field the node changed to a third value**: becomes a Pending Change conflict, reviewed in the Sync Panel.
- **Hidden field with no expected value changes**: accepted and listed in the summary as a hidden field that changed; no mismatch. If the controlling field also changed, any mismatch appears on that controlling field.
- **Hidden field that also has an expected value (fix-and-hide)**: checked like any managed field; on a mismatch it is shown despite being normally hidden, with a marker, and hidden again once resolved. (See Assumptions: no current rule is known to do this.)
- **Facility edit or channel binding staged but not yet applied**: the Pending Changes carry the expected values, so no mismatch is shown; the fields appear only as Pending Changes in the Sync Panel. If a re-read then finds a third value under such a Pending Change, it becomes a Pending Change conflict (FR-026), not a mismatch.
- **Event ID set up by a facility changed on the node**: a managed field (group 3) — goes through the mismatch path, never the bowtie clean-up path.
- **Node's CDI changed since the snapshot (firmware upgrade)**: re-read proceeds with the current CDI and compares by path (FR-036, FR-037); the node's saved Pending Changes become conflicts (FR-026a). A field whose path stayed the same but whose meaning changed may be misclassified; this is safe because re-read never writes to the node.
- **Node disconnects between finishing the read and reconciliation**: the read is complete, so reconciliation proceeds; the node's online state affects only subsequent actions.
- **Re-read requested while another re-read runs** (same node or another): not possible — Re-read is disabled for every node while any re-read runs, with the tooltip "Another node is being read" on the other nodes.
- **Re-read requested while the node is being written** (Sync Panel Apply or Restore): not possible — Re-read is disabled until the write finishes. Conversely, Apply and Restore are disabled while any re-read runs.

## Requirements *(mandatory)*

### Functional Requirements

**Triggering and progress**

- **FR-001**: Users MUST be able to re-read the complete configuration of one online, discovered node on demand.
- **FR-002**: The re-read MUST be offered from the node overview's Re-read Configuration button. *(Revised 2026-12-19: the right-click and Tools entry points are out of scope.)*
- **FR-003**: The action MUST be named "Re-read Configuration" everywhere (not "Refresh", to avoid confusion with View > Refresh Nodes).
- **FR-004**: Re-read MUST be disabled, with a tooltip giving the reason, for offline nodes, placeholder nodes, every node while any re-read is running, a node whose configuration is currently being written, and a node with unsaved edits in the layout (see FR-024).
- **FR-004a**: While any re-read is running, Sync Panel Apply and Restore Bowties' values MUST be disabled, with a tooltip stating that a configuration re-read is in progress. Reads and writes to the same node MUST never overlap; the configuration writer itself is unchanged.
- **FR-005**: While a node is read, its sidebar row MUST replace the second line with a progress bar, keep the node name visible, and keep the same row height.
- **FR-005a**: Re-reads MUST run one at a time (FR-004 disables the others). There is no queue.
- **FR-006**: After a read, the row's second line MUST briefly show the result before reverting; while the node has a mismatch, the row MUST keep a mismatch marker.
- **FR-007**: Users MUST be able to cancel a re-read in progress from the node overview.

**Partial reads**

- **FR-008**: A re-read that does not complete (cancel, timeout, node offline, other read error) MUST leave the node's layout snapshot unchanged: no changes are accepted and no mismatches change.
- **FR-009**: A failed re-read MUST be shown on the sidebar row and the overview with its reason. A cancelled re-read MUST show no message: the row and overview return to their state before the read. In both cases Re-read Configuration is enabled again and serves as the retry; there is no separate Retry action. *(Revised 2026-12-19.)*

**Reconciliation**

- **FR-010**: After a complete read, the layout's snapshot of the node MUST hold the values actually on the node, and the layout MUST become unsaved whenever any configuration value differs; if nothing differs, the layout MUST stay saved (the read-time metadata update in FR-028b does not count as a change).
- **FR-011**: Each changed field MUST be classified as (1) unmanaged, (2) managed and still satisfying its rule, or (3) managed and breaking its rule. Groups 1 and 2 are accepted and listed; group 3 is a mismatch.
- **FR-012**: Whether a channel field satisfies its rule MUST be determined by the channel's Style Constraint Contract: a fixed field must equal its value; a restricted field must be in the allowed set; fields the contract does not manage are unmanaged.
- **FR-013**: Every value a facility produces MUST be treated as fixed.
- **FR-014**: A hidden field with no expected value MUST be treated as unmanaged and listed as a hidden field that changed. A hidden field with an expected value MUST be checked like any managed field and, while mismatched, shown with a mismatch marker.
- **FR-015**: Classification MUST depend only on the previous snapshot, the fresh read, and the expectations for managed fields — never on which entry point started the read — so later triggers (re-read all, reconcile on open, reboot hint) produce identical results.
- **FR-016**: Mismatches MUST be derived on demand from current expectations and the node's effective values (the snapshot with Pending Changes applied), never stored as separate records. A managed field whose Pending Change carries the expected value MUST NOT be a mismatch. They MUST therefore persist across closing and reopening the layout and clear automatically when either input changes so the rule is satisfied.

**Mismatches and resolution**

- **FR-017**: A mismatch MUST be shown on the node overview, as a marker on the node's sidebar row, and on the affected facility card or channel row.
- **FR-018**: A mismatch MUST NOT change Facility Status.
- **FR-019**: Users MUST be able to resolve a mismatch by Restore Bowties' values, which stages Pending Changes written through the existing configuration writer. Restore MUST NOT be offered for a mismatch on a field that no longer exists on the node (FR-037); that mismatch MUST explain that the node's firmware no longer has the field and offer only FR-020 and FR-021.
- **FR-020**: Users MUST be able to resolve a mismatch by changing the setup (editing the facility, or unbinding the channel).
- **FR-021**: Users MUST be able to leave a mismatch unresolved; the warning remains.
- **FR-022**: There MUST NOT be an "accept the node's value" resolution for facility fields.
- **FR-023**: Bowties MUST NOT write to the node as a result of a re-read unless the user chooses Restore.

**Interaction with the modeler's own work**

- **FR-024**: Re-read MUST be disabled for a node while any unsaved change in the layout touches that node — field edits on its element cards, unsaved changes from an earlier re-read, or unsaved Pending Changes staged for it by facility or channel edits — until the modeler saves or discards them. Unsaved changes that do not touch the node MUST NOT block it; the disabled entry points MUST explain why. Saved Pending Changes not yet written to the node, including offline changes, MUST NOT block re-read (FR-025 to FR-026a apply).
- **FR-025**: A saved Pending Change whose field (by field identity, not by memory address) the node already matches MUST be treated as applied, consistent with existing "already on the board" handling.
- **FR-026**: A saved Pending Change whose field the node changed to a different value MUST become a Pending Change conflict reviewed in the Sync Panel.
- **FR-026a**: When the node's CDI changed since the snapshot, its saved Pending Changes MUST NOT be matched against the fresh read; each MUST become a Pending Change conflict with the reason that the node's firmware/CDI changed.

**CDI changes**

- **FR-036**: A re-read MUST NOT be blocked because the node's CDI (cache key or fingerprint) differs from the snapshot's `cdiRef`. It MUST read with the node's current CDI, compare old and new values by CDI path, and on success replace the snapshot's `cdiRef` and memory offsets with those of the current CDI.
- **FR-037**: With a changed CDI, fields only in the new CDI MUST be listed as added (unmanaged), fields only in the old snapshot MUST be listed as removed, and a managed field that no longer exists MUST be a mismatch ("field no longer on the node"). The summary MUST state that the node's firmware/CDI changed.

**Summary**

- **FR-027**: After a successful re-read, the node overview MUST show a summary: fields changed (or that nothing changed), mismatches (with the affected facility or channel), and bowtie effects. Each changed field MUST link to its element card; each mismatch MUST link to its resolution.
- **FR-028**: The node overview MUST show when the configuration was last read and the result of that read.
- **FR-028a**: The time of the last *successful* read MUST be recorded in the node file's existing `capturedAt` / `captureStatus` fields; no new layout file or schema migration is introduced. The full re-read summary and failed or cancelled results MUST be kept only for the current session and MUST NOT mark the layout unsaved; after reopening, the overview shows the saved `capturedAt` time without a summary. *(Revised 2026-12-20: a re-read's list of changes is also cleared by Save and by Discard, since those changes are then no longer unsaved; mismatches are derived separately and stay while they hold.)*
- **FR-028b**: After a successful re-read with no changes, Bowties MUST write the new `capturedAt` to that node's file immediately, without writing any other layout file and without marking the layout unsaved (FR-024 guarantees the node has no unsaved edits). After a re-read with changes, the new `capturedAt` MUST be saved with those changes on Save, and Discard MUST restore the previous value.

**Node overview and sidebar**

- **FR-029**: Selecting a node row with no segment selected MUST show the node overview with identity (name, manufacturer, model, hardware and software versions, Node ID) and a list of what Bowties manages on that node, naming the owning facilities and channels.
- **FR-030**: Clicking a node row MUST select it and expand it if collapsed, and MUST NOT collapse it. The chevron MUST toggle expansion. Left/Right arrows MUST collapse/expand; double-click MUST toggle.

**Bowties**

- **FR-031**: Bowties MUST be treated as unmanaged; event IDs set up by a facility remain managed fields.
- **FR-032**: The summary MUST report bowties that gained or lost a producer or consumer, appeared, or disappeared.
- **FR-033**: A stored bowtie entry MUST be removed when all hold: the re-read node used its event ID before the re-read; no node in the layout (including offline and placeholder nodes) uses it afterward; and it was not created by a facility. The removal MUST be staged with the re-read's other changes (saved or discarded together) and reported in the summary.
- **FR-034**: Planning bowties whose event IDs the re-read node never used MUST NOT be affected.

**Documentation**

- **FR-035**: The glossary MUST define **Managed field**, **Mismatch**, and **Re-read Configuration**; the actual-versus-expected model MUST be recorded in the relevant ADR; user documentation MUST state the governing rule (layout authoritative for managed fields, node authoritative otherwise).

### Key Entities

- **Node snapshot**: The layout's record of the values on a node (`nodes/<key>.yaml`), with `capturedAt` / `captureStatus` recording when the snapshot was last read successfully. Updated only by a complete read.
- **Managed field**: A configuration field whose value Bowties expects, because a facility produced it or a channel's Style Constraint Contract fixes or restricts it.
- **Expectation**: For a managed field, the required value (fixed) or allowed set (restricted), and its owner (facility or channel). Derived from the current layout setup.
- **Mismatch**: A managed field whose effective value (snapshot plus Pending Changes) breaks its expectation. Derived, never stored.
- **Re-read result**: The outcome of one re-read: complete (with grouped changes and bowtie effects), failed (with reason), or cancelled.
- **Grouped change**: One field that differs from the previous snapshot, with its old and new values and its group (unmanaged, managed-compatible, mismatch).
- **Bowtie effect**: A bowtie that gained or lost a producer or consumer, appeared, disappeared, or whose stored entry is removed.
- **Pending Change**: Existing concept; Restore creates them; re-read may mark them applied or conflicting.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of test cases, a re-read of an unchanged node reports "No changes" and leaves the layout saved.
- **SC-002**: In 100% of test cases, every field changed in another tool is reported in the summary and classified into exactly one of the three groups.
- **SC-003**: In 100% of interrupted reads (cancel, timeout, disconnect), the node's snapshot is byte-for-byte unchanged afterward.
- **SC-004**: Every mismatch is visible in all three places (node overview, sidebar row, facility card or channel row) and is still visible after reopening the layout.
- **SC-005**: After Restore and a successful write, the mismatch disappears with no further user action.
- **SC-006**: A modeler can start a re-read in one interaction after selecting the node.
- **SC-007**: Progress is visible on the sidebar row within 1 second of starting a re-read, and the list does not shift position during or after it.
- **SC-008**: No re-read leaves an empty Planning bowtie card for an event ID the re-read made unused, and no re-read removes a modeler-created Planning bowtie or a facility-created bowtie.

## Assumptions

- Only online, discovered nodes with a known CDI can be re-read; offline and placeholder nodes cannot.
- The read covers the whole node; segment-level and single-field re-reads are later work.
- The existing configuration writer and Sync Panel conflict handling are reused unchanged in behavior; this feature only creates or classifies Pending Changes.
- Facility fields start strict (all fixed). Relaxing individual facility fields is later work driven by evidence.
- **Fix-and-hide rules**: a preliminary check found that current Style Constraint Contract and daughterboard rules use hide effects (`HideSection`, `HideDependent`) separately from value rules, and no rule was found that both fixes and hides one field. Planning should confirm this; if confirmed, the "show hidden field on mismatch" behavior needs no implementation until such a rule exists, but the classification must still not raise mismatches for hidden fields without an expected value.
- Moving a bowtie name to a new event ID is out of scope; the existing adopt-event-ID layout change covers it if wanted later.
- The overview is the future home for Identify, Reboot and Factory Reset; those are out of scope.

## Out Of Scope

- Re-read all nodes (combined summary; must not be named like View > Refresh Nodes). A likely shape is to share the new-layout read dialog, with its Cancel.
- Re-read from the sidebar row's right-click menu or the Tools menu, and a queue of re-read requests (removed 2026-12-19; probably arrive with re-read all).
- Segment-level re-read from the element card header; single-field re-read.
- Reconcile on layout open.
- "May have changed" hint after a node reboots.
- Relaxing individual facility fields.
- Path-based addressing for Pending Changes and offline changes, write-time address resolution from the current CDI, and a CDI migration flow (tracked in issue #32; it affects layouts even without re-read).

## Dependencies

- Glossary concepts: Facility, Facility Status, Claimed Resource, Channel, Style Constraint Contract, Bowtie, Pending Change (`product/glossary.md`).
- ADR-0001 (one configuration writer; Sync Panel conflict review and "already on the board"), ADR-0004 (derived status, never stored), ADR-0015 (backend owns layout state).
