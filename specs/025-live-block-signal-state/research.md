# Research: Live Block and Signal State

Phase 0 output for [plan.md](plan.md). Bench evidence is in the
[proposal](live-block-and-signal-state-proposal.md#evidence).

## R1. Who owns live state

**Decision**: the backend. A new pure module in `bowties-core` turns held
configuration plus bus reports into a per-channel reading or a reason. A backend
service sends the queries, listens and publishes a snapshot. The frontend mirrors
the snapshot and renders it.

**Rationale**: deciding a reading needs the held and pending configuration, which
boards are present, restarts, the reporting board and frame order. All of these are
in the backend. One owner gives every screen the same answer and the same reason.

**Alternatives considered**:

- *Extend the frontend event ledger* (`eventState.svelte.ts`). Smaller first step,
  but reasons, restarts, source filtering and aspect event lookup would be split
  across the router, two IPC commands and the orchestrator. Rejected for DRY and
  Locality.
- *Backend asks, frontend derives*. Same split, with two places deciding what
  "unavailable" means. Rejected.

This replaces `eventState.svelte.ts`, `eventStateOrchestrator.ts`,
`resolve_channel_event_ids`, the `lcc-event-state` event and the derivation in
`channelState.ts`. Lamp channels move too, so no second path remains.

**Agreed 2026-12-27.** A further reason: Bowties may later run logic itself, in
place of STL on a Signal LCC or Tower LCC+Q, and that logic needs the state in the
backend. Keep the `bowties-core` module free of screen concerns so it can be read
there. Running logic is not part of this feature.

## R2. How state is asked

**Decision**: one global Identify Producer (MTI `0x0914`) per distinct event, spaced
about 5 ms apart. Blocks ask two events; a signal asks each usable set-aspect event
of its mast's Stop, Approach and Clear rules. Consumers are not asked.

**Rationale**: the detector or mast is the authority, and a consumer can hold an old
value. The bench Signal LCC answered every such query.

**JMRI alignment (ADR-0019)**: JMRI sensors also ask consumers. Bowties sends a
subset. Record this in the new ADR.

**Alternatives considered**: Identify Events addressed to each board returns many
unrelated events and the clarification rules it out as a fallback.

`GridConnectFrame::from_mti` builds the query. The one `lcc-rs` addition is an alias
snapshot on `TransportHandle`, used to recover from stream lag (2026-12-27).

## R3. Reading the replies

| Report | Effect on that event |
|---|---|
| Event report (PCER) | current |
| Producer Identified Valid | current |
| Producer Identified Invalid | not current |
| Producer Identified Unknown | unknown |

A channel shows the state of its most recently *current* event. Invalid never
implies the opposite state (FR-010). With replies but nothing current, the reason is
"board doesn't know". With no reply, it is "no answer", from the moment of asking,
so no timer is needed (FR-004a).

**Order**: the service reads one `subscribe_all` stream. The router's per-message-type
receivers are polled by `select!` and do not keep arrival order, which would break
"latest wins" (FR-009). If the stream lags, frames were lost: drop every reading and
ask again.

## R4. Whose reports count

**Decision** (user, 2026-12-27): answers to a query (Producer Identified) count only
from the channel's own board. Event reports count from any node, for blocks, aspects
and lamps. Lamp channels also take answers from any node, since other nodes drive
them.

**Rationale**: the rest of the layout acts on an event report whoever sends it, and
testing from JMRI keeps working as it does today. JMRI sensors also answer queries by
default (`BitProducerConsumer.handleIdentifyProducers`), with a value that may be out
of date, so answers are limited to the board.

**Accepted consequence**: an aspect event sent by another tool is shown although the
signal has not changed.

**Alternative considered**: accept both only from the owning board. The screen could
then disagree with signals reacting to another node's event.

## R5. Which configuration supplies the events

**Decision**: the held board tree (`LayoutState::config_tree`: read this session,
else saved with the layout). Compare it with `effective_config_tree`, which adds
pending changes and drafts:

- the channel's events differ: unavailable, "changes not yet written" (FR-012);
- only the mast's lamp selections differ: name the aspect, draw no appearance.

Configuration is never read just to get state (FR-001a).

Saved signals, their masts and `aspect_events_of` are shared with the facility check,
so Approach is asked only when a signal follows. Aspect events come from mast Rules 1 to 3 by position, so unused slots that are also
named `0-Stop` are ignored. Block events reuse
`signaling::detection::resolved_detection_events`. Lamp event mapping moves from
`channelStyles.ts` to Rust beside it.

## R6. When to ask and when to forget

| Trigger | Action |
|---|---|
| Board found | ask its events not yet asked |
| Layout revision changes (read, edit, channel or facility change) | recompute targets; ask new ones |
| Initialization Complete | forget that board's readings and asked marks, then ask |
| Alias Map Reset, or removed by refresh | forget; "board not found" |
| Board marked not responding | forget; "offline" |
| Disconnect | service ends; publishes an empty snapshot |

Restart and Alias Map Reset come from the ordered bus stream. "Not responding" and
removal by refresh are not bus frames: the `live_values.rs` call sites tell the
service. Layout changes come from a backend subscription added to
`LayoutChangeNotifier`.

**Limit**: a board that loses power without sending Alias Map Reset is only noticed
when Bowties already notices it (refresh or a failed request). This feature adds no
presence polling. Its last readings stay on screen until then, so FR-011 holds only
from the point of detection. **Accepted 2026-12-27.**

## R7. Drawing aspects

**Decision**: split the lamp drawing in `SignalHeadPreview.svelte` into an SVG group
component used by both the editor preview and `TrackDiagram.svelte` in summary mode.
Lit lamps come from the preview's lamp set for the signal type. The head is rotated
a quarter turn toward its mast's head end. Editor modes keep plain heads.

**Alternative considered**: nest the whole preview `<svg>` inside the diagram.
Rejected: sizing, rotation and a second accessibility role get in the way.

## Verified during design (2026-12-27)

- Drafts for configuration, channels and facilities reach the backend about 250 ms
  after each edit while a layout is open (`mismatchRefreshOrchestrator`).
- `effective_config_tree` still includes a pending change whose write failed
  (`PendingChangeStatus::is_waiting`), and a confirmed write updates the held tree
  (ADR-0015).
