# Quickstart: check and bench-test the APB program

## Automated checks

From the repository root:

```powershell
cargo test --manifest-path bowties-core/Cargo.toml
```

## Print the entry sheet

```powershell
cargo run --manifest-path bowties-core/Cargo.toml --example tower_apb
```

For the four-block bench layout, add the block count: `--example tower_apb -- 4`.

## Enter it into a Tower

The Tower must have no program you need to keep. It only listens to events, so the layout's
wiring and Automatic Block Signals stay as they are.

Test in two passes:

1. **Faked occupancy**: enter made-up event IDs in step 3 and send them from JMRI. This gives
   exact control of the awkward cases. Nothing answers for them after a reboot, so send each
   block's clear event yourself.
2. **Real detectors**: enter each block detector's own events and run trains. Only this pass
   shows what the Tower learns at start-up.

1. Open the Tower in JMRI's configuration window.
2. In **Conditionals**, paste each group's text into **MultiLine**, and empty the other
   groups. Write.
3. In **Logic Inputs**, enter each block's **clear** event as True and **occupied** event as
   False, so that a block not heard from counts as occupied.
4. In **Logic Outputs**, note the True and False events of `Q0.0` (eastward permitted) and
   `Q0.1` (westward permitted).
5. Reboot the board from JMRI. In **Syntax Messages**, refresh and confirm no errors.

## Bench scenarios

Record a timestamped JMRI monitor log. Blocks are numbered from 1 (west) to N (east); N is 4
on the bench layout. Wait longer
than the release delay between scenarios. E and W are the permission outputs; false means held. The entry sheet
prints each scenario with the results the simulator expects.

| # | Scenario |
|---|---|
| 1 | Eastbound train: 1, 1+2, 2, and so on to N, clear |
| 2 | Westbound train: N, N+(N−1), N−1, and so on to 1, clear |
| 3 | Following train: a second train enters block 1 while the first is in N |
| 4 | Backing out: 1, 1+2, 1, clear |
| 5 | Reversing inside: 1, 2, then back to 1 |
| 6 | Both ends together; and a middle block first |
| 7 | All clear for less than the delay, then occupied again |
| 8 | Tower power cut, then: a train left in place, one removed, one added |
| 9 | Reboot from JMRI with a train in the section |
| 10 | Scenarios 1 and 6 with the program split over two groups |
| 11 | Reboot the Tower with one detector's node off: both directions stay held (both outputs false) |

## Also record

- Compile success (SC-004).
- Time from power-up until the Tower has learned every input. If it is near or over 5 s, the
  release delay must be raised.
- How long the out-of-date output announcement lasts at start-up.
- Whether memory bits are off after both a reboot and a power cut.
- Whether the Tower restores a saved input value when the detector does not answer. A
  restored "clear" would defeat the safe default.

Results go in `specs/026-tower-apb-logic/bench-record.md`. Any difference from the simulator
is resolved there before later work starts.
