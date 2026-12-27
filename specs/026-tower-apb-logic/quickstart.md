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

## Enter it into a Tower

The Tower must have no program you need to keep.

1. Open the Tower in JMRI's configuration window.
2. In **Conditionals**, paste each group's text into **MultiLine**, and empty the other
   groups. Write.
3. In **Logic Inputs**, enter each block's **clear** event as True and **occupied** event as
   False, so that a block not heard from counts as occupied.
4. In **Logic Outputs**, note the True and False events of `Q0.0` (eastward permitted) and
   `Q0.1` (westward permitted).
5. Reboot the board from JMRI. In **Syntax Messages**, refresh and confirm no errors.

## Bench scenarios

Record a timestamped JMRI monitor log. Blocks are 1 (west), 2 and 3 (east). Wait longer
than the release delay between scenarios. E and W are the permission outputs; false means held. The entry sheet
prints each scenario with the results the simulator expects.

| # | Scenario |
|---|---|
| 1 | Eastbound train: 1, 1+2, 2, 2+3, 3, clear |
| 2 | Westbound train: 3, 3+2, 2, 2+1, 1, clear |
| 3 | Following train: a second train enters block 1 while the first is in 3 |
| 4 | Backing out: 1, 1+2, 1, clear |
| 5 | Reversing inside: 1, 2, then back to 1 |
| 6 | Both ends together; and block 2 first |
| 7 | All clear for less than the delay, then occupied again |
| 8 | Power cut, then: a train left in place, one removed, one added |
| 9 | Reboot from JMRI with a train in the section |
| 10 | Scenarios 1 and 6 with the program split over two groups |
| 11 | Power up with one detector's board off: both directions stay held (both outputs false) |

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
