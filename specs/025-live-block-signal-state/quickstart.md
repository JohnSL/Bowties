# Quickstart: Checking Live Block and Signal State

Bench layout: `2026-12-25 ABS 3-LED` (Tower LCC+Q detector, Signal LCC; signal 10
protects B1, signal 20 protects B2). Keep JMRI's LCC monitor open.

## Occupancy (Story 1)

1. Put a train in B1, leave B2 empty, then connect. B1 shows Occupied and B2 Clear
   on the Channels panel, Panel card and Block Signals card and editor.
2. In the monitor, confirm Bowties sent only Identify Producer for state: no event
   reports.
3. Restart the detector. Blocks become unavailable, then fill in again.
4. Disconnect and reconnect. State clears, then returns.

## Aspects (Story 2)

| Occupied | Signal 10 | Signal 20 |
|---|---|---|
| B1 | Stop | Clear |
| B2 | Approach | Stop |

Check every combination of B1 and B2, both after connecting and after moving the
train, against the physical signals. Restart the Signal LCC and confirm the last
reported aspect is the one shown.

## Trust (Story 3)

Make each reason appear and read it on screen: not connected, board not found,
configuration not read, no answer, changes not yet written. Change the signal type
without writing it: the aspect is named and no lamps are drawn.
