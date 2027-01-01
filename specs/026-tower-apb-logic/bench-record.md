# Bench Record: APB on a Tower LCC+Q

Expected results were written before the run, from the [spec's state table](spec.md#states-of-a-section).

## Bench runner results (2026-12-28 and 2027-01-01)

**Every scenario passed.** The Tower behaved as the simulator predicts.

Run with [`tools/tower-bench`](../../tools/tower-bench/README.md) on the same Tower and four
blocks. The sections after this one are the earlier run by hand.

**Faked occupancy** (`run`): 11 of 11 passed. That is scenarios 1 to 7, 9 and 11, and
scenario 10 (1 and 6 again with the program split over two Logic groups).

**Real detectors** (`trains`):

| Test | Result | Seen |
|---|---|---|
| T1 Eastbound train | Pass (2027-01-01) | W false as block 1 was occupied; W true 4.9 s after block 4 cleared; E never false |
| T2 Westbound train | Pass | E false as block 4 was occupied; E true 4.5 s after block 1 cleared; W never false |
| 8a Power cut, train left in place | Pass | E and W stayed false |
| 8b Power cut, train removed | Pass (2027-01-01) | E and W false at power-up; both true 6.1 s after Initialization Complete |
| 8c Power cut, train added | Pass | Saved E and W true announced, both false 0.8 s later |

T1 and 8b were first tried on 2026-12-28, when neither test was carried out as asked (the section
was not empty for T1, and no train was detected before the cut for 8b).

Times after Initialization Complete:

| What | Seen |
|---|---|
| Program compiled | Yes, whole and split |
| Real detector states reported after a power cut | 0.16 to 0.18 s |
| Saved outputs announced | 0.2 to 0.3 s |
| Out-of-date output corrected | 1.1 s, which is 0.8 s after it was announced (reboot and power cut) |
| Release after a reboot with every remembered block clear | 6.1 s, which is 5.0 s after the correction |
| Memory bits after a reboot | Not restored: the eastward bit was on, and E went false (scenario 9) |
| Memory bits after a power cut | Not restored, from one power cycle on 2026-12-26 ([evidence](tower-stl-logic-proposal.md#bench-test-2026-12-26)). The runner's tests do not show it, as none cuts the power with a direction established |

For that 0.8 s the Tower announces both directions as permitted with a train in the section.
The spec accepts this for the program. Anything that later acts on the permissions, such as
signals, has to allow for it.

## Result of the run by hand

Closed on 2026-12-27. Faked occupancy and one real detector (block 1, wired to the Tower)
behaved as expected apart from the differences below. Not run: power cut with a real
detector, and the four-real-detector steps.

## Setup

| Item | Value |
|---|---|
| Date | 2026-12-27 |
| Tower firmware | v1.15 |
| JMRI version | |

## Enter the program

The Tower must have no program you need to keep. It only listens to events, so the layout's
wiring and Automatic Block Signals stay as they are.

1. From the repository root, print the program and addresses:

   ```powershell
   cargo run --manifest-path bowties-core/Cargo.toml --example tower_apb -- 4
   ```

2. Open the Tower in JMRI's configuration window.
3. In **Conditionals**, paste each group's text into **MultiLine**, and empty the other
   groups. Write.
4. Leave **Logic Inputs** as they are for Pass 1. Inputs `I0.0` to `I0.3` are blocks 1 (west)
   to 4 (east).
5. In **Logic Outputs**, note the True and False events of `Q0.0` and `Q0.1`, without
   changing them.
6. Reboot the board from JMRI. In **Syntax Messages**, refresh and confirm no errors.

## Events

Copy these from the Tower's configuration into a text file as well, to paste from.

| Meaning | Where on the Tower | Event ID |
|---|---|---|
| Block 1 clear | `I0.0` True | 02.01.57.40.02.D7.0C.C0 |
| Block 1 occupied | `I0.0` False | 02.01.57.40.02.D7.0C.C1 |
| Block 2 clear | `I0.1` True | 02.01.57.40.02.D7.0C.C2 |
| Block 2 occupied | `I0.1` False | 02.01.57.40.02.D7.0C.C3 |
| Block 3 clear | `I0.2` True | 02.01.57.40.02.D7.0C.C4 |
| Block 3 occupied | `I0.2` False | 02.01.57.40.02.D7.0C.C5 |
| Block 4 clear | `I0.3` True | 02.01.57.40.02.D7.0C.C6 |
| Block 4 occupied | `I0.3` False | 02.01.57.40.02.D7.0C.C7 |
| E true (eastward permitted) | `Q0.0` True | 02.01.57.40.02.D7.0D.C0 |
| E false (eastward held) | `Q0.0` False | 02.01.57.40.02.D7.0D.C1 |
| W true (westward permitted) | `Q0.1` True | 02.01.57.40.02.D7.0D.C2 |
| W false (westward held) | `Q0.1` False | 02.01.57.40.02.D7.0D.C3 |

The eight input events must all differ, and none may be all zeros.

## Sending and watching events

- Open the LCC monitor and keep a timestamped log of both passes.
- To send an event, open **Send Frame** in LccPro. Paste the event ID into **Send OpenLCB
  event message with eventID** and click **Send Event Produced**. Don't use the **Single
  Frame** box at the top, which expects a raw CAN frame.
- The Tower sends an output only when it changes, so "no event" is an expected result.

## Compile

| Check | Expected | Seen |
|---|---|---|
| Syntax Messages after reboot | No errors | No errors |

## Pass 1: faked occupancy

Send the events yourself. In every move, occupy the next block before clearing the last one.

### Start-up

| Step | Do | Expected | Seen |
|---|---|---|---|
| 1 | Reboot the Tower | E false, W false. An out-of-date value may be announced first || **Differs.** E true announced, then E false 0.4 s later; W false. See D1 |
| 2 | Send clear for blocks 1 to 4 | Nothing at once; about 5 s after the last, E true and W true || **Differs.** E true and W true came 5 s after E false, before any clear was sent. Sending the clears then changed nothing. See D1 |

### Eastbound train

| Step | Send | Expected | Seen |
|---|---|---|---|
| 1 | 1 occupied | W false; E stays true || As expected |
| 2 | 2 occupied, 1 clear | No event || As expected |
| 3 | 3 occupied, 2 clear | No event || As expected |
| 4 | 4 occupied, 3 clear | No event || As expected |
| 5 | 4 clear | Nothing at once; about 5 s later, W true || As expected: W true after 4.8 s |

### Westbound train

| Step | Send | Expected | Seen |
|---|---|---|---|
| 1 | 4 occupied | E false; W stays true || As expected |
| 2 | 3 occupied, 4 clear | No event || As expected |
| 3 | 2 occupied, 3 clear | No event || As expected |
| 4 | 1 occupied, 2 clear | No event || As expected |
| 5 | 1 clear | Nothing at once; about 5 s later, E true || As expected: E true after 4.1 s. See D2 |

## Pass 2: real detectors

A block not heard from counts as occupied only until it is first reported, because the Tower
saves its inputs (D1). These tests check that a real detector's answer replaces a saved value.
Log for at least 15 s after each restart.

### Setup: block 1 real

| Step | Do | Expected | Seen |
|---|---|---|---|
| 1 | In **Logic Inputs**, give `I0.0` a real block detector's **clear** event as True and **occupied** event as False. Check in the monitor which event is sent when a train is added. Write, then reboot the Tower | | `I0.0`: clear `…0C.07`, occupied `…0C.06`, from a detector wired to the Tower |
| 2 | Send `…0C.C2`, `C4` and `C6` (blocks 2 to 4 clear). Leave the real block empty | E true and W true | |

### Override, by rebooting from JMRI

The saved value is made wrong by sending the detector's event from **Send Frame**. Other
listeners, such as signals, react to it too, and the detector sends again only on a change.

| Step | Do | Expected | Seen |
|---|---|---|---|
| 1 | With a train in the block, send the detector's **clear** event | E true and W true after about 5 s | Faked clear sent; outputs were already true (see D3) |
| 2 | Reboot the Tower and send nothing | E false and W false, and they stay false. The saved true may be announced first | As expected: false 0.5 s after the saved true, and still false 3 minutes later |
| 3 | With the block empty, send the detector's **occupied** event (first send **clear** if the Tower does not have it) | W false; E stays true | |
| 4 | Reboot the Tower and send nothing | E false and W false at first, then both true about 4 to 5 s later | |

### Override, by power cut

The detectors are wired to the Tower, so they start up with it.

| Step | Do | Expected | Seen |
|---|---|---|---|
| 1 | With the block empty and both outputs true, power off the bus, put a train in the block, and power up | E false and W false, and they stay false. The saved true may be announced first | |
| 2 | With the train still there, power off the bus, remove the train, and power up | E false and W false at first, then both true about 4 to 5 s after the detector reports clear | |

### All four blocks real

Give `I0.1` to `I0.3` their detectors' events too, write, and reboot the Tower.

| Step | Do | Expected | Seen |
|---|---|---|---|
| 1 | Reboot with the section empty | E true and W true once the Tower has its inputs and 5 s has passed | |
| 2 | Run one eastbound train through | As the eastbound table: W false, then W true about 5 s after block 4 clears; E never false | |
| 3 | With the section empty, turn one detector's node off, then reboot the Tower | E true and W true after the delay: the saved "clear" is used (see D1) | Not possible here: every detector is wired to the Tower. Done with faked occupancy instead |

## Also record

| Question | Seen |
|---|---|
| Time from power-up until the Tower has learned every input | Detector wired to the Tower: about 0.5 s after Initialization Complete (JMRI reboot). Power cut not timed |
| Is the 5 s release delay enough? (no if learning takes near or over 5 s) | Yes for a JMRI reboot |
| How long the out-of-date output announcement lasts | About 0.4 s (JMRI reboot, pass 1) |

## Differences

### D1: the Tower restores saved input values (accepted)

In pass 1, nothing answered the Tower's questions about its inputs, yet it reported all four
**clear** events Valid and released the section one delay later. Clear events sent before the
log started had been saved and restored.

Confirmed by sending all four occupied events and restarting with nothing to answer (block 1
was sent first, so E was correctly true before the restart):

| Restart | Inputs reported | Outputs | Result |
|---|---|---|---|
| JMRI reboot | All four occupied | Saved E true announced, then E false 0.4 s later; W false | Saved inputs restored |
| Bus power cut | All four occupied | E false, W false (watched for 5 s) | Saved inputs restored |

Research R9 assumed inputs start false. They start with their last value, so a detector that
does not answer at start-up counts as whatever it last reported.

**Accepted (2026-12-27)**: holding at start-up is best effort, as it would be in JMRI. A
train moved onto a section while the power is off can go unseen if its detector is silent.

Also seen: memory bits are not restored after a reboot from JMRI (the eastward bit was on
before it, and E was false after).

**Detector wired to the Tower (block 1).** A faked **clear** was sent with a train in the block,
then the Tower was rebooted from JMRI. After the restart the Tower reported block 1
**occupied** and kept both outputs false for 3 minutes, until the train was removed. The
detector's real state replaced the faked one. Both came true 4.9 s after it was removed.

### D2: the release delay is 4 to 5 s, not 5 s (accepted)

Timed outputs always appeared on the same fraction of a second, so the `W#2#5` timer counts
whole seconds and its first one can be partial. Seen: 4.1 s, 4.8 s and 5.0 s. The simulator
assumes exactly 5 s.

**Accepted (2026-12-27)**: the program stays as it is, and the delay is "about 5 s".

### D3: one missed reaction to the Tower's own detector (not reproduced)

With both outputs true, adding a train made the Tower send block 1 **occupied**, but W did not
go false, and the outputs were still true at the next reboot 2 minutes later. The IDs had been
swapped and the Tower rebooted before this.

Repeated afterwards, from a fresh reboot: W went false 60 ms after the detector reported
occupied, and the other checks behaved as expected. The cause of the one miss is unknown.
