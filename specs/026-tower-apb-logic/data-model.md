# Data Model

Nothing here is persisted. No layout file, IPC or CDI change is part of this feature.

## Section (input to APB)

| Field | Meaning | Rule |
|---|---|---|
| `block_ids` | Block IDs, west to east | At least 2, unique |
| `release_delay` | How long all blocks must stay clear | Fixed at 5 s by default |

Blocks are identified by ID, as in the rest of signaling, not by display name.

## Automaton

| Part | Meaning |
|---|---|
| `inputs` | Named values supplied from outside |
| `outputs` | Named values published |
| `steps` | Ordered assignments, each defining one stored state, timer or output |

Step kinds:

| Kind | Value | May be read before its step? |
|---|---|---|
| State | Result of an expression, kept between evaluations | Yes (previous evaluation) |
| On-delay timer | True once its expression has stayed true for the delay, a duration | No |
| Output | Result of an expression | No |

Validation: names are unique; every reference exists; every output has exactly one step;
timers are not read early.

Start-up: all states, timers and outputs are false, and inputs are false until supplied.
So **false must be the restrictive reading of every input**: an input not heard from must
not make anything less safe.

Evaluation: the caller chooses how often to evaluate and says how much time has passed.
Steps run in order. The rate is not part of an automaton's meaning.

## APB automaton for a section of n blocks

Inputs: `clear(block 1..n)`, true when the block is known to be clear. A block not heard
from therefore counts as occupied. A Tower remembers inputs across restarts (research R9).
Outputs: `eastward permitted`, `westward permitted`. False means the direction is held.

Steps, in order (`west` = block 1, `east` = block n):

| # | Name | Kind | Expression |
|---|---|---|---|
| 1 | `release` | Timer | every block clear, for the release delay |
| 2 | `eastward` | State | (`eastward` or (`free` and only `west` not clear)) and not `release` |
| 3 | `westward` | State | (`westward` or (`free` and only `east` not clear)) and not `release` |
| 4 | `free` | State | `release` |
| 5 | `eastward permitted` | Output | `free` or `eastward` |
| 6 | `westward permitted` | Output | `free` or `westward` |

`free` is still needed as a stored state: steps 2 and 3 read its value from the previous
evaluation, after the timer has already dropped.

The spec's four states map onto the stored states:

| Spec state | `free` | `eastward` | `westward` |
|---|---|---|---|
| Holding | off | off | off |
| Free | on | off | off |
| Eastward | off | on | off |
| Westward | off | off | on |

Holding is all off, so start-up is safe (FR-005).

## Tower program

| Field | Meaning |
|---|---|
| `groups` | Text for Logic groups, in order; 1 to 16 |
| `inputs` | Automaton input → `I` address |
| `outputs` | Automaton output → `Q` address |
| `memory` | State → `M` address |
| `timers` | Timer → `T` address |

Addresses are assigned in automaton order starting at `.0`, eight to a byte (`I0.0`–`I0.7`,
`I1.0`, …). Timers are `T0`, `T1`, ….

## Bench record

One row per agreed scenario in [quickstart.md](quickstart.md): the block changes made, the
permission events expected from the simulator, the events seen, and pass or fail. Also: compile
result, input learning time at start-up, whether memory bits are off after a reboot and
after a power cut, and what the Tower takes an input to be when its detector is off
(FR-014).
