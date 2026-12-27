# Data Model: Three-Pin Signal Types and Both Directions

**Spec**: [spec.md](spec.md) | **Decisions**: [research.md](research.md)

## Saved data

### FacilitySignalSettings (`facilities.yaml`, changed)

| Field | Type | Rule |
|---|---|---|
| `signalType` | `searchlightTwoLed`, `searchlightThreeLed`, `colorLight`, `positionLight`, `colorPositionLight` | New. Missing reads as `searchlightTwoLed`. Always written. |
| `aspects`, `turnoutNotLined`, `approachLighting` | unchanged | Still limited to 3 aspects and always lit. |

### SignalRecord (`facilities.yaml`, changed)

| Field | Type | Rule |
|---|---|---|
| `run` | `withList`, `againstList` | New. Missing reads as `withList`. Always written. |
| `protectedBlock` | block ID | Unchanged: the first block the signal's trains enter. |
| `signalId`, `name`, `channelId`, `resources` | unchanged | `signalId` never changes once saved. |

**Identity**: (`run`, `protectedBlock`) is unique within a facility.

### InformationChannel (`channels.yaml`)

A signal's `style` is `two-driver-rg-signal` or `three-lamp-signal`, written from the facility's type.
Its binding is `{ kind: signalLccOutputs, nodeKey }`. Files before version 7 call the kind `signalLccRgOutputs`, which still opens. **Pins are never saved here.**

### Versions

Manifest 6 → 7, facilities document 3.0 → 4.0 and channels document 2.0 → 3.0. Manifest versions 4 to 7 open.

## Derived data

### Lamp and lamp set

`SignalLamp` is `stop`, `approach`, `clear` or `unused`. The type gives the lamp set:

| Type | Lamps | Display names |
|---|---|---|
| `searchlightTwoLed` | stop, clear | Red, Green |
| `searchlightThreeLed`, `colorLight` | stop, approach, clear | Red, Yellow, Green |
| `positionLight` | stop, approach, clear | Horizontal row, Diagonal row, Vertical row |
| `colorPositionLight` | stop, approach, clear | Red pair, Yellow pair, Green pair |

Core owns the lamps, what each aspect lights and the channel style. The profile declares only which
styles a board supports. The frontend owns the display names, taken from the type of the facility that
owns the lamp, which may not be the one being edited.

### Mast configuration

| Rule | Rule Name | Track Speed | Two-lamp appearances | Three-lamp appearances |
|---|---|---|---|---|
| 1 Stop | 0 | 0 | stop, 0, 0, 0 | stop, 0, 0, 0 |
| 2 Approach | 21 | 5 | stop, clear, 0, 0 | approach, 0, 0, 0 |
| 3 Clear | 29 | 7 | clear, 0, 0, 0 | clear, 0, 0, 0 |

Only the Approach rule differs. Track Circuits and Logic don't depend on the type.

### Board reading of a lamp

| Reading | Two-lamp | Three-lamp | Result |
|---|---|---|---|
| One pin | yes | yes | The lamp's pin |
| No pin or unreadable | yes | yes | The modeler chooses |
| Several pins | yes | not possible | The modeler chooses |

## Editor state (not saved)

`SignalWiringChoice` becomes `{ nodeKey, pins: { stop, approach, clear } }`, each a pin or `null`.
Only lamps in the current set count for completeness, conflicts and the request.

| Action | Result |
|---|---|
| Change type | `pins` unchanged; a different lamp set applies |
| Choose a different board | All pins cleared |
| Pick a header | All lamps in the set placed; a hidden Approach pin is left alone |
| Pick a pin held by another lamp of the signal | The two lamps swap |
| Pick a pin held by another signal | Refused |

## Validation

| Rule | Issue |
|---|---|
| Every lamp in the set has a pin | Missing pins, one message per head |
| Pins within a signal differ | `outputDuplicate`, naming both lamps |
| No pin is held by another signal, facility or outside owner | `outputInUse`, one per pin |
| The board has enough pins | `outputCapacity`, 2 or 3 required |
| The board supports the style | `styleUnsupported` |

## Matching signals across an edit

For each derived signal, in list order for its run:

1. Going through this signal's blocks from its entrance, take the first that is the `protectedBlock`
   of an unclaimed saved signal with the same run. Keep its ID.
2. After every signal has had step 1, a signal with no ID takes an unclaimed saved signal of the same
   run whose `protectedBlock` left the list and whose saved joined blocks include one of these.
3. Otherwise derive `signal:<facility>:<entrance block>:<run>`.
4. If that ID belongs to any saved or already derived signal, add the lowest free number.

**Default names**: a new signal is named from its entrance block and compass direction, such as
"B1 East". If another signal in the layout, in this or another facility, saved or already derived, has that name (as a signal or signal channel
name), add the lowest free number from 2: "B1 East 2". Saved names and names the modeler typed never change.

Saved signals nobody claims are removed. Their masts, Track Circuits and Logic are reset, their pins
become free and their channels are deleted, as today.

| Edit | With-list signals | Against-list signals |
|---|---|---|
| Add the second direction | Unchanged | Created, unwired |
| Remove the second direction | Unchanged | Removed |
| Join two blocks | One kept, one removed | One kept, one removed |
| Separate blocks | One kept, one created | One kept, one created |
| Reorder | IDs, boards and pins kept | IDs, boards and pins kept |
| Change eastward/westward | Unchanged | Unchanged |

"Unchanged" allows a Logic group to move when a shared board needs room (FR-019). A signal that gains
or loses a next signal still changes its Logic, as in Spec 020.
