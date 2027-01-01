# ADR-0022: An automaton is the shared form for layout logic

**Status**: Accepted
**Date**: 2026-12-27
**Related**: [ADR-0020](0020-board-logic-placement.md)

## Context

Some facility logic, starting with Absolute Permissive Block, is more than a
Signal LCC can comfortably do. The Tower LCC+Q can run it in STL, and Bowties
is meant to run the same logic itself later. Writing the logic as STL would
tie it to one board's language and scan cycle.

## Decision

- **Logic is described as an automaton** (`bowties-core/src/automaton`): named
  inputs, named outputs and ordered steps over boolean states and on-delay
  timers. It can run by itself. STL is only an output of one target
  (`automaton/tower`).
- **Dependencies point one way.** Policy (`signaling/apb`) builds an
  automaton and targets consume it. Neither knows about the other.
- **Evaluation rate is not part of an automaton's meaning.** The caller chooses
  the rate and delays are durations. Board limits are reported by the target.
- **False is the restrictive reading** of every input and published output, so
  what has not been heard from, or never ran, can't permit anything. APB
  therefore takes "block clear" and publishes "direction permitted".
- **The STL simulator shares no evaluation code** with the automaton or the
  generator, so that agreement between them is evidence.
- **[ADR-0020](0020-board-logic-placement.md) covers only Signal LCC `Logic`.**
  It does not govern Tower Logic groups.

## Left open for later specs

- Rate-dependent behavior such as blinking (preferably explicit timers).
- How an event-driven target learns that a timer is due.
- A real "unknown" input value.
- The saved map from automaton names to addresses and events.
- What a Signal LCC assumes before it has heard either permission event, to be
  tested on the bench with the later signal feature.

## Invariants

- `automaton/model.rs` holds no scan period, address, event ID or STL
  (audit: grep it for `signaling`, `tower`, `SCAN`).
- `signaling/apb.rs` does not import `automaton::tower`, and `automaton/tower`
  does not import `signaling`.
- `automaton/tower/simulator.rs` imports nothing from `automaton/model.rs` or
  the generator.

## 2026-12-27 extension: a Tower remembers its inputs

The bench showed that a Tower LCC+Q restores each Logic input's last value after a reboot
and a power cut. "False is the restrictive reading" therefore covers only what has never
been heard from. Holding at start-up is best effort: a detector that is silent then counts
as its last state. Accepted, with no change to the generator. The automaton and simulator
still start every input false. Evidence: `specs/026-tower-apb-logic/bench-record.md`.

## 2027-01-01 extension: proven on a real Tower

Every bench scenario matched the simulator, with faked occupancy and with real trains and
power cuts, whole and split over two Logic groups. The approach stands.

For later consumers of a Tower's outputs: after a restart the Tower announces its saved
outputs before the program corrects them about 0.8 s later. "False is restrictive" does
not cover this. The signal feature must decide how signals treat it. See
[Tower LCC+Q Logic](../../hardware/tower-lcc-q/README.md).
