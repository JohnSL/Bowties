# Feature Specification: Tower LCC+Q Logic, Proven With APB

**Feature Branch**: `026-tower-apb-logic`  
**Created**: 2026-12-27  
**Status**: Complete (2027-01-01); see [slices.md](slices.md) and the [bench record](bench-record.md)  
**Input**: [Tower LCC+Q Logic, Starting with APB: Feature Proposal](tower-stl-logic-proposal.md),
its stages 1 and 2. Part of [Layout Logic: One Model, Several Places to Run](layout-logic-direction.md).

## Overview

Bowties facilities need logic that the Signal LCC can't comfortably do alone. The Tower
LCC+Q can run it, but its programs are written in STL (Statement List), which is hard to
learn and easy to get wrong.

The first use is Absolute Permissive Block (APB) signaling on single track between two
sidings. With two-direction Automatic Block Signals alone, a train can enter at one end
while the signal at the other end still shows Clear or Approach to an opposing train. APB
holds every opposing signal at Stop until the section is clear.

This feature delivers the logic and proves it, not the in-app setup. Bowties can produce the
APB program for a section, show by simulation that it follows the rules, and the program is
proven on a real Tower by pasting it in with JMRI. Making signals obey the result, and
choosing coordination in Bowties, come in a later feature.

The simulation is how the program is checked before it reaches a board. It is a tool for
building and testing Bowties, not something a modeler uses.

### Running logic in Bowties

Bowties is also meant to run this logic itself, so that it can provide signaling without a
Tower LCC+Q, and later without Signal LCC boards, using another board that can drive LEDs.
That is the next step in the [layout logic direction](layout-logic-direction.md) and needs
its own spec. It is why the logic here is described apart from the Tower and can run by
itself (FR-001 and FR-002).

### Terms

- **Section**: the detected blocks of single track between two sidings, in west-to-east
  order. The first and last are its **end blocks**.
- **Held**: a condition the logic publishes, one for each direction. A held direction means
  its signals must show Stop. "Not held" means the Automatic Block Signals rules decide.
  It is published the other way round, as **Eastward permitted** and **Westward permitted**,
  so that false is the restrictive value. A direction is permitted exactly when it is not held.
- **Release delay**: how long every block must stay clear before the section is released.
- **Logic program**: the STL text the Tower runs.

### States of a section

| State | Meaning | Eastward | Westward |
|---|---|---|---|
| Holding | Direction not known | Held | Held |
| Free | Section clear | Not held | Not held |
| Eastward | A train entered from the west | Not held | Held |
| Westward | A train entered from the east | Held | Not held |

| From | When | To |
|---|---|---|
| Start-up | Always | Holding |
| Holding, Eastward or Westward | Every block has been clear for the release delay | Free |
| Free | Only the west end block becomes occupied | Eastward |
| Free | Only the east end block becomes occupied | Westward |
| Free | Anything else becomes occupied | Holding |

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Opposing trains are held (Priority: P1)

A modeler has a section of two or more detected blocks. When a train enters a clear section,
the logic records its direction and holds the opposite one until the section is clear again.

**Why this priority**: Preventing two trains from meeting between sidings is the whole
purpose of APB.

**Independent Test**: Run the logic for a section against a sequence of block occupancy
changes and check the two held conditions after each change.

**Acceptance Scenarios**:

1. **Given** a clear section in Free, **When** the west end block becomes occupied, **Then**
   westward is held and eastward is not.
2. **Given** a clear section in Free, **When** the east end block becomes occupied, **Then**
   eastward is held and westward is not.
3. **Given** an eastbound train in the section, **When** it moves from block to block and a
   second train follows it in from the west, **Then** westward stays held and eastward is
   never held.
4. **Given** a train in the section, **When** every block clears for less than the release
   delay, **Then** the direction is unchanged.
5. **Given** a train in the section, **When** it leaves, or backs out, and every block stays
   clear for the release delay, **Then** neither direction is held.
6. **Given** a train that reverses inside the section, **When** it starts back, **Then** its
   new direction stays held until the section clears.

---

### User Story 2 - Unknown means held (Priority: P2)

When the logic can't know which way a train is going, such as after a power cut, it holds
both directions until the section is clear.

**Why this priority**: A direction remembered or guessed wrongly could give a proceed signal
into an occupied section.

**Independent Test**: Restart the logic with blocks occupied and clear, and occupy blocks in
ways that don't identify a direction.

**Acceptance Scenarios**:

1. **Given** a restart with any block occupied, **When** the logic runs, **Then** both
   directions stay held until the section has been clear for the release delay.
2. **Given** a restart with the section clear, **When** the release delay passes, **Then**
   neither direction is held, with no action from the modeler.
3. **Given** a clear section in Free, **When** both end blocks become occupied together, or a
   middle block becomes occupied first, **Then** both directions are held.
4. **Given** a restart with a detector that has never reported, **When** the release delay
   passes, **Then** both directions stay held.

---

### User Story 3 - The program works on a real Tower (Priority: P3)

A modeler or developer takes the program Bowties produced, enters it and its events into a
Tower with JMRI, reboots the board, and watches the held conditions follow the trains as the
simulation predicted.

**Why this priority**: The simulation can misunderstand STL in the same way the program
generator does. Only a real Tower can show that the program is right, and no later work
should start until it has.

**Independent Test**: With a Tower listening to the block detector events of a four-block
layout, run the agreed scenarios and
compare the events seen on the bus with the simulated results.

**Acceptance Scenarios**:

1. **Given** the program for a four-block section entered into a Tower, **When** the board
   reboots, **Then** it reports that the program compiled without errors.
2. **Given** the running program, **When** a train passes in each direction, follows another,
   backs out, and enters at both ends, **Then** the held events match the simulation.
3. **Given** a power cut or a reboot, **When** trains are moved, added or removed while the
   board is off, **Then** the Tower settles to the held conditions the simulation predicts.
4. **Given** a difference between the Tower and the simulation, **When** it is found, **Then**
   it is recorded and resolved, or the approach is reconsidered, before later work starts.

### Edge Cases

- A section with only one block is rejected. Direction comes from which end is occupied first.
- Detection drops briefly for a standing or moving train: the release delay covers it.
- Cars left in the section keep its direction set.
- Trains entering at both ends together put the section in Holding. Both already had a
  proceed signal, so APB can't prevent this.
- A program that would not fit on the Tower is reported as not fitting. It is never cut short.
- The Tower announces its saved outputs before the program corrects them, so the first
  announcement after start-up can be out of date. The bench proof records how long this lasts.
- A block never heard from counts as occupied and must not release the section.
- Holding at start-up is best effort. The Tower remembers each block's last state, so a
  detector that is silent at start-up counts as whatever it last reported, which may be
  clear. A detector that answers replaces the remembered state.
- Undetected track in a section could release it with a train still there. Every part of a
  section must be detected.

## Requirements *(mandatory)*

### Functional Requirements

**Logic**

- **FR-001**: Bowties MUST describe logic as named inputs and outputs, conditions, stored
  states and on-delay timers, with nothing in the description specific to the Tower.
- **FR-002**: The described logic MUST be able to run by itself, without a Tower.
- **FR-003**: Bowties MUST produce APB logic for one section of two or more detected blocks,
  following the state and transition tables above.
- **FR-004**: The APB logic MUST publish "Eastward permitted" and "Westward permitted", true
  exactly when that direction is not held, each with its
  own true and false events.
- **FR-005**: Every stored state MUST start at its safe value, so that both directions are
  held until the section is known to be clear.
- **FR-006**: Only needs of APB may add capability to the logic description.
- **FR-015**: Each APB input MUST be true only when its block is known to be clear.
- **FR-016**: The APB results MUST NOT depend on how often the logic is evaluated.

**Tower program**

- **FR-007**: Bowties MUST produce a Tower logic program from the described logic, including
  which inputs, outputs, stored bits and timers it uses.
- **FR-008**: A program too long for one Logic group MUST be split across groups, and Bowties
  MUST report when it does not fit on the board.
- **FR-009**: A produced program MUST set every output and stored state on every cycle, and
  MUST NOT use set, reset, edge detection or jumps, whose behavior on the Tower is not
  confirmed or not needed.
- **FR-010**: Names and explanations MUST NOT take up program space on the board.

**Proof**

- **FR-011**: A produced program MUST be able to run in a simulation, including delays and
  restarts.
- **FR-012**: Automated checks MUST run the described logic and the produced program with the
  same inputs and require the same outputs.
- **FR-013**: The information needed to enter the program into a Tower with JMRI (program
  text, input and output events, and addresses) MUST be available.
- **FR-014**: The bench results MUST be recorded, including what the Tower takes an input to
  be when its detector is off, compile success, how long the
  Tower takes to learn its inputs at start-up, and whether stored bits are off after both a
  reboot and a power cut.

### Key Entities

- **Section**: an ordered list of two or more detected blocks, with a release delay.
- **Automaton** (the logic description): named inputs, outputs, conditions, stored states
  and timers.
- **Permission**: one per direction of a section, with a true and a false event. False means
  the direction is held.
- **Tower program**: the program text for one or more Logic groups, and the addresses and
  events it relies on.
- **Bench record**: what a real Tower did for each agreed scenario.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For a three-block section, every reachable state and every combination of block
  inputs gives the same outputs from the logic description and the produced program.
- **SC-002**: In all of those cases, both directions are never set at once, and no direction
  opposing a train that entered a clear section is ever left not held while the section is
  occupied.
- **SC-003**: A clear section is released in every case once the release delay has passed.
- **SC-004**: The produced program compiles on a Tower with no errors.
- **SC-005**: The Tower and the simulation agree in all of: a train in each direction, a
  following train, a train that backs out, trains entering at both ends, and a power cut with
  a train moved, added or removed.
- **SC-006**: A person can enter the program into a Tower and run it without writing or
  changing any STL.

## Out of Scope

Left for a later feature (stages 3 and 4 of the proposal):

- Making section signals show Stop while their direction is held.
- Choosing coordination and a Tower in Bowties, writing the program on Save, rebooting the
  board and reporting the compile result.
- Protecting an existing Tower program from being overwritten.

Left for its own spec:

- Running logic in Bowties while connected to a layout, to replace a Tower and later a
  Signal LCC.

Possible later addition:

- Previewing in Bowties how signaling would behave before writing to any board.

Not planned here:

- A language for modelers to write their own logic, and its editor.
- Interlocking, CTC, approach locking, time locking and approach lighting.
- Turnouts within a section.
- Editing or importing STL the modeler wrote.
- Showing a section's live direction.

## Assumptions

- At start-up with a train in the section, both directions are held until it clears, as far
  as the detectors answer (best effort). A saved direction would be wrong if the train was
  moved.
- A clear section holds neither direction, so block signals alone decide, usually Clear.
- The release delay is fixed, not set by the modeler. It is about 5 seconds (a Tower counts
  whole seconds, so it runs 4 to 5 s). It starts at 5 seconds and is confirmed
  or raised from the bench measurement.
- The Tower used for the bench proof has no program that needs to be kept.
- The example program in the proposal has passed a throwaway simulation but has never been
  compiled or run on a Tower. It is evidence of size and shape, not a required output.
- The [Q STL Debugger](https://qdebugger.layoutcommand.store/), a web simulator for the Tower
  LCC+Q's STL, is a second reading of how the instructions behave and a way to check a
  program by hand. It is not proof of what a Tower does, and its code is not copied.

## Dependencies

- A Tower LCC+Q (the earlier bench test used v1.15), JMRI, and a layout with four detected
  blocks on real nodes for the bench proof. The Tower needs no detector wiring of its own.
- Spec 025 (live block and signal state) is not needed.
- Spec 024 (two-direction Automatic Block Signals) is already merged; the later signal work
  builds on it.
