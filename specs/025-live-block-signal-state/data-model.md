# Data Model: Live Block and Signal State

Phase 1 output for [plan.md](plan.md). Nothing here is saved; no layout file or
schema version changes.

## ReadingTarget (`bowties-core`)

What can be asked about, derived from the layout and held trees.

| Field | Meaning |
|---|---|
| `channelId` | occupancy, lamp or signal channel (a facility signal's `channel_id`) |
| `owner` | `NodeKey` of the board |
| `events` | state name to event ID: `occupied`/`clear`, `lit`/`unlit`, or `stop`/`approach`/`clear` |
| `anyAnswer` | true for lamps only: accept query answers from any node |
| `blocked` | reason it can't be asked, if any: `configNotRead`, `eventsNotConfigured`, `changesNotWritten` |
| `appearanceCurrent` | false when pending changes alter the mast's lamp selections |

## ReadingLedger (`bowties-core`)

Per connection. Keyed by event ID and source node. A layout change never clears it: it
records what the bus said, and only the current targets are published.

| Field | Meaning |
|---|---|
| `status` | `current`, `notCurrent` or `unknown` |
| `kind` | event report or query answer, which count differently |
| `sequence` | arrival order; the highest `current` wins |

It also records when each event was last asked and when each board was found, in the same
arrival order. An event is due when a usable target uses it, the target's owner is found,
and it was never asked or was asked before that owner was found. Initialization Complete
finds a board anew; a repeated Verified Node does not. The all-zero event is never asked.

Transitions:

- report: set status and sequence, whether or not a target uses the event yet;
- layout opened, closed or replaced: recompute targets; keep entries and ask times;
- board restart, loss or not responding: remove every entry for its channels' events,
  whichever node sent it, and its ask times;
- stream lag: clear reports and asked marks, reload board identity from the transport's
  alias map, and ask again once caught up;
- disconnect: clear everything.

## ChannelReading (published)

Sent in a snapshot with a `sequence` number that only increases.

```text
{ channelId, state } | { channelId, reason }        + appearanceCurrent
```

`state`: `occupied` | `clear` | `lit` | `unlit` | `stop` | `approach`

(`clear` serves both a block and a signal; the channel's role says which.)

`reason`, first match wins:

| Reason | Shown as |
|---|---|
| `boardNotFound` | Board not found |
| `boardOffline` | Board offline |
| `configNotRead` | Configuration not read |
| `eventsNotConfigured` | Events not configured |
| `changesNotWritten` | Changes not yet written |
| `noAnswer` | No answer |
| `boardDoesNotKnow` | Board doesn't know |

The frontend adds `notConnected` when there is no connection.

## Rules

- A state needs one of the target's events to be `current`, from an event report sent
  by any node or a Valid answer from `owner` (any node when `anyAnswer`).
- A restart or loss of `owner` also forgets what other nodes reported for its events.
- A blocked target is never asked and never shows a state.
- Channels used by several facilities share one reading.
