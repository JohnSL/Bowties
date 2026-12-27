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
For scenario 10, add a byte budget per Logic group to split it: `--example tower_apb -- 4 150`.

## Enter it into a Tower

Follow [bench-record.md](bench-record.md#enter-the-program). It has the entry steps, how to
send events from JMRI, and both test passes (faked occupancy, then real detectors).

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
| 11 | Reboot the Tower with one detector's node off: the remembered state of that block is used |

## Also record

- Compile success (SC-004).
- Time from power-up until the Tower has learned every input. If it is near or over 5 s, the
  release delay must be raised.
- How long the out-of-date output announcement lasts at start-up.
- Whether memory bits are off after both a reboot and a power cut.
- What the Tower uses for a detector that does not answer. It remembers the last state
  (accepted as best effort).

Results go in `specs/026-tower-apb-logic/bench-record.md`. Any difference from the simulator
is resolved there before later work starts.
