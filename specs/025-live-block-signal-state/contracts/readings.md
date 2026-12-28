# Contract: Readings

## Tauri event `readings-changed`

Sent when any reading changes, coalescing bursts. It is the whole snapshot, so the
frontend replaces its store and never merges. `sequence` only increases; the frontend
keeps the highest, and fetches again after a layout reset. The counter spans the whole
app, not one connection, and a fetch after a reset accepts an equal number.

A channel with no entry has no reading yet; screens show it as Unknown. A channel that
can't be asked has an entry with its reason (`configNotRead` when no tree is held,
`eventsNotConfigured` when neither of its events resolves).

```json
{
  "sequence": 12,
  "readings": [
    { "channelId": "block-1", "state": "occupied", "appearanceCurrent": true },
    { "channelId": "sig-10", "state": "stop", "appearanceCurrent": false },
    { "channelId": "sig-20", "reason": "noAnswer", "appearanceCurrent": true }
  ]
}
```

On disconnect: an empty `readings` list with the next `sequence`.

## Tauri command `get_readings`

No arguments. Returns the same shape, for a screen that mounts after the last event.

## Bus

Sent: Identify Producer (`0x0914`, global, 8-byte event ID). Nothing else
(FR-014, SC-005).

Received: Producer Identified Valid/Invalid/Unknown (`0x0544`/`0x0545`/`0x0547`),
Event Report (`0x05B4`), Initialization Complete, Verified Node ID, Alias Map Reset.

## Removed

Command `resolve_channel_event_ids` and event `lcc-event-state`.
