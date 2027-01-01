# tower-bench

Developer tool that bench-tests the generated APB program on a real Tower LCC+Q
and compares what the board does with the simulator.

It loads the program into the Tower, sends block occupancy events (or watches a
person run trains over the real detectors), records the Tower's eastward and
westward permission outputs, and judges the record against `TowerSim` from
`bowties-core`. The scenarios are those in
`specs/026-tower-apb-logic/quickstart.md`.

## The connection

The bench connects the way the saved layout says to, or to `--port` in its
place. The port it uses must be free: close Bowties, and anything else holding
that port. JMRI can stay open on an adapter of its own.

## What it writes

To the Tower named in the layout, and only for `run`, `trains` and `restore`:

- the text of the Logic groups,
- the True and False events of the Logic inputs for the blocks,
- then Update Complete and a reboot.

Everything it replaces is saved first, in
`temp/tower-bench/tower-<node id>.backup.yaml` under the repository root. A
backup already there is kept, so `restore` returns to the settings from before
the first run. After `restore` the file is renamed and the next run saves
afresh.

It never factory-resets a node, never writes to any other node and never changes
the layout folder. It does send block events on the bus, so anything else that
listens for them will react in `trains`. In `run` it sends the events the
Tower's Logic inputs already held, and refuses any that the layout uses
elsewhere.

Before writing it checks that the events the Tower sends itself are still the
ones in the layout. If they are not, capture the layout again.

## Build

```powershell
cargo build --release --manifest-path tools/tower-bench/Cargo.toml
```

The commands below are run from the repository root.

## Usage

### See whether the Tower holds the program

Only reads.

```powershell
cargo run --release --manifest-path tools/tower-bench/Cargo.toml -- --layout "<layout folder>" check
```

### Run the scripted scenarios

No trains needed. Loads the program if needed, runs every scripted scenario,
then loads the program split over more Logic groups and runs scenarios 1 and 6
again (that is scenario 10).

```powershell
cargo run --release --manifest-path tools/tower-bench/Cargo.toml -- --layout "<layout folder>" run
cargo run --release --manifest-path tools/tower-bench/Cargo.toml -- --layout "<layout folder>" run --only 1,6
```

### Run the tests with real trains

Loads the detectors' events into the Logic inputs, then says what to do and
waits for the bus to show it was done.

| Test | What happens |
|---|---|
| T1 | A train runs eastbound through the section |
| T2 | A train runs westbound through the section |
| 8a | Bus power is cut with a train in the section |
| 8b | The train is taken off while the power is off |
| 8c | A train is put into the empty section while the power is off |

```powershell
cargo run --release --manifest-path tools/tower-bench/Cargo.toml -- --layout "<layout folder>" trains
cargo run --release --manifest-path tools/tower-bench/Cargo.toml -- --layout "<layout folder>" trains --only T1,8a
```

For the power cut tests the adapter the bench uses must keep working while the
bus power is off. If the connection fails the bench says so and stops.

### Put the old settings back

```powershell
cargo run --release --manifest-path tools/tower-bench/Cargo.toml -- --layout "<layout folder>" restore
```

### Options

| Option | Meaning |
|---|---|
| `--layout <folder>` | Saved layout folder. Required. |
| `--connection <name>` | Which saved connection, if there are several. |
| `--port <COMx>` | Serial port to use in place of the saved one. |
| `--tower <node id>` | Which Tower, if the layout has several. |
| `--blocks <n>` | Blocks in the section, 2 to 8. Default 4. |
| `--out <folder>` | Backups and reports. Default `temp/tower-bench`. |

Use the same `--out` for `restore` as for the run. If a run is interrupted, the
backup is already on disk and `restore` still works.

## Reading the results

Each `run` or `trains` makes a folder in `--out` named by the date and time,
with:

- `results.md`: a row for each scenario with its result and the permission
  events seen, then the differences for those that failed.
- `frames.log`: the frames of each scenario with their times, naming those the
  bench knows.

| Result | Meaning |
|---|---|
| Pass | The board did what the simulator does, and the record shows the scenario happened. |
| Fail | The board and the simulator differ. |
| Inconclusive | The timing was such that both may rightly differ. Tried three times. |
| Not proven | The record does not show that the scenario happened, so nothing is concluded. The note says why. |

The exit code is 0 only if everything passed, or for `check` if the Tower holds
the program.
