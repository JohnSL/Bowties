# Bowties Mental Model

## Purpose

This document explains the Bowties product mental model: what the core event abstraction is, why the UI is organized around bowties and roles, and how the app hides Event IDs from users while managing them automatically.

This model is the user-experience foundation for the Bowties tab. Understanding it is required when adding features, designing new interactions, or writing UX-facing documentation.

---

## Core Abstraction

LCC devices communicate by producing and consuming Event IDs — 8-byte identifiers written into configuration slots on each node. In raw LCC tools, the user must track these IDs manually.

Bowties hides Event IDs entirely. The user never sees or types an Event ID. Instead:

| User sees | App handles invisibly |
|---|---|
| A named element: "Button 1 on East Panel" | Which producer event slot holds the ID |
| A named element: "Signal 4 on Tower Ctrl" | Which consumer event slot to write to |
| A named connection: "Yard to Signal 4" | What Event ID value is used |
| `+ Add producer` / `+ Add consumer` | Finding the first free event slot |
| Edit / Remove on a card | Reading the current slot value, writing new or clearing |

The only time an Event ID surfaces is as a small secondary detail in the element picker — not as something the user must understand or act on.

---

## Bowtie Card Model

A **bowtie** represents one logical connection: a shared Event ID linking one or more producers to one or more consumers.

Each bowtie card shows:

- **Name** — a user-given label for the connection (e.g., "Yard to Signal 4")
- **Producers** — elements that produce the shared Event ID (labeled with node name, element name, CDI breadcrumb)
- **Consumers** — elements that consume the shared Event ID (same label structure)
- **`+ Add producer` / `+ Add consumer`** — to extend the connection

The Event ID "belongs to the bowtie". When creating a new connection, the producer's existing Event ID becomes the bowtie's identity. When adding an element to an existing bowtie, the newcomer's slot is written with the bowtie's existing Event ID.

---

## Role Classification

Each element in a bowtie carries a role classification:

- **Producer** — the node/element that fires the event (e.g., a button press)
- **Consumer** — the node/element that responds to the event (e.g., a signal output)

Role classification is stored in the layout file's bowtie metadata. The backend stores them per bowtie per element via the `role_classification` field. In the UI, roles are displayed on cards and used when filtering the element picker.

---

## What Drives The Catalog

The bowtie catalog is built by the backend after:

1. CDI reads complete for all discovered nodes.
2. The Identify Events exchange completes.

The backend then emits a `cdi-read-complete` event with a rebuilt `BowtieCatalog`. The frontend `bowtieCatalogStore` receives this and publishes the new catalog.

**The catalog is not manually maintained.** It is always derived fresh from the current bus state after reads complete. This means the catalog reflects only the current bus config — it does not include offline changes that have not yet been synced.

---

## Pending Edits And The Editable Preview

The frontend builds an editable preview by merging:

- **Catalog** — the backend-derived bowtie list from the last `cdi-read-complete`
- **Pending node tree modifications** — modified event slot values in `nodeTreeStore` (tracked by the Rust tree's `modified_value` field)
- **Pending metadata edits** — name, tag, and role-classification changes in `bowtieMetadataStore`

This merged view (`EditableBowtiePreview`) is what the UI renders. Saved edits update both the node config on the bus and the layout file.

**Owner:** `bowties.svelte.ts` — `editableBowtiePreview` derived getter

---

## Creating A Connection

1. User clicks `+ New Connection`.
2. The `NewConnectionDialog` opens with producer picker and consumer picker.
3. User selects one element on each side and optionally names the connection.
4. The app:
   - Inspects the consumer element's event slots and finds the first free one.
   - Writes the producer's Event ID to that consumer slot on the physical node.
   - Records a bowtie-create edit in `bowtieMetadataStore`.
   - The dialog closes and a bowtie card appears.

**Key rule:** Creating a connection requires CDI reads to have completed for both nodes involved, so that free-slot detection works correctly.

---

## Adding To An Existing Bowtie

When the user adds a producer or consumer to an existing bowtie:

- The element picker filters to elements with at least one free event slot in the correct role.
- The new element's slot is written with the bowtie's **existing** Event ID.
- The bowtie card updates to show the new element.

---

## Empty State

Before any connections exist (either no CDI reads, or no event slots wired), the Bowties tab shows an empty-state message guiding the user to start with `+ New Connection`.

Once CDI reads complete and connections exist, the tab renders the full bowtie card list.

---

## Offline Mode

In offline mode (layout open, bus disconnected), the Bowties tab shows the bowtie data last captured in the layout file. The user can make metadata edits (rename, re-tag, role reclassification). Event slot writes require a live bus connection and are queued as offline changes for later sync.

---

## Relationship To The Configuration Tab

The Configuration tab shows raw CDI structure — nodes, segments, groups, individual fields. Every event slot in the Configuration tab shows a "Used in: [connection name]" cross-reference when that slot is part of a known bowtie. Clicking the cross-reference switches to the Bowties tab and highlights the relevant card.

---

## Automatic Block Signals

An Automatic Block Signals facility signals existing detected blocks on a
Signal LCC. The modeler adds it from the Railroad tab's **Add facility**
dialog, which requires a name, and builds it in a guided editor with four
steps: **Blocks**, **Aspects**, **Appearance** and **Wiring**. Nothing is
created until **Done** on Wiring; Cancel or close discards the editor's work.

- **Blocks.** Detected blocks in travel order, for one direction (the default)
  or both. With both, each block or joined set has one signal for each
  direction, each following the next signal in its own direction, and the step
  says the directions are not coordinated. A block can
  be joined to the one before it, so one signal protects both. The track
  diagram shows the blocks, joins, placeholder turnouts, the entrance and exit
  ends, each signal at its position, and live occupancy (unavailable when there
  is no reading).
- **Aspects.** The three-indication policy (Stop, Approach, Clear) and the
  rules each signal follows, from the backend preview.
- **Appearance.** One always-lit head per signal. One signal type applies to the
  whole facility: two- or three-LED searchlight, color light, position light or
  color position light. The type can be changed on a saved facility.
- **Wiring.** For each signal, the Signal LCC it runs on and a pin for each lamp,
  picked one at a time or by header (H1 to H4).
  Pins used by Bowties for something else cannot be chosen; pins used
  outside Bowties can be released by name. A check (no writes) reports
  choices needing attention, per signal and for the facility.

Choices outside this release (APB, more aspects, approach
lighting, blinking and other disabled settings, Plants at the ends) are shown but disabled.
A Review step is deferred.

**Done** stages the facility, one `signal-indication` channel per signal and
the configuration edits as drafts, all or nothing. Saving records the
configuration as Pending Changes tagged with the facility; a connected Save
or the Sync Panel writes them to each board through the one writer. The
facility card shows "Waiting" with per-board lines until every row is
written. Writes are not yet read back to verify them.

A facility can span boards: Logic is planned per board (ADR-0020) and may
move another facility's Logic group to make room. **Edit** reopens the
editor with every step filled from the saved record and keeps signal
identities. **Remove** asks for confirmation, naming the slots it resets on
each board, then resets only the claimed slots and removes the facility and
its signal channels; the shared blocks and detectors stay.

On the Railroad tab, the facility card draws the same track diagram,
read-only, with live occupancy. Each signal is drawn as its signal type with
the lamps expected for its aspect lit and the aspect named beside it; the
Channels panel names the same aspects. A signal or block with no state reads
as unavailable and gives its reason on hover or keyboard focus. An aspect is
the one the Signal LCC has selected, not proof that lamps are lit.

## Live State

On connect, Bowties asks the boards for the state of each block, lamp and
signal whose events it knows from configuration it already holds, and keeps it
current from event reports. It only asks, and sends nothing that could change
the layout. Where there is no state, every screen says why (ADR-0021).

Automatic Block Signals is additive: Block Indicator facilities, lamps,
blocks and detectors are unchanged.

The editor uses contained dialog layout: on roomy windows the stepper,
track context and footer stay put while the step's panes scroll; on narrow
or short windows one inner workspace scrolls, and cards stack without
horizontal overflow.
---

## Sources

- `app/src/lib/stores/bowties.svelte.ts`
- `app/src/lib/stores/bowtieMetadata.svelte.ts`
- `app/src/lib/stores/connectionRequest.svelte.ts`
- `docs/design/design-bowtieMvp.md` (original design — offline mode, pending-edits, and cross-ref are extensions beyond MVP)
