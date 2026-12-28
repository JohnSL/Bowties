# Feature Specification: Live Block and Signal State

**Feature Branch**: `025-live-block-signal-state`  
**Created**: 2026-12-27  
**Status**: Draft  
**Input**: [Live Block and Signal State: Feature Proposal](live-block-and-signal-state-proposal.md). When Bowties connects to a running layout, show the current state of every known block and signal straight away, and keep it current.

## Scope

Today, after connecting, every block shows "Occupancy unavailable" until its
detector reports a change, so a block with a standing train can stay that way for a
whole session. Signal aspects are not shown at all. The modeler has to move trains,
or walk the layout, to learn what the boards would have told Bowties if asked.

This feature asks the boards and shows the answers.

### In scope

- Every block-occupancy channel whose events Bowties can find in its board's
  configuration.
- Signals that belong to an Automatic Block Signals facility, for all signal types
  and both directions from [Spec 024](../024-abs-heads-both-directions/spec.md).
- Existing screens only.

### Out of scope

- A view of the whole layout. Bowties would first need a way to describe how blocks,
  turnouts and signal lines connect. This feature supplies the live data for it.
- Signal masts configured outside Bowties.
- Comparing the reported aspect with the one the occupancy calls for.
- Setting an aspect or occupancy from Bowties, or simulating trains.
- Turnout position.
- Reading back and verifying written configuration (Spec 020, E4).
- History or logging of state changes.

### What an aspect reading means

It is the aspect the board has **selected**. It does not prove that the lamps are
lit, wired to the right pins or the right color. Wording in the app and user guide
must not suggest otherwise, and a reading never counts as verification that the
configuration was written correctly.

An event report sent by another tool is shown too, so the reading can then differ
from what the board has selected until the board next reports.

## Clarifications

### Session 2026-12-27

- Q: Whose reports count? → A: On asking, only the block's or signal's own board.
  Event reports are trusted from any sender.
- Q: Where should Bowties get a block's or signal's events? → A: From the copy of the board's configuration Bowties already holds (saved with the layout or read this session). With no copy, show unavailable ("configuration not read") and fill in once it is read. Bowties does not read configuration just to get state.
- Q: If a Signal LCC doesn't answer a direct question about an aspect, what should Story 2 do? → A: For now, signals show as unavailable ("no answer") until the board next reports an aspect. No fallback that asks the board for all its events, to keep it simple.
- Q: If a board that's online doesn't answer, should Bowties ask again? → A: No. It stays unavailable ("no answer") until the board reports a state, the board restarts, or the modeler reconnects.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See Block Occupancy on Connect (Priority: P1)

The modeler connects with trains standing on the layout. Without anything moving,
each block shows Occupied or Clear everywhere Bowties shows occupancy today: the
Channels panel, the Panel card, and the Automatic Block Signals editor and card.

**Why this priority**: It removes the most visible gap, it is useful on its own, and
the signal stories build on it. It can be delivered first.

**Independent Test**: With some blocks occupied and others clear, and nothing
moving, connect Bowties and compare each block on every screen with the layout.

**Acceptance Scenarios**:

1. **Given** a train standing in one block and another block empty, **when** the
   modeler connects, **then** the first shows Occupied and the second Clear without
   anything moving.
2. **Given** Bowties is connected, **when** a detector board joins or restarts,
   **then** its blocks are filled in without reconnecting.
3. **Given** blocks showing their state, **when** a train moves, **then** the display
   changes as it does today.
4. **Given** a block whose board does not answer, or answers that it does not know,
   **when** the modeler looks at it, **then** it shows as unavailable.
5. **Given** blocks showing their state, **when** the modeler disconnects, **then**
   all live state is cleared, and reconnecting asks the boards again.

---

### User Story 2 - See Signal Aspects on the Track Diagram (Priority: P2)

The modeler opens the Railroad tab and sees, on each Automatic Block Signals card,
what every signal is showing beside the occupancy of every block. Each signal is
drawn as its signal type (searchlight, color light, position light or color position
light), with the lamps for its aspect lit and the aspect named beside it. As a train
moves, blocks and signals change together. The Channels panel names each signal's
aspect too.

**Why this priority**: After configuring signals, the modeler can check behavior on
screen instead of looking at each physical signal. It depends on Story 1.

**Independent Test**: On the two-signal bench layout, try every combination of
occupied and clear blocks, both after connecting and after a train moves, and compare
each displayed aspect with the physical signal.

**Acceptance Scenarios**:

1. **Given** a saved facility whose boards are online, **when** the modeler connects,
   **then** each signal on the card shows the appearance for Stop, Approach or Clear
   with that name, and the Channels panel names the same aspect, without anything
   moving.
2. **Given** signals showing their aspects, **when** a train enters or leaves a
   block, **then** the block and the affected signals update.
3. **Given** a Signal LCC that reports one aspect while starting up and then another,
   **when** both reports arrive, **then** the later one is shown.
4. **Given** a modeler who can't distinguish the colors, or who uses a screen reader,
   **when** they look at a signal, **then** its aspect is available as text.
5. **Given** a facility of any signal type, **when** the card is shown, **then** each
   signal has that type's shape, turned a quarter turn left or right so that its top
   is at the head end of its mast.
6. **Given** a facility with eight signals over four blocks, **when** the card is
   shown, **then** each signal and block can be read without overlap.

---

### User Story 3 - Know When a Reading Can't Be Trusted (Priority: P2)

A signal's configuration in Bowties can differ from what its board is running, for
example after edits that have not been saved or written. Bowties shows such a signal
as unavailable rather than guessing, and says why.

**Why this priority**: A wrong aspect is worse than none. This ships together with
Story 2.

**Independent Test**: Make each cause in turn (board offline, board not found, no
answer, configuration not yet written) and check the display and the stated reason.

**Acceptance Scenarios**:

1. **Given** a board's report that Bowties can't match to the signal's current
   configuration, **when** the modeler looks at the signal, **then** it shows as
   unavailable, not as an aspect.
2. **Given** an unavailable block or signal, **when** the modeler asks why, **then**
   Bowties gives the reason.
3. **Given** a signal with pending changes that leave its aspect events unchanged,
   **when** the board reports an aspect, **then** the aspect is still shown.
4. **Given** a signal type change that has not been written to the board, **when**
   the board reports an aspect, **then** the aspect is named but no appearance is
   drawn.

---

### Edge Cases

- A Signal LCC has unused rules that are also named like Stop. Only the rules the
  facility configured for that signal count.
- A board restarts while connected. Its earlier readings are discarded and asked
  again, so nothing stale stays on screen.
- A board goes offline. Its blocks and signals become unavailable once Bowties
  notices. A board that loses power without announcing it keeps its readings until
  then; this feature adds no presence checking.
- Bowties holds no copy of a board's configuration. Its blocks and signals are
  unavailable until it is read.
- A detector board answers that it does not know, or does not support being asked.
  Its blocks stay unavailable until a change is reported.
- A board reports none of a signal's aspects as current. The signal is unavailable.
- A Signal LCC doesn't answer when asked about an aspect. The signal is unavailable
  ("no answer") until the board reports an aspect, such as when a train moves or the
  board restarts. Bowties does not ask the board for all its events instead.
- A change is reported while Bowties is still asking. The latest report wins.
- One block is used by several facilities or signals. All show the same state.
- A facility is added or changed while connected. Its blocks and signals are filled
  in without reconnecting.
- A large layout has many blocks and signals. Asking for state does not noticeably
  delay finding boards or reading their configuration.

## Requirements *(mandatory)*

### Functional Requirements

**Block occupancy**

- **FR-001**: Bowties MUST ask for the current state of every block-occupancy channel
  whose events it can find, shortly after the detector board is found.
- **FR-001a**: Bowties MUST find a block's or signal's events in the copy of the
  board's configuration it already holds, saved with the layout or read this session.
  With no copy, the block or signal MUST show as unavailable, and be asked about once
  the configuration is read. Bowties MUST NOT read configuration only to get state.
- **FR-002**: Bowties MUST show each answered block as Occupied or Clear on the
  Channels panel, the Panel card, and the Automatic Block Signals editor and card.
- **FR-003**: Bowties MUST ask again, without a reconnection, when a board joins or
  restarts, and when channels or facilities are added or changed.
- **FR-004**: Later changes MUST continue to update the display.
- **FR-004a**: Bowties MUST NOT ask again only because a board didn't answer. The
  block or signal stays unavailable ("no answer") until the board reports a state,
  or one of the FR-003 cases or a reconnection causes it to be asked again.

**Signal aspects**

- **FR-005**: Each signal of an Automatic Block Signals facility MUST show Stop,
  Approach, Clear or unavailable on the facility card and in the Channels panel.
- **FR-006**: Aspects MUST follow the same asking, updating and clearing rules as
  occupancy (FR-001, FR-001a, FR-003, FR-004, FR-004a, FR-010, FR-011).
- **FR-007**: On the facility card, each signal MUST be drawn as the facility's
  signal type, with the lamps for the reported aspect lit and the aspect named beside
  it. The drawing MUST be turned a quarter turn left or right to match the direction
  its mast is drawn. The aspect name MUST be available to a screen reader, and color
  MUST NOT be the only cue.
- **FR-007a**: An unavailable signal MUST keep its type's shape, with no aspect lit,
  and MUST look different from a signal that is showing an aspect.
- **FR-007b**: The Channels panel MUST name each signal's aspect in text.
- **FR-008**: The track diagram MUST stay readable for every signal type with eight
  signals over four blocks.
- **FR-009**: When reports arrive in turn for the same block or signal, the latest
  MUST win.

**Trust**

- **FR-010**: Bowties MUST never guess a state. When it asks, it MUST accept an answer
  only from the block's or signal's own board. It MUST accept an event report from
  any sender, as the rest of the layout does. A block or signal with neither MUST
  show as unavailable. A lamp is also answered by any board, since other boards
  drive it.
- **FR-011**: Disconnecting MUST clear all live state. A board that goes offline or
  restarts MUST NOT leave earlier readings on screen.
- **FR-012**: A report that doesn't match the signal's current configuration MUST
  show as unavailable. A signal with pending changes keeps showing its aspect while
  its aspect events still match. If the pending changes would alter its appearance,
  such as a new signal type, the aspect is named but no appearance is drawn.
- **FR-013**: The modeler MUST be able to find out why a block or signal is
  unavailable, such as offline, board not found, configuration not read, no answer,
  board doesn't know, or changes not yet written.
- **FR-014**: Asking for state MUST NOT send anything that could change the layout.
- **FR-015**: App and user guide wording MUST describe a reading as the aspect the
  board has selected, never as proof that lamps are lit or wired correctly, or that
  configuration was written correctly. This includes the drawing and its screen
  reader description: they show the appearance expected for that aspect.

### Key Entities

- **Block occupancy**: Whether a block is Occupied, Clear or unavailable, as last
  reported by its detector board, with the reason when unavailable.
- **Signal aspect reading**: The aspect (Stop, Approach, Clear or unavailable) that
  a signal's Signal LCC has selected, as last reported, with the reason when
  unavailable. It is live only and is not saved with the layout.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On a layout with 16 blocks and trains standing still, all blocks on
  responding boards show the correct state within 2 seconds of their board being
  found. For a board whose configuration Bowties doesn't hold yet, the 2 seconds
  starts when the configuration has been read.
- **SC-002**: On the two-signal bench layout, displayed aspects match the physical
  signals for every combination of occupied and clear blocks, both after connecting
  and after a train moves.
- **SC-003**: Restarting a detector or signal board while connected leaves no stale
  reading.
- **SC-004**: No block or signal is ever shown with a state that was neither answered
  by its board nor sent as an event report.
- **SC-005**: Connecting sends no events that could change the layout.
- **SC-006**: For every unavailable block or signal, the modeler can see a reason
  without leaving the screen.

## Assumptions

These answer the proposal's open questions. Where an aspect appears and how Panel
lamps are filled in follow its suggestions and can be changed with
`/speckit.clarify`. How an aspect is drawn (FR-007) replaces its suggestion.

- A signal with pending changes keeps showing its aspect while its aspect events
  still match (FR-012).
- Aspects appear on the facility card and in the Channels panel, but not in the
  editor's diagrams, where a live aspect beside unsaved choices could mislead. The
  editor's diagrams keep their current plain signals.
- Panel lamps (lit or unlit) are filled in on connect only when that comes at no
  extra cost from a block's events.

## Dependencies

- Spec 024 (three-pin signal types and both directions), which is merged.
- A Signal LCC answers a direct question about an aspect. Bench-tested on rev-C7c; see
  the [proposal](live-block-and-signal-state-proposal.md#evidence).
- Detector boards are allowed to answer that they don't know, so some may not support
  filling in state.

## Delivery Order

1. Block occupancy on connect (Story 1).
2. Signal aspects on the track diagram with the trust rules (Stories 2 and 3).
