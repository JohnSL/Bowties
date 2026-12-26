# Feature Specification: Three-Pin Signal Types and Both Directions for Automatic Block Signals

**Feature Branch**: `024-abs-heads-both-directions`  
**Created**: 2026-12-25  
**Status**: Draft  
**Input**: User description: "Extend Automatic Block Signals (Spec 020). In order: (1) three-pin signal types for the whole facility, one direction, with whole-head pin picking; two-LED searchlights keep working. Position lights are included because, without approach lighting, they also need three pins. (2) Change the signal type of a saved facility, with pin checks and re-read covering the third lamp. (3) Bench test a five-block, eight-signal layout as two one-direction facilities that share blocks, plus a Panel with five block LEDs, on two Signal LCCs. (4) Both directions in one facility, with saved signals matched by direction. Out of scope: 'No signal here' at the outer ends, turnouts, 2 or 4 aspects, approach lighting, a different type per signal, and coordination of opposing movements (APB)."  
**Amended**: 2026-12-25. The bench layout is now four blocks with a signal entering each end, in place of the five blocks described above.

## Scope

Spec 020 shipped Automatic Block Signals for one direction of travel, with a
two-LED red/green searchlight as the only signal. This feature adds the signal
types that use three pins, then lets one facility signal both directions.

What a signal *means* does not change. There are three aspects (Stop, Approach,
Clear). An occupied block shows Stop, and a clear block follows the next signal.

Stories 1 to 3 give a working two-direction layout, using one facility for each
direction. Story 4 makes the same kind of layout possible in one facility.

### Relationship to earlier work

- **[Spec 020](../020-block-signals-first-slice/spec.md)** stays the record of the
  first release. This feature replaces its one-direction limit (FR-004) and its
  single display (FR-007). Its other shipped behavior still applies.
- **Block Signal Display Types** is an unbuilt design on the unmerged branch
  `022-block-signal-display-types` (its number is not the Spec 022 on `main`).
  Story 1 here takes over its three-pin signal types, and Story 2 its change of
  type. Its four-pin position light, different types in one facility, and Blink are
  not in this feature. Its design predates Spec 022 (Re-Read Node Configuration),
  which made the board the owner of each lamp's pin, so its decisions must be
  rechecked during planning before they are reused.

- **[Signaling storyboard](../proposals/signaling-ux/signaling-facilities-storyboard.html)**
  is not updated for this feature. For Wiring, start from the current app and apply the
  requirements below. Where the storyboard differs, this spec wins: two or three LEDs
  is chosen on Appearance (FR-001), and Bowties doesn't fill pins by itself (FR-009a).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Build Signals with Three Pins (Priority: P1)

A modeler whose signals have separate red, yellow and green LEDs creates an
Automatic Block Signals facility and picks the matching signal type on Appearance.
The choice applies to every signal in the facility. On Wiring, they choose a
signal's Signal LCC and pick a header, such as H1, which fills all three lamps from
that header's pins. This is a shortcut: they can instead place each lamp themselves,
or move any lamp afterwards. After saving, Stop,
Approach and Clear each light one lamp.

A modeler with position lights does the same. Their lamps are rows, or colored
pairs, instead of single colors.

**Why this priority**: Three-LED signals are common, and Spec 020 can't use them.
Every later story depends on the third lamp.

**Independent Test**: Create a two-block, one-direction facility with a three-LED
type, wire both signals by picking headers, save while connected, and vary the
occupancy of both blocks. Check the lit pins. Repeat for the other three-pin types,
where checking which pin is on is enough. Reopen a facility saved before this
feature and check that nothing changed.

**Acceptance Scenarios**:

1. **Given** a two-block facility of any three-pin type, **when** the first block is
   occupied, the next signal shows Stop, or both blocks are clear, **then** the first
   signal has only its Stop, only its Approach, or only its Clear lamp lit.
2. **Given** a Signal LCC with header H1 free, **when** the modeler picks H1 for a
   three-LED signal, **then** the red, yellow and green lamps take that header's red,
   yellow and green pins, and its fourth pin stays free.
3. **Given** a signal wired by picking a header, **when** the modeler moves its yellow
   lamp to another free pin, **then** only the yellow lamp changes.
4. **Given** a header with a needed pin held by another signal, a Panel lamp or
   something outside Bowties, **when** the modeler looks at the headers, **then** that
   header can't be picked and shows what holds the pin. The remaining pins can still be
   picked one at a time.
5. **Given** a three-pin signal with one lamp unassigned, **when** the modeler looks
   at Wiring, **then** Done is blocked with a message naming the signal and the lamp.
6. **Given** a facility saved before this feature, **when** the modeler opens it and
   chooses Done without changing anything, **then** it is a two-LED searchlight
   facility with the same pins, and there are no unsaved changes.

---

### User Story 2 - Change a Saved Facility's Signal Type (Priority: P2)

A modeler replaces their two-LED searchlights with three-LED signals. They edit the
saved facility, choose the new type, and add a yellow pin for each signal. The
signals keep their names, blocks and existing pins. A modeler can also go back to
the two-LED type, which frees the yellow pins.

Everything Bowties already tells the modeler about a signal's red and green lamps,
such as pin conflicts and changes found when a board is re-read, also covers the
third lamp.

**Why this priority**: It protects work already done in saved facilities. New
facilities don't need it.

**Independent Test**: Save a two-block two-LED facility, change it to a three-LED
type, add the yellow pins, save, and test every aspect. Change it back and check that
the yellow pins are free. Separately, change a saved signal's yellow pin outside
Bowties, re-read the board, and check the message.

**Acceptance Scenarios**:

1. **Given** a saved two-LED facility, **when** the modeler chooses a three-pin type,
   **then** each signal keeps its board and its red and green pins as its Stop and
   Clear lamps, its Approach lamp is empty, and Done is blocked until it is filled.
2. **Given** a saved three-pin facility, **when** the modeler chooses the two-LED
   searchlight and saves, **then** each signal keeps its red and green pins, Approach
   lights both, and the yellow pins become available to other uses.
3. **Given** a saved facility of one three-pin type, **when** the modeler chooses
   another three-pin type, **then** every lamp keeps its pin, only the lamp names and
   preview change, and no board setting changes.
4. **Given** an edit in progress, **when** the modeler switches type and then switches
   back, **then** the earlier pins return.
5. **Given** a saved three-pin signal whose Approach pin was changed on the board by
   another program, **when** the board is re-read, **then** the facility shows the
   difference and names the signal and the lamp, as it does for red and green.
6. **Given** a third-lamp pin that something else also uses, **when** the modeler
   opens the facility card or Wiring, **then** the conflict is shown in the same way
   as for the red and green pins.

---

### User Story 3 - Signal Both Directions with Two Facilities (Priority: P3)

A modeler has four detected blocks, eight three-LED signals, four block LEDs on a
panel, and two Signal LCCs. Every block has a signal entering it from each end. The
track beyond B1 (West) and beyond B4 (East) has no detection. The signals and LEDs use
28 of the 32 pins. The modeler makes one facility for each direction, and a Panel for
the LEDs:

| Facility | Blocks in travel order | Signals |
|---|---|---|
| Eastward | B1, B2, B3, B4 | 10, 20, 30, 40 |
| Westward | B4, B3, B2, B1 | 51, 41, 31, 21 |
| Panel | B1 to B4 | four block LEDs |

The three facilities use the same block detectors and share both boards.

**Why this priority**: This is the modeler's complete layout and the first full test
of three-pin signals. It should need little new behavior beyond Story 1, but blocks
shared by two signal facilities have not been tested.

**Independent Test**: Build the layout above, save it to the boards, run a simulated
train through all four blocks in each direction, then put trains in two blocks at
once. Edit and then remove one of the two signal facilities, and check the others.

**Acceptance Scenarios**:

1. **Given** the layout above, **when** the modeler saves all three facilities to the
   two boards, **then** all eight signals and four LEDs are configured with no pin
   conflict, and four pins remain free.
2. **Given** a single occupied block, **when** it is each of B1 to B4 in turn,
   **then** every signal shows the aspect in the table under
   [Bench expectations](#bench-expectations), and only that block's LED is lit.
3. **Given** two occupied blocks, **when** the signals settle, **then** each
   facility's signals follow its own direction only: a signal shows Stop when its own
   block is occupied, Approach when its next signal shows Stop, and otherwise Clear.
4. **Given** the saved layout, **when** the modeler edits or removes one signal
   facility, **then** the other signal facility, the Panel, and the blocks and
   detectors keep working.

#### Bench expectations

S is Stop, A is Approach and C is Clear. Signals 40 and 21 are the last in their
direction, so they show only Stop or Clear.

| Occupied | 10 | 20 | 30 | 40 | 51 | 41 | 31 | 21 |
|---|---|---|---|---|---|---|---|---|
| None | C | C | C | C | C | C | C | C |
| B1 | S | C | C | C | C | C | A | S |
| B2 | A | S | C | C | C | A | S | C |
| B3 | C | A | S | C | A | S | C | C |
| B4 | C | C | A | S | S | C | C | C |

---

### User Story 4 - Signal Both Directions in One Facility (Priority: P4)

A modeler lists a stretch of blocks once and chooses **Both directions** on Blocks.
Each block gets a signal at each end, one for each direction, and the diagram shows
both sets. The modeler names and wires each signal. The two directions work
independently.

They can also open a saved one-direction facility and add the other direction. The
existing signals stay exactly as they are.

**Why this priority**: It saves entering the blocks twice and shows both directions
in one diagram. Story 3 already gives working signals without it.

**Independent Test**: Replace the two signal facilities of Story 3 with one
both-directions facility for B1 to B4, using the same pins. Save, and check that all
eight signals match the same [bench expectations](#bench-expectations). Separately, add
the other direction to a saved one-direction facility, then edit its blocks, and check
that every signal keeps its own name and pins.

**Acceptance Scenarios**:

1. **Given** B1 to B4 with Both directions chosen, **when** the facility is saved
   to the boards, **then** it has eight signals, two for each block, and each follows
   the next signal in its own direction.
2. **Given** a saved one-direction facility, **when** the modeler chooses Both
   directions, **then** the existing signals keep their names, boards and pins, and
   only the new signals need wiring.
3. **Given** a saved both-directions facility, **when** the modeler reorders, joins,
   separates, adds or removes blocks, **then** no signal takes the name, board or pins
   of a signal for the other direction.
4. **Given** a saved both-directions facility, **when** the modeler chooses One
   direction and saves, **then** the signals that follow the block list stay
   unchanged, and the others are removed and their pins become free.
5. **Given** Both directions is chosen, **when** the modeler looks at Blocks, **then**
   it says that the directions are not coordinated, so the signals do not keep
   opposing trains from entering the same stretch of track.

### Edge Cases

- **Outer ends**: A both-directions facility always has a signal entering its first
  and last blocks. A layout without a signal there needs two facilities until a later
  feature lets a modeler leave those signals out.
- **Facilities that share only some blocks**: Two signal facilities can overlap in part,
  for example B1 to B3 and B2 to B4. The bench layout shares every block, so automated
  tests cover this case.
- **Last signals**: A signal with nothing beyond it never shows Approach but still
  needs all its lamps assigned, as in Spec 020. Checking occupancy can't prove that
  its Approach lamp is wired correctly.
- **Boards that run out**: When a board has too few pins, masts or other resources,
  Done is blocked with the existing message for that resource. Nothing is partly
  configured.
- **Swapping pins**: Choosing a pin that another lamp of the same signal holds swaps
  the two lamps, as today.
- **Picking a header over earlier pins**: Picking a header replaces all the pins of the
  head being wired. Pins it no longer uses become free.
- **Mixed readings**: If the board shows a third-lamp pin that differs between aspects
  or can't be determined, Bowties asks the modeler to choose, as it does for red and
  green.
- **Changing the drawn direction**: In a both-directions facility, switching between
  eastward and westward changes how the diagram is drawn. It doesn't exchange the two
  sets of signals or change any board setting.
- **Joined blocks**: Blocks joined to share signals share one signal in each
  direction. Each protects all the joined blocks.
- **Opposing trains**: Trains approaching each other can each be shown Approach into
  the same empty block. The first to enter turns the other's signal to Stop.

## Requirements *(mandatory)*

As in Spec 020, the behavior of the Signal LCC is a constraint. If the hardware can't
do what a requirement says, record the mismatch and revise the requirement. Don't
count it as passing.

### Functional Requirements

**Signal types**

- **FR-001**: Appearance MUST offer these signal types, and the choice MUST apply to
  every signal in the facility:

  | Type | Lamps to assign | Stop | Approach | Clear |
  |---|---|---|---|---|
  | Searchlight, two LEDs | red, green | red | red and green | green |
  | Searchlight, three LEDs | red, yellow, green | red | yellow | green |
  | Color light | red, yellow, green | red | yellow | green |
  | Position light | horizontal row, diagonal row, vertical row | horizontal | diagonal | vertical |
  | Color position light | red pair, yellow pair, green pair | red pair | yellow pair | green pair |

- **FR-002**: The four three-pin types MUST produce the same board configuration for
  the same pins. They differ only in lamp names and preview.
- **FR-003**: For a position light, Bowties MUST tell the modeler that the center lamp
  is wired to stay lit and does not use a pin.
- **FR-004**: Appearance MUST preview Stop, Approach and Clear for the chosen type.
- **FR-005**: A new facility MUST start as a two-LED searchlight, as today.
- **FR-006**: Facilities saved before this feature MUST open as two-LED searchlights
  with their existing pins and MUST NOT create unsaved changes until the modeler
  changes something.

**Wiring**

- **FR-007**: Wiring MUST show each lamp of the chosen type by its name in FR-001 and
  let the modeler assign it to any free pin on that signal's Signal LCC.
- **FR-008**: Wiring MUST let the modeler place all the lamps of the selected lamp's
  head at once by picking a header (H1 to H4). The header's red, yellow and green pins
  MUST go to the Stop, Approach and Clear lamps. For a two-LED searchlight, only the
  red and green pins are used. Picking a header MUST be optional: placing each lamp
  separately MUST give the same result.
- **FR-008a**: Headers MUST look like buttons, and a short hint by the pin map MUST say
  that a pin places one lamp and a header places the whole head.
- **FR-009**: A header MUST be available only when every pin it would use is free or
  already held by the same signal. A pin it would not use MUST NOT make it unavailable.
  An unavailable header MUST say what holds its pins, for example "Head 1 can't go on
  H1: B1 East uses G and R", and assistive technology MUST be able to read it.
- **FR-009a**: Bowties MUST NOT assign a pin the modeler didn't choose. Choosing a
  Signal LCC or a signal type leaves lamps without a pin empty.
- **FR-010**: Done MUST be blocked when a lamp has no pin or a pin is already in use,
  with a message naming the signal and lamp. Lamps of one head that have no pin MUST
  share one message, for example "Head 1: choose pins for the red, yellow and green
  lamps." Each conflict keeps its own message.
- **FR-010a**: Wiring MUST keep showing the signal's lamps under "Head 1", and the pin
  map MUST keep its full legend. Masts with more than one head will use the same page.

**Saved facilities**

- **FR-011**: The modeler MUST be able to change a saved facility's signal type.
  Lamps for the same aspect MUST keep their pins. Signal names, blocks and boards MUST
  NOT change.
- **FR-012**: When a type change is saved, pins the facility no longer uses MUST
  become free. Within one edit, returning to an earlier type MUST restore its pins.
- **FR-013**: Every existing check, warning, pin-map entry and re-read result that
  covers a signal's red and green lamps MUST also cover the third lamp, using the lamp
  names of the facility's type.
- **FR-014**: Removing a facility MUST free all its signals' pins, whatever the type.

**Shared blocks**

- **FR-015**: A detected block MUST be usable in more than one Automatic Block Signals
  facility and in a Panel at the same time. Editing or removing one facility MUST NOT
  change what the others do.

**Both directions**

- **FR-016**: Blocks MUST let the modeler choose One direction or Both directions. One
  direction MUST remain the default.
- **FR-017**: With Both directions, each block, or each set of joined blocks, MUST have
  one signal for each direction. Each signal MUST follow the next signal in its own
  direction only.
- **FR-018**: A saved signal MUST be recognized by both the block it protects and
  whether it follows the block list or runs against it. An edit MUST NOT give a signal
  the name, board or pins of one for the other direction.
- **FR-019**: Adding or removing the second direction MUST leave the signals that
  follow the block list unchanged, including their board settings, except where a
  shared board's logic has to move to make room.
- **FR-020**: Changing between eastward and westward MUST change only how the diagram
  is drawn, as in Spec 020, including in a both-directions facility.
- **FR-021**: When Both directions is chosen, Bowties MUST state that opposing
  movements are not coordinated.

**General**

- **FR-022**: Choices still out of scope MUST stay unavailable: turnouts as live
  inputs, 2 or 4 aspects, Restricting, approach lighting, a different type for one
  signal, and coordination of opposing movements.
- **FR-023**: Saving, offline edits, Pending Changes, Discard and partial failures
  MUST work as they do for Spec 020 facilities.
- **FR-024**: The user guide MUST describe the signal types, picking a header, both
  directions, and the two-facility setup in Story 3.

### Key Entities

- **Signal type**: What the facility's signals look like and which lamps each needs.
  One type applies to the whole facility.
- **Lamp**: One LED, or a row or pair of LEDs wired together, driven from one pin. Each
  lamp belongs to an aspect; on a two-LED searchlight, Approach uses both lamps.
- **Head**: One signal head on a signal's mast, with its own lamps. Every signal in
  this feature has one, shown as "Head 1".
- **Header**: One of a Signal LCC's labeled pin groups, H1 to H4, with green, yellow,
  red and lunar pins. Picking one is a shortcut for assigning a head's pins, not
  something Bowties saves.
- **Signal**: As in Spec 020, and now also identified by its direction relative to the
  facility's block list.
- **Block**: Existing detected track. It is shared by facilities and owned by none of
  them.

### Assumptions

- All lamps are always lit. This is why a position light needs only three pins: its
  center lamp is lit for every aspect, so it can be wired to power. A center lamp on
  its own pin becomes useful only with approach lighting, and is left for that feature.
- Each lamp uses one pin. All lamps of one signal are on one Signal LCC. The signals of
  a facility can be on different boards.
- Position lights and color position lights can be accepted by checking which pins are
  on. Real signals of those types aren't needed.
- The bench uses the `2026-12-25 ABS 3-LED` test layout, where B1 to B4 are Tower LCC
  detector inputs 1 to 4 and the Panel already has their four LEDs. The bench wiring
  must match.
- Reading back every value after saving is not part of this feature. Spec 020 deferred
  it.

### Out of Scope

- Leaving out the signal at an outer end ("No signal here").
- Position lights with the center lamp on its own pin.
- Different signal types within one facility.
- Masts with more than one head.
- Blink, for confirming a lamp's wiring from the editor.
- Turnouts, 2- or 4-aspect signals, Restricting, and approach lighting.
- Coordination of opposing movements (Absolute Permissive Block).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In a two-block bench test of each type in FR-001, every Stop, Approach
  and Clear combination lights exactly the lamps listed, 100% of the time.
- **SC-002**: 100% of facilities saved before this feature reopen with the same pins
  and no unsaved changes.
- **SC-003**: A modeler can assign all the pins for the eight signals in Story 3 with
  eight header choices, not counting the choice of board.
- **SC-004**: The Story 3 layout shows the expected aspect on all eight signals in all
  five rows of the bench table, and the correct block LED each time.
- **SC-005**: A both-directions facility for B1 to B4 shows the correct aspect on
  all eight signals for all 16 combinations of occupied and clear blocks.
- **SC-006**: Across every block edit in Story 4 (reorder, join, separate, add,
  remove), no signal ends up with the name, board or pins of a signal for the other
  direction.
- **SC-007**: After changing a facility from three pins to two and saving, 100% of the
  unused pins can be assigned elsewhere.
