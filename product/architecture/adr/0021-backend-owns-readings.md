---
status: accepted
---

# Readings of blocks, lamps and signals have one backend owner

A **Reading** (what a block, lamp or signal's board last reported, or why
Bowties has none) is derived in one place: pure rules in `bowties-core`, driven
by one per-connection backend service that asks, listens and publishes a whole
snapshot. The frontend mirrors the snapshot and derives nothing. Deciding a
reading needs the held and pending configuration, board presence, restarts, the
reporting node and frame order, all of which are in the backend, and layout
logic run by Bowties may later need the same readings there (Spec 025).

The service asks with Identify Producer only. JMRI sensors also ask consumers;
Bowties sends that subset on purpose, because a consumer can hold an old value
(ADR-0019).

## Considered Options

- **Extend the frontend event ledger.** Rejected: reasons, restarts, source
  filtering and aspect events would be split across the router, IPC commands and
  an orchestrator.
- **Backend asks, frontend derives.** Rejected: two places decide what
  "unavailable" means.
- **Hold readings on `LiveNodeProxy`, beside Live values.** Rejected: a reading
  is not one board's value. An event report from any node changes it, and the
  configured events that give it meaning come from the layout.
- **Identify Events addressed to each board.** Rejected: many unrelated events.

## Consequences

- What the service hears lasts as long as the connection. A layout change only
  replaces what is published, so a report is not lost to layout timing.
- Readings are not layout data. They are never a `LayoutState` layer (ADR-0015)
  and never part of dirty state.
- Events come from the held configuration (`config_tree`), not the effective
  tree. This is deliberate: the board acts on what it holds. A difference in the
  effective tree is reported instead of being used.
- The service reads the connection's ordered broadcast. Restart and event
  reports must be processed in arrival order. If the `lcc-rs` event router
  planned in issue #23 is built, this fan-out can move into it.

## Invariants

- Only the `bowties-core` readings rules decide a Reading's state or reason; no
  frontend module derives one from events. Audit: grep `app/src` for
  `lcc-event-state`, `deriveChannelState` and event-ID ledgers.
- One `bowties-core` function gives any channel's state events. Audit: grep for
  state-to-leaf-index mappings outside it, including `app/src`.
- The only bus traffic the readings service sends is Identify Producer, through
  the queued `send`.
- Forgetting a board's readings removes every report on the events its channels
  own, whichever node sent it.

## 2026-12-27 extension: asking, and recovering from lost frames

One Identify Producer covers every board present. The readings rules record when
each event was last asked and when each board was found, so an event is due again
only when a board that uses it arrives or restarts afterwards. A stored set of
asked (board, event) pairs was rejected: shared events and restarts leave stale
marks.

When the ordered broadcast lags, the service drops reports and ask times but not
board identity, which asking cannot restore. It reloads identity from the
transport's alias map (`TransportHandle::alias_map_snapshot`, updated before each
frame is broadcast) and asks again once caught up. Keeping only the service's own
alias list was rejected: a gap could leave it incomplete or credit an answer to
the wrong board.

## 2026-12-27 extension: every gap has a reason

A channel with no state says why, and a board reason outranks everything,
including a state another node reported: a board that is not found, or not
responding, gives nothing to trust. The ledger remembers how a board was lost
(`BoardLoss`), because "offline" and "not found" read differently. Only an
identity frame from the bus brings a lost board back. The alias map reload after
a lag does not, since the map can still list a board that stopped responding.

"No answer" is shown from the moment of asking and nothing is asked again because
of it, so no timer exists. A slow board shows it briefly. "Board doesn't know"
needs a reply that could have given a state: from the owner, or from any node for
a lamp.

A channel whose pending configuration changes its events is blocked as "changes
not yet written" but keeps its held events, so that forgetting its board still
removes their reports. The all-zero event counts as not configured.

`notConnected` is the one reason the frontend adds, because it has no connection
to ask the backend about.

## 2026-12-27 extension: signal aspects

A signal's events are not a property of its channel: they need its saved facility
record (the mast, and whether a signal follows). `signaling::compiler::signal_state_events`
is their one owner, beside `aspect_events_of` and sharing its per-position rule,
while `channel_state_events` stays the owner for blocks and lamps. This amends the
"one function gives any channel's state events" invariant to one function per
source of truth.

Each usable set-aspect event is asked, and Approach only when a signal follows. A
missing event does not block the others. Events shared between aspects read as
Stop, the most restrictive.

A reading's appearance is not current only when pending changes alter the mast's
lamp selections, because only those change what the board will show.

