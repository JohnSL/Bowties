# Channel schema: role + style + ownership, with style-owned constraints

## Context

Spec 015 introduced the **Information Channel** as a typed, named representation of a single piece of layout-meaningful information, persisted in `channels.yaml`. Its schema was minimal: `{ id, name, channelType, hardwareRef }`, with `channelType` a flat string enum (`block-occupancy` only) and `hardwareRef` a single shape `{ nodeKey, connector, input }` describing one BOD-style pin.

Spec 018 introduces **Facilities** — named instances of behavior templates with slots that bind by role — and adds a second channel kind (consumer channels backed by Direct Lamp Control rows). That forces three orthogonal questions onto the channel schema:

1. **State-vocabulary contract.** A facility slot must bind by *what the channel does* (state vocabulary: `unknown`/`occupied`/`clear`, or `unknown`/`lit`/`unlit`), not by *how the hardware realises it*. The same slot must accept a future style that realises the same state contract (e.g., a future LED driven from a different subsystem also satisfying a `lamp-indicator` slot). Today's `channelType` collapses both into a single string.
2. **Hardware-shape realisation.** Producer and consumer event-leaf mapping, claimed-pin shape, and managed CDI-field constraints live with the hardware, not with the state vocabulary. `single-led-direct-lamp` claims a `lampRow`, not a `connectorInput`; `bod-block-detector-input` claims an `input`, not a `lampRow`. The single-shape `hardwareRef` field cannot describe both.
3. **Lifecycle authority.** Hardware-owned channels (BOD inputs from a selected daughter board) are created and destroyed by hardware-config choices; user-owned channels (lamp-indicator channels) are created and destroyed by explicit user action on a facility slot. The schema must carry this distinction so cascade behavior on hardware-config changes (and on facility-slot operations) is deterministic.

A fourth pressure surfaces in the same change: the BOD-family `validityRules` today live under daughter-board entries in `RR-CirKits.shared-daughterboards.yaml`. With channels carrying a style, the same constraint-source-of-truth question reappears for the new `single-led-direct-lamp` style on Direct Lamp Control rows (must lock `Lamp Selection` away from "Used by Mast"). Splitting the constraint source between the daughter-board entry (for BOD) and the style entry (for lamp) creates two parallel mechanisms doing the same job.

## Decision

The channel schema gains three fields and one shape change, and the constraint contract moves to be **owned by style** rather than by the daughter-board selection event:

- **`role` (string)** — the state-vocabulary contract a facility slot binds by. Declared in **Rust enums** with their state vocabularies (mirrored as TS string-literal unions on the frontend) so production code matches state values exhaustively at compile time. Examples: `block-occupancy`, `lamp-indicator`. Internally an interface; user-facing language is always "role".
- **`style` (string)** — the specific hardware-shape realisation of the role. Declared in **profile YAML** under each subsystem's style catalog. Carries: which role it realises, which pins it claims, the producer/consumer event-leaf mapping, the **Style Constraint Contract**, and a `userCreatable` marker (Add-channel-able vs auto-created by hardware-config). Examples: `bod-block-detector-input`, `single-led-direct-lamp`. Internally an implementation class realising the role's interface.
- **`ownership` (enum: `hardware-owned` | `user-owned`)** — the lifecycle classification. `hardware-owned` channels are auto-created by hardware-config and auto-deleted when that config is cleared or changed; user rename does not change ownership. `user-owned` channels are created via a facility slot's *Add channel* action and deleted when removed from their only slot (no ref-counting in this slice). The cascade is the same in both cases: when a channel is destroyed, any facility slot bound to it becomes empty, and a Wired facility returns to Incomplete via the existing slot-detach pipeline.
- **`binding` (discriminated union)** — replaces the single-shape `hardwareRef`. Discriminator is `kind`; variants today: `{ kind: 'connectorInput', nodeKey, connector, input }` and `{ kind: 'lampRow', nodeKey, rowOrdinal }`. The `kind` MUST match the style's declared binding shape (enforced by the channel-validation layer, not by the type system, because styles are declared in YAML).
- **Style Constraint Contract is owned by style.** The existing profile-driven relevance/validity renderer is unchanged — only the *source* moves. BOD-family `validityRules` migrate from daughter-board entries into the `bod-block-detector-input` style's `constraints:` block in the same change set, with the legacy `validityRules` removed (not left in place) so the resolver has a single code path. `single-led-direct-lamp` declares its own `constraints:` block (at minimum, fixes `Lamp Selection` away from "Used by Mast").

The pre-018 `channelType` field is **retired** in the same family of changes (channel schema lands in the BOD-retrofit slice; the legacy per-input channel inventory is removed in the cleanup slice). No migration code is shipped — Spec 018 is pre-1.0 and the user is responsible for opening only post-018 layouts (FR-009).

`lcc-rs` learns none of these concepts — roles, styles, ownership, facilities, and constraint contracts are Bowties-only app abstractions atop event semantics (Constitution Principle IV).

## Considered options

- **Both role and style in YAML.** Rejected: roles encode state vocabularies that production code matches exhaustively (`match channel.role.state { Unknown | Occupied | Clear => ... }`). Declaring them in YAML forces a runtime registry lookup at every match site and loses the compile-time exhaustiveness check.
- **Both role and style in code.** Rejected: styles encode hardware metadata (which pins, which leaves, which CDI fields) that already lives in profiles. Putting styles in code duplicates that metadata and forces a code change every time a new board family ships.
- **Keep `channelType` and `hardwareRef`; add the new fields alongside.** Rejected: accumulates dead state; future readers cannot tell which field to trust; a single change set retiring `channelType` is cleaner than a multi-release deprecation given the pre-1.0 context.
- **Keep the constraint contract on daughter-board entries; add a parallel contract on styles only for new styles.** Rejected: two parallel mechanisms enforcing the same kind of decision is the canonical DRY violation. Re-applying the same restriction from two sources is idempotent today but adding a non-idempotent rule later (e.g., hiding from one source, restricting from another) would surface a divergence at the worst possible time.
- **Build a new constraint renderer specific to channels.** Rejected: duplicates the existing relevance/validity renderer; breaks visual consistency users already have for daughter-board constraints.
- **Explicit role-style registry file (`channel-roles.yaml`).** Rejected as premature: Spec 018 has exactly one style per role. The registry shape becomes worth building when the second style realises the same role (e.g., a `2-led-bicolor-aspect` and a `3-led-direct-aspect` both realising a future `signal-aspect-3-color` role).

## Consequences

**Positive**
- Facility slots bind by role across any style that realises it; multi-style roles (e.g., a future `signal-aspect-3-color` served by several LED arrangements) land without changing the slot-binding mechanism.
- Producer and consumer channels share a single schema and a single Channels-panel render path; no separate "lamp channel" parallel persistence.
- Constraint enforcement has a single source per channel (the channel's style), and the existing renderer carries it without modification.
- `lcc-rs` stays a pure protocol library — facility, role, style, ownership, and constraint-contract code lives in `bowties-core` and the frontend per Constitution IV.
- Cascade behavior on hardware-config change is uniform: hardware-owned channels disappear with their backing config, user-owned channels disappear with their owning slot, and either path uses the existing slot-detach pipeline to free Wired facilities.

**Negative**
- The channel-validation layer must enforce `style.declaredBindingKind === binding.kind` at runtime because styles live in YAML; a wrong YAML entry will not be caught by the Rust type system.
- The `channelType` retirement is a breaking change to the on-disk schema. Acceptable because Spec 018 ships no migration (FR-009) and the user manages pre-018 layouts manually.
- Pre-existing layouts that had renamed BOD-family channels under Spec 015 lose those names on the cleanup-slice retirement of the legacy per-input inventory. Acceptable for the same reason.

## Status

Accepted (2026-06-27) — Spec 018 design assessment.

## 2026-06-28 extension: interim style declaration split during S2

Spec 018 / S2 landed the channel schema (`role` / `style` / `ownership` / `binding`) and retired `channelType` / `hardwareRef`, but only the **style identifier** was promoted into profile YAML (each `channelInputs` entry gained `style: "bod-block-detector-input"`). The style's producer event-leaf mapping continues to live in code, in the new frontend registry `app/src/lib/utils/channelStyles.ts`, mirroring the same shape ADR-0013 prescribes for the eventual YAML style catalog. The legacy daughter-board `validityRules` were not touched in S2.

This is an intentional interim split, not a divergence:

- S2's scope was the schema and its first read path. Introducing a full `styles:` YAML section would have forced a parallel structure for one field (event mapping) with no second consumer, violating YAGNI.
- S3 will reorganise the YAML to introduce the style catalog when `validityRules` move (the Style Constraint Contract makes the catalog earn its keep with multiple co-located fields per style).
- S5 will add the `single-led-direct-lamp` style; at that point the catalog has two real entries and a second role binding shape (`lampRow`) — both ADR-0013 anticipates.

The Rust `ChannelRole` and `ChannelBinding` enums declare the lamp-side variants now (`LampIndicator`, `LampRow`) so the enum reads as the role/binding **universe** rather than a one-element list. S5 constructs them; S2 only round-trips them through serde tests.

The frontend registry exposes the same `Record<string, EventMappingEntry>` shape the future YAML catalog will, so the migration in S3/S5 is a relocation, not a rewrite.

## 2026-06-30 extension: replication-instance traversal seam

Background: S5's first user-facing run of the consumer-side Add-channel picker showed only one Direct Lamp Control row for a Signal-LCC whose CDI declares sixteen (`<group replication="16">`). Two parallel pieces of code were walking the wrong level of the tree: `effectiveLayoutStore.eligibleLampRowsForStyle` (frontend) and `bowties_core::channel_events::resolve_lamp_row_path_prefix` (backend) both iterated `segment.children` looking for sibling groups, but `node_tree::build_children` actually emits a single *wrapper* `GroupNode { instance: 0, replicationOf: name }` whose children are the 1..N instance groups. The wrapper's `instance_label === "Lamp"` masqueraded as a real row labelled "Lamp". S5's test fixtures hand-built the sibling shape and so never reproduced the bug.

Rule, codified now and binding on every binding shape that addresses a replicated CDI group:

- **Single sanctioned helper per layer.** Rust enumeration of replicated instances goes through `bowties_core::node_tree::replication_instances(parent, name) -> Vec<&GroupNode>`; TypeScript goes through `replicationInstances(parent, name): GroupConfigNode[]` in `app/src/lib/types/nodeTree.ts`. Both encapsulate the wrapper invariant produced by `build_children` and also accept the sibling-only shape that hand-built test fixtures sometimes use.
- **No hand-rolled wrapper detection at call sites.** New `binding.kind` variants that need to address replicated instances (the S6+ roadmap explicitly names signal masts and aspect rows) MUST use the helpers. Hand-rolled `for child in segment.children` loops that filter on `replication_of == name` are a regression in waiting because they silently match the wrapper (`instance == 0`) when the real instances live one level deeper.
- **Test fixtures should model the real shape.** New tests for code that enumerates replicated groups SHOULD construct the wrapper-plus-instances shape so the sibling-only bug class can't regress. The helpers' sibling-shape fallback exists for legacy fixtures, not as a target.
- **Owners and consumers are tracked in `aiwiki/seams.md` → "Replication Instance Traversal".** Future shape additions update that entry.

This extension does not change the channel schema, the role/style/ownership decomposition, or the constraint-source rules. It only names the seam that the open-ended `binding.kind` universe was always going to need.

## 2026-11-08 extension: transient Automatic Block Signals indication selection

_Amended: the board owns the pins (2026-12-21), and core owns which lamps each aspect lights (2026-12-25). The payload and appearance map below are historical._

Automatic Block Signals S2 adds `signal-indication` to the existing role universe and
`signalLccRgOutputs { nodeKey, greenOutput, redOutput }` to the existing
binding union. They describe one semantic signal indication, not two
independently meaningful lamp channels. The binding requires two distinct
outputs on the same host.

The shipped Signal-LCC profile declares `two-driver-rg-signal` and its
Stop/Approach/Clear appearance map. The pure signaling projection consumes
that profile-owned map with authoritative effective configuration/output
evidence; frontend consumers render the returned result and do not duplicate
hardware validation or style metadata.

S2 selections remain editor-transient. No `InformationChannel`, channel delta,
claim, draft, patch, persistence record, or bus write is created by preview.
Durable Line/channel references and reviewed patch lowering remain deferred to
their later slices.

## 2026-11-22 extension: signal outputs persisted as channels

From Spec 020 E1, each signal in a saved Automatic Block Signals facility
owns one persisted Information Channel: role `signal-indication`, style
`two-driver-rg-signal`, binding `signalLccRgOutputs`. The signal record in
the facility references the channel by ID. This lifts the 2026-11-08
"editor-transient" restriction for saved facilities only; the preview
still creates no channel, delta or write.

Channels are created, rebound and removed through the existing channel
deltas and draft store, so output ownership, "Used by" display in the
Railroad panel and dirty state use one path. Considered and rejected:
storing the two pins inline in the signal record, which would need a
second output-ownership check and would hide signals from the Railroad
panel.

The signal's channel ID is mirrored in the facility's `signals` slot
(template `automatic-block-signals`, any number of signal-indication
channels), so slot bindings remain the only source of channel membership for
"Used by", facility status, cleanup, cascade and load repair. Core rejects a
facility whose record channel IDs differ from its `signals` slot set
(`check_block_signals_agreement`, Spec 020 E1a).

**Rebind (Spec 020 E2a):** a channel's binding changes in place through the
`SetChannelBinding` whole-binding replace delta (`channelsStore.rebindChannel`;
no-op when equal, pending entry dropped when it returns to the saved binding).
The channel ID, name and slot membership are unchanged. Rejected: deleting and
recreating the channel, which runs delete-side cleanup on every rebind and
makes correctness depend on delta order.

## 2026-11-25 extension: panel lamps are Direct Lamp rows; the pin is the row's Lamp Selection

From Spec 021, each wired entry of a **Panel** facility owns one persisted
lamp-indicator channel (style `single-led-direct-lamp`, binding `lampRow`)
in the facility's `lamps` slot. The panel record's entries reference lamp
channels by ID; blocks are referenced from the record, not bound to a slot.
Core rejects a panel whose entry lamp channel IDs differ from its `lamps`
slot set, a channel on two entries, or a block on two entries.

On a Signal LCC, Direct Lamp Control row *n* is not pin *n*: the row's
Lamp Selection chooses the physical output. **The lamp's identity is its
row; the pin it drives is that row's effective Lamp Selection**, read from
configuration through the effective view. The panel compiler keeps a lamp's
row, or allocates a free row (the row matching the pin when free, otherwise
the lowest free row), and writes Lamp Selection, Lamp On, Lamp Off and Lamp
Description on it. Moving a lamp to another pin on the same board changes
only Lamp Selection; the channel is rebound only when the board changes.
Every surface that shows a pin labels it from Lamp Selection, never from the
row number.

Rejected: row = pin (a row used outside Bowties for another pin would block a
free pin, and Block Indicator lamps whose hand-set Lamp Selection differs
from their row could not migrate without board writes); persisting the pin
in the binding (a second source of truth beside Lamp Selection, and
migration would need an unknown-pin state or a configuration read at load).

## 2026-11-26 extension: the panel's saved rows come from the layout, and dropped rows are released

From Spec 021 S4, the panel compiler no longer accepts a lamp's current row
from the request. The backend reads the panel's saved rows from the
effective layout (entry → lamp channel → `lampRow` binding, through
`bowties-core` `panel::panel_saved_rows`) and passes them in
`PanelCompileInput.saved_rows`. A lamp keeps its entry's saved row only when
it stays on the same board (canonical node key). The compiler returns the
saved rows no lamp keeps in `PanelCompilation.released`, empty when any
issue blocks the compile. The caller resets those rows through
`release_slots` (ADR-0012), so a block removed, a lamp cleared, or a lamp
moved to another board resets its old row, and a same-board pin move still
changes only Lamp Selection.

Rejected: a request-supplied current row (the frontend could keep or reserve
a row the layout does not hold, including the old board's row number after
a cross-board move); diffing saved and requested rows in the backend command
or the orchestrator (a second copy of the keep rule beside the compiler that
applies it).

## 2026-11-26 extension: legacy indicator fidelity (Spec 021 S5)

Load conversion retains each channel's ID, ownership, style and hardware binding.
The former Block Indicator facility name becomes its accepted lamp channel's
name. Panel `litWhen: occupied` preserves the retired occupied→lit and
clear→unlit mapping without changing Lamp On/Off events, row allocation or
hand-set Lamp Selection.

Core groups by canonical lamp-board key in source order. A block without a lamp
belongs to **Indicators without a lamp**; no-block and malformed records are
reported/dropped. Same-panel duplicate block or lamp keeps the first accepted
entry and warns; sharing a block across different panels remains valid.
Existing bowtie names/tags survive independently of the retired facility
backlink. No profile-driven manual Lamp Selection prerequisite is needed for
the retired Add-channel picker: the Panel editor already owns pin selection.

## 2026-12-19 extension: one core definition of constraint state (Spec 022 S6)

The meaning of a field's combined constraint state now has one core owner:
`bowties-core` `profile::constraint_state::evaluate_connector_constraints_for_path`
and `is_value_compatible`. They read only the pre-baked slot projection from
`collect_validity_rules`; they never read the styles catalog. The rules are:
allowed sets intersect, denials merge and are subtracted from the allowed set,
`show` cancels an earlier `hide` in rule order, an empty intersection means
unrestricted, a value matches by its value or its map label, and an
unselected or unknown slot gets the empty-slot behavior.

The frontend evaluator (`app/src/lib/utils/connectorConstraints.ts`) is kept
as a mirror, pinned to the core by shared JSON fixtures
(`bowties-core/tests/fixtures/constraint_state/`). Both `cargo test`
(`tests/constraint_state_fixtures.rs`) and vitest
(`connectorConstraints.test.ts`) run every fixture. A change to the combining
rules on either side must update the fixtures, and so the other side. The
picker drops denied values even when no allowed set is declared, so every value
it offers is compatible.

Managed-field expectations (Spec 022) read this core evaluator, so a value the
restricted picker offers is never a mismatch.

Automatic connector repair (staging the first allowed value for a forbidden
connector-governed value) runs only when the user changes a daughterboard
selection (`applyConnectorSelectionChange`). Tree reloads, config reads and
field edits only refresh the compatibility warnings. A forbidden value read
from the node therefore stays a mismatch until the user resolves it; a silent
repair draft would carry the expected value and hide it (Spec 022 FR-019,
FR-023). The first capture of a node with a board already selected shows
mismatches rather than auto-repairing.

Rejected: expectations built from one rule at a time (they would restate the
combining rules a second time, unaligned, and Restore could choose a value
another rule forbids); expectations built from channel records through the
styles catalog (a second reader of the catalog that cannot see the CDI-signature
check or the daughterboard selection).

## 2026-12-20 note: the lamp pin under re-read, and pin clashes (Spec 022 S8)

The 2026-11-25 decision holds: a panel lamp's pin is its row's Lamp Selection and belongs to the node. A re-read that finds a new pin takes it in as an ordinary change. The Panel card shows the new pin and Save keeps it, exactly as a pin change made in Bowties would. The pin never produces a facility expectation (ADR-0004 2026-12-20).

What an outside tool can do that the Panel editor would refuse is select a pin another owner already uses. The PanelCard therefore warns about pin clashes: a mast output, another lamp, or an outside Direct Lamp row on the same pin. The warning comes from one lenient claimant scan (`output_claimants`), which the strict owner view the proposal uses is built on, so both name owners the same way. Clashes are checked on every board a panel lamp is bound to (a structural gate); no structure profile is needed. A clash is a warning only: it is not a mismatch, does not change Facility Status, and does not stop the facility from being checked.

## 2026-12-20 note: a clash keeps the board usable in the editors (Spec 022 S8b)

The editors' board facts are built from the same lenient claimant scan. Only a structural problem marks a Signal LCC's outputs as unavailable: a missing segment, an unreadable leaf, an out-of-range selection, or an unknown Mast Processing value. A pin selected by two owners keeps the board available. Its `SignalOutput` keeps the first claimant in `owner`/`facility` and lists the others in `contestedBy`. `SignalOutput::claimants()` is the one reader of every claimant. The ABS binding check (`project_signal_binding`) and the Panel lamp check (`check_lamp`) both treat a contested pin as taken for every claimant, so each editor reports the clash as "in use" and the user fixes it there by moving their own lamp or signal or by releasing the outside owner. The strict `signal_outputs_from_configuration` keeps its errors for callers that need one owner per pin.

## 2026-12-20 note: the editor check is the Done check (Spec 022 S8c)

Both editors run the same dry-run compose that Done runs, through one sequence (`facilityOrchestrator.runFacilityCheck`: sync drafts, compose, generation guard). The Panel editor now runs it on the wiring step and after each change, so a lamp blocked by a pin clash shows as blocked when the step opens, and Done stays unavailable while any lamp is blocked. The lamp's own contested pin reads "This block · also used by …" from the same claimant facts. There is no separate issues-only command and no frontend copy of `check_lamp`.

## 2026-12-21 extension: signal lamp pins belong to the board (Spec 022 S8e)

_Amended 2026-12-26: the reader is now `signaling::signal_lamps`, and the "pin as of the last Save" note is removed._

The 2026-11-25 principle now covers ABS signal lamps too. A lamp is a place in the mast's rules, and its pin is whatever the board's rules say. This amends the 2026-11-08 and 2026-11-22 binding payload. `signalLccRgOutputs` keeps only `nodeKey`; it no longer stores `redOutput` and `greenOutput`. Old files that still carry those fields load, and the fields are ignored. It also amends S8 D4's ABS clause: a pin changed on the board is taken in, and Done no longer puts the saved pin back.

- One core reader (`signaling::outputs::mast_lamp_board_pins`) works out each lamp's pins per aspect, using the same recipe table (`MAST_RECIPE`) that the emit stage writes. It returns one of three shapes: one pin (settled), several pins (mixed), or none (unset). The saved compile, the editor seed, the pin-claimant lamp colour and the "pin as of the last Save" note all read through it. For that note, the reader runs over the saved-layer tree.
- The lamp Lamp Selection leaves are node-read, so they are never facility expectations (ADR-0004 2026-12-21).
- The core editor check (`project_signal_binding`) reports a mixed lamp, or a lamp whose pin another claimant also holds, as a blocking issue. Done is therefore gated by the same compose (S8c). An outside claimant counts as a conflict for ABS, as it already does for Panel (S8b).

Rejected:
- Keeping the stored pins and copying the board's pin into them. That leaves two copies of one fact, the copy step would stage a draft from a read path, and a stored pair cannot hold a mixed lamp.
- Deciding mixed or conflict in the frontend. That would be a second Done gate.

## 2026-12-25 extension: one lamp table in core, lamps named by aspect (Spec 024 S1)

Core `signaling::lamp_set` is the only table of a signal's lamps: which lamps it has and in what order, which of them each aspect lights, and the channel style it is saved as. The mast writer, the board-pin reader, the node-read list and the field roles all read it. `MAST_RECIPE` keeps only each rule's aspect, Rule Name and Track Speed.

This replaces the profile-owned appearance map of the 2026-11-08 extension. `signalAppearances` is removed from the Signal LCC profile and from the profile schema. The profile still declares which signal styles a board supports, because that is a fact about the hardware. Which lamp shows Stop is a fact about the signal, and the recipe, not the profile, always decided what was written to the board. The original rejection of styles in code therefore still holds for hardware metadata.

A lamp is named by the aspect it shows (`stop`, `clear`), not by its color. Pins travel as a map from lamp to pin, and a missing entry means no pin. "Red" and "Green" are display text, which the frontend owns in `utils/signalTypes.ts`. Nothing saved to disk changes: the style ID, channels and facility record are as before.

Rejected: keeping the map in the profile and making the recipe read it. A profile could then declare lamps that the recipe, the reader and the wiring steps cannot handle, and every reader of a board would need the profile to interpret a mast.

## 2026-12-26 extension: signal types and one layer-matched lamp reader (Spec 024 S2)

A facility saves a **signal type**. Core maps the five types to two lamp sets, so the four three-lamp types share one recipe and can't write different configuration. The lamp set also gives the channel style, `two-driver-rg-signal` or `three-lamp-signal`. The style is written from the type and never read back to choose a recipe. The binding kind `signalLccRgOutputs` is renamed `signalLccOutputs { nodeKey }`, because it names only the board and serves both lamp sets. Core still reads the old name, through a serde alias on `ChannelBinding`, and writes only the new one. Layout version 7 already keeps older versions of Bowties from opening these files, so the rename needs no version of its own.

- **One reader.** `signaling::signal_lamps::signal_lamps(layout, facility_id, signal_id)` replaces `outputs::mast_lamp_board_pins`. Lamps are found by position in the mast's rules, so the same board reads differently for two and three lamps. The reader takes the type from the effective record and the pins from the effective tree. The scan that takes a tree and a lamp set is private, so no caller can pair them wrongly.
- **Only the effective layer is read.** Every decision about pins already used it. The saved layer fed only the Wiring message "Its saved setting was", which is removed. The re-read results and the configuration field still show the old value.
- **A mast outside Bowties names no lamp.** It has no signal type, so calling one of its pins "Red" was a guess.

Rejected:
- Passing a lamp set to the reader. Each caller would again pair a record with a tree.
- Reading the saved layer as well. After an offline Save, the saved record is new but the saved tree is not, so they don't match.
- A frontend copy of the lamps for each type. The preview carries core's whole table instead, so the editor always looks up the chosen type.

## 2026-12-26 extension: a rebind can change the channel style (Spec 024 S5)

A saved facility can change its signal type, and two LEDs and three use different styles. `SetChannelBinding` therefore takes an optional `style` beside the binding. Without it the channel keeps its style. A style change alone is an edit. The channel ID, name, role and slot membership are unchanged, which amends the "binding only" wording of the 2026-11-22 rebind rule.

Rejected: a separate set-style delta (the binding and style of a rebound signal must not be saved apart); deriving the style from the facility type on load (a second reader of the type, and `channels.yaml` would no longer describe the channel).

## 2026-12-27 extension: the event-leaf mapping moved to the core

`app/src/lib/utils/channelStyles.ts` is removed. A style's state-to-event-leaf mapping now lives only in `bowties_core::channel_events::channel_state_events`, because the backend decides readings (ADR-0021). The YAML style catalog remains the intended later home.
