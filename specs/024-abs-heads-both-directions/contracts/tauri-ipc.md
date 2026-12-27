# Contract: Tauri IPC Changes

**Spec**: [spec.md](../spec.md) | **Model**: [data-model.md](../data-model.md)

There are no new commands. These payloads change. Frontend and backend ship together, so the old
field names are removed, not kept as aliases.

## Shared types

```ts
type SignalType =
  | 'searchlightTwoLed' | 'searchlightThreeLed'
  | 'colorLight' | 'positionLight' | 'colorPositionLight';
type SignalLamp = 'stop' | 'approach' | 'clear';
type SignalRun = 'withList' | 'againstList';
type LampPins = Partial<Record<SignalLamp, number>>; // a missing key means no pin

interface FacilitySignalSettings {
  aspects: number;
  turnoutNotLined: 'stop' | 'restricting';
  approachLighting: 'alwaysLit' | 'whenApproached';
  signalType: SignalType; // new; core defaults it when a caller omits it
}
```

## `preview_block_signals`

**Request**: `settings.signalType` is added. In `bindings[]`, `redOutput` and `greenOutput` become
`pins: LampPins`, and `style` is removed: core takes it from the signal type.

**Response** adds the lamp set of every signal type, including when no signal is wired yet. The editor looks up the
chosen type (S2 decision D3):

```ts
interface BlockSignalsPreview {
  // existing fields
  lampSets: Record<SignalType, {
    style: 'two-driver-rg-signal' | 'three-lamp-signal'; // the channel style to save
    lamps: SignalLamp[]; // display and wiring order
    appearances: { indication: 'stop' | 'approach' | 'clear'; lit: SignalLamp[] }[];
  }>;
}
```

- `signals[].lamps[].lamp` uses `SignalLamp`. `signals[].lamps[].savedPin` is removed (S2 decision D2).
- `outputHosts[].style` becomes `outputHosts[].styles`, a list of style IDs. The appearance map is removed
  from it and from `signals[].display`; `lampSets` replaces both.
- `savedSignals` and `signalBoards` leave the request. The backend gathers them, with block names and names in use, as a separate core input (S7). Callers can't send them.

## `compose_block_signals`

**Request**: `wiring[]` becomes `{ signalId, nodeKey, pins: LampPins }`.

**Response**:

- `style` is added: the channel style that Done saves for every signal.
- `edits[].role.lamp` and `issues[].bindingIssue` lamps use `SignalLamp` (or `unused` for a role).
- `outputDuplicate` names the two lamps in structured data.
- `unsupportedMovements` is no longer returned for `bothDirections`, and is deleted.

**Guarantees**:

1. Two requests that differ only among the four three-pin types return identical `edits`.
2. A missing pin for a needed lamp returns `wiringMissing` with no edits.
3. A pin sent for a lamp the type doesn't use is ignored.
4. All `signalId` values in a response are unique.
5. A default signal name never repeats a signal or signal channel name in the layout, including other facilities'.

## `get_facility_edit_seed`

`wiring[]` becomes `{ signalId, nodeKey, pins: LampPins }`. A lamp without a single settled pin is left out.

## Layout check and re-read results

- `signalBoardPins[channelId]` changes from `{ red?, green? }` to an ordered list,
  `{ lamp: SignalLamp; pin: number | null }[]`. The list shows which lamps the signal has, so an unset
  Approach lamp differs from a type without one.
- `lamp` in mismatches, unchecked facilities and pin claimants uses `SignalLamp`.

## Layout deltas

- `setChannelBinding` gains an optional `style`. Without it, the channel keeps its style.
- `setBlockSignalsRecord` carries `settings.signalType` and `signals[].run`.
