# Research: Three-Pin Signal Types and Both Directions

**Date**: 2026-12-25 | **Spec**: [spec.md](spec.md) | **Plan**: [plan.md](plan.md)

Findings come from the current code, which wins over the Spec 020 planning documents and over the
unmerged `022-block-signal-display-types` branch. No application was run for this research.

## 1. The signal type belongs to the facility record

**Decision**: Add `signalType` to `FacilitySignalSettings`, with five values. The default is
`searchlightTwoLed`. The field is always written, and a file without it reads as the default.

**Rationale**: One type applies to the whole facility (FR-001), and `settings` already holds the
choices that do. Core fills the default while loading, so the frontend always receives a complete
record. An unchanged facility therefore compares equal to its saved record and stays clean (FR-006).

**Alternatives considered**:

- Omit the default when writing. The frontend would then need its own rule that "absent" and
  "two LEDs" are equal, or Done would create a false change.
- Store the type on each signal or channel. That allows mixed types, which are out of scope.

## 2. Two lamp sets, not five recipes

**Decision**: Core maps the five types to two lamp sets:

| Lamp set | Types | Lamps | Stop lights | Approach lights | Clear lights |
|---|---|---|---|---|---|
| Two-lamp | Searchlight, two LEDs | stop, clear | stop | stop, clear | clear |
| Three-lamp | The other four | stop, approach, clear | stop | approach | clear |

`MAST_RECIPE` in [compiler.rs](../../bowties-core/src/signaling/compiler.rs) keeps the rule names
and Track Speeds, and takes the lit lamps from the lamp set. The writer, the board-pin reader, the
node-read path list and the field roles all use that one table.

**Rationale**: Four types must produce identical configuration (FR-002). If they share one lamp set,
they can't differ. The Signal LCC has four appearances per rule, and no aspect here uses more than two.

**Alternatives considered**: A recipe per type (four copies), or a recipe interpreted from the
profile YAML (a general mechanism with one real board).

## 3. Name lamps by aspect, not by color

**Decision**: Rename `SignalLamp::{Red, Green}` to `{Stop, Clear}` and add `Approach`. Replace the
`redOutput`/`greenOutput` pairs with a map from lamp to pin. Labels such as "Red" and "Horizontal
row" are display text, looked up from the type and lamp.

**Rationale**: The spec says each lamp belongs to an aspect. Position lights have no red lamp.
Aspect keys also give FR-011 directly: changing type keeps the Stop and Clear pins because their
keys don't change. The old names appear only in memory and on the IPC boundary. Pins have not been
saved since Spec 022 made the board their owner, so there is nothing to migrate.

**Alternatives considered**: Add `Yellow` beside `Red` and `Green`. It is a smaller edit, but every
place that handles the pair must change anyway, and "red" would then mean a horizontal row.

## 4. What to reuse from the unmerged display-types branch

| Earlier decision | Now |
|---|---|
| Pins and drive stored in the channel binding, with a new `signalLccLamps` kind | **Rejected.** The board owns pins (ADR-0013, 2026-12-21). The binding names only the board, so its shape need not change. |
| Six drives, including a shared center lamp | **Rejected.** Out of scope. |
| Typed lamp table in core, checked against the profile | **Kept** (sections 2 and 5). |
| No separate release step for dropped pins | **Kept** (section 7). |
| `SetChannelBinding` gains an optional `style` | **Kept** (section 5). |
| Pins remembered per type during an edit | **Simplified**: one map with aspect keys is enough. |
| A separate command for the drive catalog | **Replaced**: the preview response carries the lamp set. |
| Blink | **Out of scope.** |

## 5. Channel style and profile

**Decision**: Add the style `three-lamp-signal` to the Signal LCC profile, with the existing
signal binding kind, renamed `signalLccOutputs`. A board reports all the signal styles it supports, not only the
first. Changing between lamp sets changes the channel's style through an optional `style` on
`SetChannelBinding`. The channel keeps its ID.

**Rationale**: ADR-0013 defines a channel's style as its hardware shape, and `two-driver-rg-signal`
would be wrong for three pins. The facility's `signalType` stays the only input to the compiler;
the style is written from it and never read back to choose a recipe. Core maps the type to the style and
returns it, so the frontend has no copy of that rule.

**Alternatives considered**:

- Leave the style alone. This is smaller, but saves a false statement about the hardware.
- Rename the binding kind, because "Rg" no longer fits. That needs a migration for no change in behavior.
- Delete and recreate the channel. The facility slot refers to its ID.

**Amended by `/design` (F3)**: the profile's `signalAppearances` map is deleted, because the core lamp
set replaces it. A contract test checks that the profile declares both style IDs.

## 6. Reading pins back from a board

**Amended by S2 (2026-12-26)**: only the effective layer is read. The saved layer's pins fed one Wiring message, which is
removed, so "the pin as of the last Save" below no longer applies.

**Amended by `/design` (F2)**: callers don't choose the lamp set. One reader takes the layer (saved or
effective) and the signal, and gets the record and the tree from that layer.

**Decision**: `mast_lamp_board_pins` takes the lamp set of the record that wrote the mast. For
"the pin as of the last Save", it takes the lamp set of the **saved** record, not the edited one.

**Rationale**: The reader finds lamps by position. The first Approach entry is the Stop lamp on a
two-LED signal but the Approach lamp on a three-pin one. After an unsaved type change, the saved and
current boards need different interpretations.

**Finding on the "Mixed readings" edge case**: A three-pin lamp is used by one aspect only, so it
can't have different pins in different aspects. Its possible readings are one pin or no pin. "Mixed"
remains possible for two-LED signals. An unreadable or zero Approach pin asks the modeler to choose.
An extra lamp added to a rule by another program is reported by the existing managed-field check.

`appearance_lamp_role` finds a lamp by comparing pin numbers today. It should use rule and position,
which stays correct when two lamps have the same pin.

## 7. Changing type and freeing pins

**Decision**: Changing type changes only the edit's `signalType`. The editor keeps every pin chosen
in this edit and sends only the lamps the current type uses.

**Rationale**:

- *Two to three*: the Stop and Clear pins remain, and Approach is empty.
- *Three to two*: the mast writer already writes 0 to all unused appearances, which frees the pin.
- *There and back in one edit*: the hidden Approach pin returns (FR-012).
- *Three to three*: the compiler gives the same values, so only the record changes.

If another signal in the same edit took the hidden pin meanwhile, both keep it and the existing
conflict message appears. Bowties must not choose a different pin (FR-009a).

## 8. Header buttons

**Decision**: Add one store transition, `placeHeader`. A pure helper finds the header's R, Y and G
pins from the output labels (`#3 H1-R`) and decides availability from the same pin view the map uses.
The header button is an optional part of `PinGrid`, so Panel is unchanged.

**Rules**:

- A header is available when each needed pin is free or already held by the same signal.
- An unavailable header stays focusable with `aria-disabled`, and its reason is its description. A
  native `disabled` button would hide the reason from keyboard users.
- A pin used outside Bowties makes the header unavailable. Releasing it stays an explicit action on
  the pin.
- Boards whose labels don't follow the `Hn-X` form have no header buttons.

**Alternatives considered**: Emit three separate pin placements. Each could swap with the last, and
each would start its own check.

## 9. Both directions already exist in the policy layer

**Finding**: [chain.rs](../../bowties-core/src/signaling/chain.rs) already derives a second chain with
`run: againstList`. The diagram, Aspects and Blocks steps already draw it. Only `scope_issues`, the
editor's out-of-scope list and a disabled radio button block it. The compiler plans masts, Track
Circuits and Logic by signal ID, so it needs no direction-specific recipe.

**Decision**: Remove those three blocks after fixing signal identity (section 10).

## 10. Signal identity needs a direction, and new IDs can collide

**Findings**:

1. A saved signal is matched by block only. With two signals per block, either can take the other's
   identity. This breaks FR-018.
2. A new signal's ID uses east or west, not its run. Saved IDs survive a change of drawn direction.
   For example, save B1 as eastward, change to westward, then add the other direction. The new
   signal's ID is `signal:<facility>:B1:eastward`, which the saved signal already has.
3. The same collision can happen in **one** direction today: join and reorder two blocks, save, then
   separate them. The kept signal can hold the ID that the new one derives.
4. For an unsaved facility, changing eastward to westward swaps the IDs of the two sets, and so
   exchanges their wiring. This breaks FR-020.

**Decision**:

- Save `run` (`withList` or `againstList`) on each signal. Older records read as `withList`, which is
  correct because they all have one direction.
- Match a saved signal by run **and** block.
- Build new IDs from the run, not the compass direction. Saved IDs never change.
- If a new ID matches any saved or already derived ID, add the lowest free number (`:2`, `:3`).

**Rationale**: IDs key the names, wiring, channels, masts and Logic. A duplicate would silently
merge two signals. The numbered suffix is deterministic, so preview and compile agree.

**Alternatives considered**: Random IDs (preview and compile would disagree), or deriving the run
from an old ID's suffix (wrong after a direction change).

**Added by `/design` (F1)**: default names have the same problem. Save B1 as eastward, change to
westward and add the other direction: both signals are named "B1 East". A taken default name gets the
lowest free number ("B1 East 2"). Names in other facilities count as taken too, so two facilities
that partly share blocks don't both write "B2 East" to their boards.

## 11. Blocks shared by facilities

**Finding**: Nothing claims a block. Facilities refer to its channel and consume the same detector
events. Masts, Track Circuits, Logic and pins are claimed per facility on each board. Story 3 should
need no production change, but only tests can show that.

**Decision**: Story 3 is a test slice, covering partly overlapping facilities as well. A failure goes
through `architecture-first-fix`; it is not patched in the test slice.

**Capacity of the bench layout**: Each board has 16 pins, 8 masts, 8 Track Circuits and 32 Logic. Eight
signals need 24 pins, and four LEDs can use the free lunar pins, for 28 of 32. Four signals per board
need 4 masts and at most 8 Logic. The layout fits.

## 12. Layout version

**Decision**: Raise the manifest version from 6 to 7 and the facilities document version from 3.0 to
4.0 when `signalType` lands. The channels document rises from 2.0 to 3.0 for the new style value (added by S2). If a release ships between that slice and the one that saves `run`,
raise them again; otherwise both fields share version 7.

**Rationale**: ADR-0005 requires this. An older Bowties ignores unknown fields, so it would open a
three-pin facility as two-LED and could write that to a board. Versions 4 to 6 still open.

## Prior work

- **Open `kind/idea` issues** (#11, #15, #18, #21, #22, #23): none covers this feature. #15 (Behavior
  Templates) is adjacent and doesn't justify a general recipe registry here.
- **Backlog**: Story 1 closes part of the glossary gap (signal type, head). Story 4 should add the
  missing test for removing a facility with board Logic. New editor tests should seed saved state,
  because full editor walks are already slow.
- **JMRI alignment (ADR-0019)**: this feature adds no new kind of bus message.
