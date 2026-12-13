# Re-Read Node Configuration — Proposal

Status: **proposed input for Speckit** (`/speckit.specify`). Captures the
2026-12-05 and 2026-12-06 brainstorm. Decisions marked *Decided* came from
the user. Items marked *Recommended* were proposed and agreed in principle;
the spec confirms the details. What is still open is under
[Decisions To Resolve](#decisions-to-resolve).

## Problem

Bowties captures a node's configuration into the layout and from then on works
from that snapshot. If someone changes the node with another program (JMRI,
a manufacturer tool), Bowties does not know. The aim was for Bowties to be
the configuration tool, but modelers move back and forth between tools, so
Bowties has to handle a node that changed without it.

A plain "fetch fresh values" is not enough. Many fields are **managed** by
Bowties: a facility configured them (**Claimed Resources** such as Signal LCC
masts, Logic conditionals, Track Circuits, Direct Lamp Control rows), or a
**Channel** claims the pin and its **Style Constraint Contract** fixes,
restricts or hides the field. An outside edit can leave a managed field
incompatible with how the layout is set up in Bowties, for example block
detection or an Automatic Block Signals facility that no longer works.

JMRI offers "refresh one field" and "Refresh All", but Refresh All shows no
sign that it is reading or that it finished. Bowties should not repeat that.

## Outcome

A modeler selects a node and re-reads its configuration. While it reads, the
sidebar shows progress for that node. When it finishes, Bowties says what
changed on the node. Changes to unmanaged fields, and changes to managed
fields that still satisfy their rules, are accepted. Changes that break what
Bowties expects show as **mismatches** on the node and on the affected
facility or channel, until the modeler restores Bowties' values or changes the
setup. Bowties never silently overwrites the node, and never silently gives up
what it manages.

## Scope Of The First Slice

| Dimension | First slice | Later |
|---|---|---|
| Granularity | Whole node | Segment-level refresh from the element card header; single field |
| Trigger | Explicit: Re-read on the node overview page; right-click menu on the sidebar row; Tools menu item for the selected node | Re-read all nodes; reconcile when opening a saved layout; "may have changed" hint when a node reboots |
| Node kinds | Online, discovered nodes | — (offline and placeholder nodes cannot be re-read; the action is disabled) |
| Result | Summary of changes; mismatches shown on the node overview and facility cards | — |
| Interruption | A partial read is an error (see below) | — |

## User Experience

### Sidebar: separate selecting from expanding (*Decided*)

Today the whole node row in the Config sidebar is one button. Any click
expands or collapses the node and also selects it. The proposal is to split
the click targets:

- **Chevron:** expands and collapses.
- **Row:** selects the node and expands it if it is collapsed. It never
  collapses the node.
- **Keyboard:** left and right arrows collapse and expand, as in other tree
  views. Double-click toggles.

### Node overview in the editor area (*Decided*)

Selecting a node row (with no segment selected) shows a node overview in the
editor area:

- identity: name, manufacturer, model, hardware and software versions, Node ID
- **when the configuration was last read**, and the result of that read
- a **Re-read Configuration** button (disabled while reading, and for offline
  or placeholder nodes), with Cancel while reading
- the result summary of the last re-read (below)
- any **mismatches** on this node, with their resolutions
  (see [Mismatches](#mismatches-on-managed-fields))
- **what Bowties manages on this node**, for example
  "Logic 1–6, Track Circuits 1–2, Lamp rows 3–8 (North Main ABS, Yard Panel)",
  so modelers know what not to change in other tools

The overview is also the natural home for future per-node actions (Identify,
Reboot, Factory Reset). Those are out of scope here.

### More ways in (*Decided*)

The same action is offered in several places, on purpose: more than one way
to do something makes it easier to find. All of them start the same re-read
and show the same progress and result.

- **Node overview:** the Re-read Configuration button (above).
- **Sidebar row:** a right-click menu item, "Re-read Configuration".
- **Menu bar:** a Tools menu item, **"Re-read Configuration for Selected
  Node"**, beside the existing "View CDI XML for Selected Node" and
  "Re-download CDI for Selected Node". It follows the same enabling rule as
  those items (enabled only when a node is selected), and is also disabled
  while that node is being read and for offline or placeholder nodes.

The action is named "Re-read Configuration" everywhere, not "Refresh",
because View already has **"Refresh Nodes"** (`menu-refresh`).

### Progress on the node button (*Decided*)

While a node is being read, the **second line of its sidebar button** (the
model and manufacturer text) is replaced by a progress bar. The node name
stays visible.

- When the read finishes, the second line briefly shows the result
  ("No changes", "3 changed", "1 mismatch") before the model text returns.
  While the node has a mismatch, the row keeps a marker.
- The row keeps the same height so the list does not jump.
- The same progress bar appears on every row being read, so a later
  re-read of all nodes can reuse it.

### Result summary

After a successful re-read, the overview shows, for example:

> Read 214 values · 3 changed on the node · 1 mismatch with *North Main ABS*
> · Bowtie *East Main Occupied* lost its consumer

Each changed field links to its element card. Each mismatch links to its
resolution. Bowtie effects are listed because they are what the modeler
usually cares about (see [Bowties](#bowties)).

## Reconciling The Re-Read

### The model: actual values versus expected values (*Recommended*)

- After a successful re-read, the layout's snapshot of the node holds **what
  is actually on the node**. Updating the snapshot makes the layout unsaved,
  so the new values go through Save like any other change.
- Separately, Bowties always knows **what it expects** for each managed
  field: the values a facility produces, or the rule a channel's Style
  Constraint Contract sets.
- A **mismatch** is a managed field whose actual value breaks what Bowties
  expects. It is **worked out on demand from those two inputs, never
  stored**, the same way Facility Status is (ADR-0004). There is no mismatch
  record to keep in step.

The rule behind this: **for managed fields the layout is authoritative and
the node can drift from it; for everything else the node is authoritative.**
The user documentation should state this rule.

### Three groups of changes

Each field whose value on the node differs from the previous snapshot goes
into one group:

| Group | Example | Behavior |
|---|---|---|
| **1. Unmanaged** | User name or description; debounce on an unbound input; an event ID only a bowtie uses | Accept; list in the summary |
| **2. Managed, still satisfies its rule** | A restricted field changed to another allowed value | Accept; list in the summary as a managed field |
| **3. Managed, breaks its rule** | A facility's Logic conditional edited; a claimed lamp row repurposed; a block-detection input changed to an output; an event ID a facility set up changed | **Mismatch** until resolved |

### Compatibility rules (*Recommended*)

Whether a managed field still satisfies its rule comes from existing
declarations, not a new rule system:

- **Channel fields:** the Style Constraint Contract is the test. A *fixed*
  field must equal its value. A *restricted* field must be in the allowed
  set. Fields the contract does not manage are group 1.
- **Hidden fields** (*Decided*). Hide constraints (`HideSection`,
  `HideDependent`) hide fields that do not apply given another setting, such
  as a section that is irrelevant for the selected daughterboard. They do not
  set a value.
  - A hidden field with **no value Bowties expects** is group 1: accept the
    change and list it in the summary as a hidden field that changed. If the
    other tool also changed the field that controls the hiding, that field is
    where any mismatch appears.
  - A hidden field that **does have a value Bowties expects** (a rule that
    both fixes and hides it) is checked like any managed field. On a
    mismatch, the field is **shown even though it is normally hidden**, with
    a marker that it differs from the value Bowties expects, so the modeler
    can see and resolve it. Once resolved, it is hidden again.
- **Facility fields:** start strict. Every value a facility produces counts
  as fixed. Relax individual fields only if modelers show a real need to
  adjust them in another tool.

### Mismatches on managed fields (*Recommended*)

A mismatch shows as a warning, worked out on demand, on:

- the **node overview** (and a marker on the sidebar row)
- the **facility card**, or the channel's row on the Railroad Tab, for
  example "Doesn't match the board"

It is **not a new Facility Status**. Facility Status stays structural
(Incomplete or Wired). The glossary deliberately keeps structural completeness
apart from bus-sync state.

The modeler resolves a mismatch in one of three ways:

- **Restore Bowties' values** (recommended default). This stages Pending
  Changes, which are written through the existing configuration writer
  (ADR-0001: one writer to the bus). Once the node holds the expected value,
  the mismatch disappears by itself.
- **Change the setup.** Open the facility to edit it; for a channel, unbind
  it. Bowties then expects something else, and the mismatch disappears if the
  node satisfies the new expectation.
- **Leave it for now.** The warning stays, including across sessions.

There is deliberately **no "accept the node's value" choice for facility
fields**. A facility produces its values from what the modeler set up, so
Bowties cannot turn an arbitrary node value back into a facility setting.
Unbinding a channel is the case where accepting has somewhere to go.

### Pending Changes and the Sync Panel

There are two different questions, and each stays with its current owner:

| Question | Where it is answered |
|---|---|
| Does the node match what a facility or channel expects? | Mismatch warnings on the node overview and facility card (this proposal) |
| Does a saved Pending Change still match the node? | The Sync Panel, as today; Pending Changes already have a `conflict` status |

Restore connects them: it creates Pending Changes, which go through the
existing path.

How a re-read affects the modeler's own work:

- **An unsaved edit on a field that changed on the node:** keep the edit and
  flag that the node now has a different value.
- **A saved Pending Change the node already matches:** treat it as applied,
  the way the Sync Panel handles a row that is "already on the board"
  (committed, counted, never dropped silently).
- **A saved Pending Change whose field the node changed to a third value:**
  a Pending Change `conflict`, reviewed in the Sync Panel.

### Bowties (*Recommended*)

Bowties are **not managed** (group 1). A Bowtie is the set of producers and
consumers that share one event ID, so the bowtie view follows the node. Event
IDs that a facility set up are already managed fields (group 3).

The re-read summary still reports the effect on bowties: a bowtie that gained
or lost a producer or consumer, appeared, or disappeared.

Bowtie setup is now an advanced path; most behavior is set up through
facilities. So bowties get the simplest handling that leaves **no orphaned
records in the layout file** (*Decided*):

- Bowtie names and tags are stored in the layout keyed by event ID
  (`LayoutFile.bowties`). Today, a stored entry whose event ID no node uses
  becomes an empty Planning bowtie card when the catalog is built.
- Reconciliation **removes a stored bowtie entry** when all of these hold:
  1. the re-read node used that event ID before the re-read,
  2. no node in the layout uses it afterward (including offline and
     placeholder nodes), and
  3. it was not created by a facility (`createdByFacility` is not set;
     facility event IDs are managed fields and go through the mismatch path).
- The removal is staged with the rest of the re-read's changes, so it is
  saved or discarded with them. The summary says so, for example "Bowtie name
  *East Main Occupied* removed: its event ID is no longer used."
- Planning bowties the modeler created on purpose are not affected, because
  the re-read node never used their event IDs.

Moving the name to the new event ID was rejected for now. It is only safe when
exactly one slot changed from one event ID to another, which needs matching
logic not worth building for an advanced path. The existing `AdoptEventId`
layout change already does the move, if it is wanted later.

### One owner for reconciliation

The comparison must not depend on what started the read. One backend owner
takes the previous snapshot, the fresh read and the expectations for managed
fields, and returns the grouped changes and bowtie effects. Mismatch warnings
are worked out from the same expectations and the current snapshot. Every
trigger calls this owner: this re-read, the later re-read of all nodes,
reconcile on layout open, and the reboot hint. This keeps the rules in one
place.

## Partial Reads Are Errors (*Decided*)

If a read does not complete (the node goes offline, a timeout, the modeler
cancels), the result is an **error**. What a partial read covered is
unpredictable, so none of it is reconciled:

- The layout snapshot for that node is unchanged.
- No changes are accepted and no mismatches change.
- The sidebar row and the overview show that the re-read failed (or was
  cancelled), with the reason and a Retry action.

## Decisions To Resolve

None open. The spec should still carry these out:

1. **Glossary entries** (*Decided*). Add **Managed field** (rather than
   "owned field"; matches the Style Constraint Contract's "manage" and the
   user-facing "Managed by Bowties"), **Mismatch** (rather than "conflict",
   which is already a Pending Change status), and **Re-read Configuration**
   (the action) to `product/glossary.md`.
2. **ADR.** Record the actual-versus-expected model (mismatches worked out
   on demand, never stored; the layout is authoritative for managed fields)
   in the relevant ADR.
3. **Check for fix-and-hide rules.** Confirm whether any current rule both
   fixes and hides a field. If none does, the "show the hidden field on a
   mismatch" behavior needs no work until one exists.

## Later Work (Out Of Scope For The First Slice)

- **Re-read all nodes**, using the per-node progress bars and a combined
  summary. Name it so it is not confused with View > Refresh Nodes.
- **Segment-level re-read** from the element card header, for large nodes.
- **Reconcile on layout open:** nodes read when a saved layout is opened are
  compared the same way.
- **"May have changed" hint:** after another tool writes and sends Update
  Complete, many nodes reboot and send Initialization Complete. Bowties can
  mark such a node "may have changed — re-read?". This is a hint only,
  because not every node reboots.
- **Relaxing facility fields** that modelers need to adjust in other tools,
  one field at a time, when there is evidence.

## Acceptance Evidence

- Re-reading a node that nobody changed reports "No changes" and leaves the
  layout saved.
- A change to an unmanaged field made in another tool is found, accepted,
  listed in the summary, and makes the layout unsaved.
- A change to a restricted channel field that stays in the allowed set is
  accepted and listed as a managed field.
- A change that breaks a managed field's rule shows a mismatch on the node
  overview, the sidebar row and the facility card or channel row. Facility
  Status does not change.
- Restore stages Pending Changes that the existing writer sends; after the
  write, the mismatch is gone without any separate clean-up.
- Editing the facility or unbinding the channel so Bowties expects the node's
  value clears the mismatch.
- A mismatch left unresolved is still shown after closing and reopening the
  layout.
- Changing an event ID used only by a bowtie is accepted, and the summary
  reports the bowtie effect.
- When that change leaves a named bowtie's event ID unused by any node, its
  stored entry is removed with the re-read's changes (no empty Planning card
  is left behind), and the summary says so. Discarding the changes keeps it.
- A Planning bowtie the modeler created, and a bowtie created by a facility,
  are never removed by a re-read.
- A read interrupted by disconnect, timeout or Cancel leaves the snapshot
  unchanged and shows a failed or cancelled state with Retry.
- The sidebar row shows a progress bar on its second line during the read,
  and a result afterward; row height does not change.
- A change to a hidden field with no value Bowties expects is accepted and
  listed in the summary; no mismatch is raised.
- Clicking a node row selects it and never collapses it; the chevron toggles.
- The overview button, the sidebar right-click item and the Tools menu item
  all start the same re-read with the same progress and result, and are
  disabled for offline and placeholder nodes.

## Source Material

- `product/glossary.md`: Facility, Facility Status, Claimed Resource,
  Channel, Style Constraint Contract, Bowtie, Pending Change
- ADR-0001 (one configuration writer; Sync Panel conflict review and
  "already on the board" handling)
- ADR-0004 (Facility Status is derived, never stored)
- ADR-0015 (backend owns layout state)
- `app/src-tauri/src/menu.rs` (Tools menu items for the selected node; View >
  Refresh Nodes)
- `app/src/lib/components/ConfigSidebar/NodeEntry.svelte` (current node row,
  including the first-read "not read" dot that calls `readNodeConfig`)
