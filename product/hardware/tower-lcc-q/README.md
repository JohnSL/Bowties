# Tower LCC+Q Logic: Observed Behavior

What a real RR-CirKits **Tower LCC+Q** (firmware v1.15) does when it runs STL programs, as far
as Bowties has tested it. Board limits are constants in
`bowties-core/src/automaton/tower/mod.rs`.

Each statement comes from the Spec 026 [bench record](../../../specs/026-tower-apb-logic/bench-record.md)
unless it says otherwise. Add only what was seen on a board or is in the manual, and say which.

## Restarts

| What | Behavior |
|---|---|
| Logic inputs | The last value is kept through a reboot and a power cut. A detector that answers replaces it |
| Logic outputs | The last value is kept and announced before the program corrects it |
| Memory bits | Not kept. Seen after reboots, and after one power cut |
| Detectors wired to the Tower | Real states reported within 0.2 s of Initialization Complete |

**An output can be wrong for about a second after a restart.** The saved value was announced 0.2
to 0.3 s after Initialization Complete and corrected about 0.8 s after that. For APB this means
"permitted" can be announced with a train in the section. Anything that acts on a Tower
output has to allow for it.

**A silent detector counts as its last state**, which may be clear. Holding at start-up is
therefore best effort (ADR-0022).

## Running programs

- Programs split over two Logic groups behave like the same program in one group.
- An `SD` timer set with `W#2#5` runs 4 to 5 s, because the Tower counts whole seconds and the first
  can be partial.
- An output event is sent only when the output changes. The Tower answers Identify Producer
  with the current state.

## Loading a program over the bus

`tools/tower-bench` does this in the following order, and it works:

1. Write the Logic group texts and the Logic input events, and read them back.
2. Send Update Complete, then reboot the board. The program is compiled as it starts.
3. Wait for the Build Successful or Syntax Error event. Syntax messages can be read from the
   board's configuration.
