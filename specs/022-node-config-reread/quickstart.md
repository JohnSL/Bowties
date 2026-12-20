# Quickstart: Manual Acceptance for Re-Read Node Configuration

Bench setup:

- A connected layout with at least two online nodes:
  - a node with a facility that claims resources, ideally a Signal LCC with an ABS facility or a Panel,
  - a node with a channel bound to a style that restricts a field, such as a BOD detector input.
- JMRI (or the manufacturer's tool) on the same bus, for making "outside" changes.
- Save the layout before you start.

1. **Selection (US5).** Click an expanded node row: it stays expanded and is selected. Click the chevron: it collapses. Press Right and Left arrows, and double-click.
2. **Overview (US4).** Select the node with no segment selected. Check that the overview shows its identity, last read time, Re-read Configuration, and what Bowties manages.
3. **No changes (US1-1).** Re-read the unchanged node.
   - The row shows a progress bar, then "No changes".
   - The layout stays saved.
   - `nodes/<key>.yaml` has a new `capturedAt`, and no other file changed.
4. **Unmanaged change (US1-2).** In JMRI, change a user description. Re-read.
   - The summary lists the change with a link to its element card.
   - The layout is unsaved.
   - Discard: the old value and the old `capturedAt` come back.
   - Repeat the change and the re-read, then Save: the file holds the new value.
5. **Cancel and failure (US2).**
   - Start a re-read and press Cancel: the row shows "cancelled" with Retry, and `nodes/<key>.yaml` is byte-for-byte unchanged.
   - Unplug the node mid-read: the row shows the failure reason and Retry.
6. **Queue (FR-005a).** Re-read node A, then node B at once. B shows "Waiting…". Cancel B while it waits. Re-read B again after A finishes.
7. **Restricted change (US3-2).** In JMRI, set a restricted channel field to another allowed value. Re-read: the change is listed as a managed field, with no mismatch.
8. **Mismatch (US3-1, US3-5).** In JMRI, change a field the facility produces, such as a Logic conditional or an ABS mast's appearance Lamp Selection. Re-read. (A Panel lamp's pin is the node's: changing it is an ordinary change, not a mismatch. If the new pin clashes with another owner, the Panel card warns.)
   - The mismatch shows on the overview, as a row marker, and on the facility card or channel row.
   - Facility Status is unchanged.
   - Save, close and reopen: the mismatch is still shown.
9. **Restore (US3-3, SC-005).** Choose Restore Bowties' values.
   - The mismatch becomes a Pending Change.
   - Save writes it, and nothing remains afterwards.
10. **Change setup (US3-4).** Make a channel-field mismatch, then unbind the channel. The mismatch disappears.
11. **Gating (FR-004, FR-004a, FR-024).**
    - Edit a field on the node: all three entry points are disabled, and the tooltip names the unsaved edits.
    - While a re-read runs, Sync Panel Apply is disabled with a tooltip.
12. **Pending Changes (FR-025, FR-026).** Do this offline, with a saved Pending Change.
    - Make the same change in JMRI, connect, and re-read: the change counts as applied.
    - Repeat with a third value: the Sync Panel shows a conflict.
13. **Bowtie orphan (US6).** Change an event ID that only a named bowtie on this node uses. Re-read.
    - The summary reports the effect and the removal.
    - Discard keeps the name. Save removes it, and no empty Planning card remains.
14. **CDI change (FR-036, FR-037).** If a firmware change is available, upgrade it, Re-download CDI, and re-read.
    - The summary says the CDI changed and lists the added and removed fields.
    - Saved Pending Changes for the node become conflicts.
