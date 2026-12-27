# Tower LCC+Q Logic, Starting with APB: Feature Proposal

Status: **proposed input for `speckit.specify`** (2026-12-26).
Can start now: the logic engine (stages 1 and 2).
Start after Spec 024 (three-pin signal types and both directions) is merged: anything
that changes Automatic Block Signals (stages 3 and 4).
Part of: [Layout Logic: One Model, Several Places to Run](layout-logic-direction.md), as its
first step.

This is the input to the spec. Where it differs from [plan.md](plan.md), the plan wins: the
"logic model" is now the **automaton**, APB inputs mean "block clear" (not occupied), the
outputs are "permitted" (not "held"), and the example program below is superseded.

## Purpose

Let Bowties generate logic for the Tower LCC+Q, so that signaling the Signal LCC can't
comfortably do alone is ready when we need it. The Tower runs programs written in STL
(Statement List), a low-level language that is hard to learn and easy to get wrong.
Modelers should get the behavior without seeing STL.

The first use is Absolute Permissive Block (APB) signaling on single track. It is small,
needs stored state, and builds directly on two-direction Automatic Block Signals.

## User Problem

With two-direction Automatic Block Signals, each signal looks only at its own blocks and
the next signal. On single track between two sidings, an eastbound train can enter at one
end while the signal at the other end still shows Clear or Approach to a westbound train.
The two trains then meet between sidings.

APB prevents this. When a train enters the section, every signal for the opposite
direction in that section goes to Stop until the section is clear. Trains following in the
same direction still get normal block signals.

Building this today means designing latches by hand and writing STL or a chain of
Signal LCC conditionals.

## Proposed Capability

A modeler who signals both directions chooses **Coordinate traffic through the
single-track section**, the option already described in the
[signaling design decisions](../proposals/signaling-ux/design-decisions.md) (2026-11-01). They pick the
Tower LCC+Q that will run the logic. Bowties does the rest.

- A train entering a clear section sets the direction. Opposing signals show Stop.
- A second train following the first gets normal Stop, Approach and Clear.
- The section is released only when all its blocks have been clear for a short time.
- After a power cut, a section that is clear returns to normal by itself. A section with a
  train in it holds every signal into and within it at Stop until it clears.

## Key Decision: The Tower Holds Signals, the Signal LCC Still Chooses Aspects

The Tower keeps track of the section's direction and publishes two conditions, each with a
true and a false event:

- **Eastward held**
- **Westward held**

Each signal in the section treats "my direction is held" as one more reason to show Stop.
Everything else about the signal stays as it is.

This fits what Bowties already does. A signal that protects several blocks has one Stop
rung for each block, driven by that block's occupied and clear events. A held condition has
the same shape: an event pair that means Stop.

| | Tower holds, Signal LCC chooses (**recommended**) | Tower chooses every aspect |
|---|---|---|
| Aspect rules | Stay in one place, the existing compiler | Written twice, once for each board |
| Tower program | One group for a three-block section | Grows with every signal |
| Signal LCC cost | One more Logic slot for each signal | None, but its aspect logic must be removed |
| Signal LCC restarts alone | It asks for the held state, as it does for blocks | The Tower sends an aspect only when it changes, so recovery is unproven |
| Tower goes offline | Block signals keep working with the last held state | Signals stop changing |

Also considered: keeping the direction in Signal LCC conditionals, with no Tower. The board
has the parts for it, but its variables are saved through a power cut, so an old direction
could return. The logic would also use up slots on a board that has only 32.

This decision is for signals on a Signal LCC. Signals on boards that can't choose aspects
would need the aspect rules in the shared logic model. That is a later step in the
[layout logic direction](layout-logic-direction.md).

## APB Rules

### Terms

- **Section**: the detected blocks of single track between two sidings, in west-to-east
  order. The first and last are its **end blocks**.
- **Section signals**: signals whose protected blocks are in the section. The signals at
  each end that admit trains are included. Signals that lead out of the section are not.

### States

| State | Meaning | Eastward signals | Westward signals |
|---|---|---|---|
| Holding | Direction not known | Held | Held |
| Free | Section clear | Normal | Normal |
| Eastward | A train entered from the west | Normal | Held |
| Westward | A train entered from the east | Held | Normal |

"Normal" means the Automatic Block Signals rules decide.

### Changes of state

| From | When | To |
|---|---|---|
| Start-up | Always | Holding |
| Holding, Eastward or Westward | Every block has been clear for the release delay | Free |
| Free | Only the west end block becomes occupied | Eastward |
| Free | Only the east end block becomes occupied | Westward |
| Free | Anything else becomes occupied | Holding |

Consequences worth reviewing:

- **A train that backs out** releases the section once it is clear.
- **A train that reverses inside the section** finds signals in its new direction at Stop
  until the section clears.
- **Cars left in the section** keep the direction set.
- **Trains entering at both ends together** put the section in Holding. Both already had a
  proceed signal, so APB does not prevent this. The modeler or dispatcher must.
- **The release delay** covers brief losses of detection. It must also be longer than the
  Tower takes to learn block states at start-up. Suggested: 5 seconds, subject to that
  measurement.

### Limits

- The section needs at least two detected blocks, because direction comes from which end is
  occupied first. A one-block section doesn't need this: with both directions signaled, a
  train in that block already sets both signals to Stop.
- Every part of the section must be detected. Undetected track could release the section
  with a train still in it.

### Example program

A three-block section. `I0.0` to `I0.2` are the blocks from west to east. `Q0.0` is
"Eastward held" and `Q0.1` is "Westward held". `M0.1`, `M0.2` and `M0.3` are Free, Eastward
and Westward. Holding is all three off, which is how the Tower starts.

```
AN I0.0
AN I0.1
AN I0.2
= M0.0
A M0.0
L W#2#5
SD T0
A(
O M0.2
O(
A M0.1
A I0.0
AN I0.1
AN I0.2
)
)
AN T0
= M0.2
A(
O M0.3
O(
A M0.1
A I0.2
AN I0.0
AN I0.1
)
)
AN T0
= M0.3
A(
O T0
O(
A M0.1
A M0.0
)
)
= M0.1
AN M0.1
AN M0.2
= Q0.0
AN M0.1
AN M0.3
= Q0.1
```

This program was run through a small STL interpreter written for this proposal, covering
every reachable state and every combination of the three inputs. It never set both
directions, never left opposing signals free with a train in the section, and always
released after the delay. **It has not been compiled or run on a Tower.** It is 253
characters, which only just fits one Logic group, so size needs attention from the start.

## The Logic Engine

A self-contained part of `bowties-core` with three pieces:

1. **Logic model**: named inputs and outputs, conditions, stored states and on-delay
   timers. It has nothing specific to the Tower in it, and it can be run by itself. Later
   targets, such as the computer, will use the same model.
2. **STL generator**: turns the model into program text, assigns addresses, splits it
   across Logic groups, and reports when it does not fit.
3. **STL simulator**: runs the generated text in tests, including delays and restarts.

Tests run the model and the generated STL side by side with the same inputs and require the
same outputs. A difference points to a mistake in the generator or the simulator.

APB decides what goes in. Nothing is added because STL supports it.

### Rules for generated programs

- Assign every output and stored state with `=` on every cycle. Do not use set, reset
  (`S`, `R`) or edge detection (`FP`, `FN`) until their behavior is confirmed on hardware.
- Do not use jumps.
- "Off" for every stored state must be its safe meaning, because memory bits start off.
- Give each output's true and false conditions their own event IDs.
- Keep names and explanations in Bowties. Comments on the board use up program space.

## Scope

### In scope

- The logic engine, and APB for one section of two or more detected blocks.
- Choosing the Tower, writing its program and events, rebooting it, and reporting whether
  the program compiled.
- The extra Stop condition on section signals.

### Out of scope

- **A text language for modelers, and its editor.** It could later use the same logic
  model. Its likely purpose is lighting, animation and custom interlocking, so those should
  shape it.
- **Running logic on the computer**, and signals on boards other than the Signal LCC. Stage 1
  runs the model only in tests.
- Interlocking, CTC, approach locking and time locking.
- Approach lighting. The Signal LCC can do this itself.
- Turnouts within the section.
- Editing or importing STL the modeler wrote.
- Showing the section's live direction in Bowties.

## Suggested Delivery Order

| Stage | Result | Depends on |
|---|---|---|
| 1. Engine | The APB program is generated, passes in the simulator and agrees with the model | Nothing |
| 2. Bench proof | The generated program, pasted in with JMRI, sets the held outputs correctly on a Tower | 1 |
| 3. Held signals | Section signals show Stop while their direction is held | 2, Spec 024 |
| 4. In the app | The modeler chooses coordination and a Tower, and Save sets it up | 3 |

Stop after stage 2 and reconsider if the Tower does not behave as the simulator does.

The bench simulator on the `layout-simulator` branch moves trains by driving real detector
inputs. It would suit stages 2 to 4. It does not run STL, so it doesn't replace the
simulator in the engine.

## Success Measures

- Generated programs compile on the Tower without errors.
- The Tower and the simulator agree for a train in each direction, a following train, a
  train that backs out, and trains entering at both ends.
- With a train in the section, no opposing section signal shows anything but Stop, apart
  from the moment it takes the events to arrive.
- After a power cut with the train moved, added or removed, no signal shows Clear or
  Approach into an occupied section, and a clear section returns to normal by itself.
- Restarting any one board leaves the signals correct.
- Bowties never overwrites a Tower program it did not write.

## Questions for `speckit.clarify`

1. **Train in the section at power-up**: hold both directions until it clears, or trust a
   saved direction? *Suggested: hold. A saved direction is wrong if the train was moved.*
2. **Clear section**: should signals at both ends show Clear, or stay at Stop until a train
   approaches? *Suggested: normal block signals, so usually Clear.*
3. **Release delay**: fixed, or set by the modeler? *Suggested: fixed at first.*
4. **Tower with an existing program**: refuse, or use only empty Logic groups and unused
   addresses? *Suggested: refuse at first. All groups run as one program, so shared
   addresses could conflict.*
5. **Tower offline**: is it acceptable for signals to keep using the last held state?
   *Suggested: yes at first, stated in the user guide.*

## Evidence

### Bench test, 2026-12-26

A Tower LCC+Q (v1.15) ran a test program with two block inputs on the Tower and one input
from a Signal LCC. The JMRI monitor log is `temp/monitorLog STL Testing.txt`, which is not
in the repository. It has no timestamps.

| Observation | Result |
|---|---|
| Tower restarts (four times) | It asked for the state of every input in use, including the one on the Signal LCC, and got answers |
| Train placed in B1 while the bus was off | After power-up, the outputs that depend on B1 turned on |
| Bus power cycled, nothing moved | An output that was on was announced as on, then turned off. It followed a memory bit, so outputs appear to be saved and memory bits do not |
| Start-up order | The Tower announces its saved outputs before the program corrects them, so the first announcement can be out of date |

The memory result comes from one power cycle.

### Another simulator

The [Q STL Debugger](https://qdebugger.layoutcommand.store/) is a web simulator for the Tower
LCC+Q's STL. Its code was read, not run, on 2026-12-27.

- It was written independently, so it can show mistakes our generator and simulator share.
- It applies `S` and `R` on every cycle where the condition is true, which disagrees with the
  rev-d manual below.
- Its help gives two different program size limits.
- Nothing was found in it about events, saved outputs or start-up order.
- No license was found for its own code, so none of it is copied.

### Documentation

- **Capacity** (v1.15 CDI): 16 Logic groups of 256 characters, 128 inputs, 128 outputs and
  16 track circuits each way. The manual adds 128 memory bits and 64 timers.
- **Execution** (Tower LCC+Q manual rev-d, for firmware 1.10): the program runs every
  20 ms, outputs send events only when they change, and jumps go forward only.
- **Compiling**: the board compiles the program when it boots. It sends a success or error
  event and reports the first three errors.
- **Saved state**: the manual says the board "automatically saves input/output and logic
  states during power down". The bench result suggests this does not include memory bits.
- **Set and reset**: rev-d says they act only when the logic result first changes. Standard
  Siemens STL acts on every cycle.

### Not yet tested

Needed for stage 2:

- That the example program compiles, including its nested parentheses.
- How long the Tower takes to learn its inputs at start-up, which sets the shortest safe
  release delay. This needs a log with timestamps.
- That memory bits are off after a reboot from JMRI, as well as after a power cut.

Needed for stage 3:

- That a Signal LCC restarting alone recovers the held state from the Tower.

## Notes for Planning

These are starting points, not decisions.

### Where it fits

- `bowties-core/src/signaling/compiler.rs` writes one Stop rung for each protected block
  from its occupancy events. The held condition could be one more. Spec 024 is changing
  this area, so recheck it after that merges.
- `logic_placement.rs` (ADR-0020) already handles groups that change length.
- Spec 024 adds the second direction. The section should use its two signal chains, not
  describe direction separately.
- The Tower program, inputs and outputs are ordinary CDI values, so they should go through
  the draft layer and Save (ADR-0012). The reboot and compile result are new steps.
- Which board and addresses a facility uses needs a record, as ADR-0020 does for Signal LCC
  Logic. This probably needs its own ADR.

### Risks

- **Program size.** One three-block section nearly fills a group. Shorter generated text or
  splitting across groups is needed for longer sections.
- **The simulator could misunderstand STL in the same way as the generator.** Comparing with
  the model won't reveal that. Only stage 2 can, so it comes before any app work.
- **Logic slots.** Each section signal needs one more of the Signal LCC's 32.
- **Building too much.** The engine has no user until stage 4. Keeping APB as its only case
  limits what could be wasted.
