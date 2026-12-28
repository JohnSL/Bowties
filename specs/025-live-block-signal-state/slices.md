# Slices: Live Block and Signal State

Branch: 025-live-block-signal-state
Generated: 2026-12-27
Status: 6/6 slices complete

## Architecture

### Before

```mermaid
flowchart LR
    Bus[LCC bus] --> Router[events/router.rs]
    Router -->|lcc-event-state| Orch[eventStateOrchestrator]
    Orch --> Store[eventStateStore]
    Route[+page.svelte] -->|resolve_channel_event_ids| Cmd[channel_events command]
    Cmd --> Core[bowties-core channel_events]
    Store --> Screens[Channels panel / Facilities]
    Route -->|event IDs| Screens
    Screens --> Derive[utils/channelState.ts derives the state]
```

### After

```mermaid
flowchart LR
    Bus[LCC bus] <-->|ask producers, hear reports| Service[readings.rs service]
    Held[Held and effective config trees] --> Core
    Service --> Core[bowties-core readings<br/>targets, ledger, reasons]
    Service -->|readings-changed, get_readings| Orch[readingsOrchestrator]
    Orch --> Store[readings store]
    Store --> Screens[Channels panel / Panel card /<br/>Block Signals editor, card, diagram]
```

### Patterns

- **Single backend owner** — The backend decides every reading and every reason; screens only render them (ADR-0021).
- **Mirrored snapshot** — The backend publishes the whole set of readings with a sequence number; the frontend replaces its store, keeps the highest and never merges.
- **Pure rules, separate service** — `bowties-core` decides what to ask and what a report means; the Tauri service owns the bus, lifecycle and publishing.
- **Ask producers only** — Only Identify Producer is sent, a narrower subset than JMRI sends.

### Module Changes

| Module | Today | After |
|---|---|---|
| `bowties-core/src/readings/` | Does not exist | Targets, ledger, readings and reasons |
| `bowties-core/src/channel_events.rs` | Block event resolution; lamp mapping lives in TypeScript | One function for any channel's state events |
| `bowties-core/src/signaling/`, `facility_check/` | Derives aspect events for the check | Shares saved signal to mast to aspect events |
| `app/src-tauri/src/readings.rs` | Does not exist | Asks, listens, forgets, publishes |
| `app/src-tauri/src/layout_access.rs` | One layout change emitter | Adds an in-backend subscription |
| `app/src-tauri/src/live_values.rs` | Tracks live values | Also tells the readings service of offline and removal |
| `app/src-tauri/src/connection_session.rs` | Connection lifecycle | Also starts and stops the service |
| `app/src-tauri/src/events/router.rs` | Forwards event reports to the frontend | Forwarding removed |
| `readings` API, store, orchestrator | Event state store and orchestrator | Replaces them |
| `utils/channelState.ts` | Derives state from events | Turns a reading into a label |
| `ChannelsPanel`, `PanelCard`, `Facilities/`, `BlockSignals/` | Render derived occupancy and lamps | Render readings, reasons and aspects |
| `+page.svelte` | Resolves channel event IDs | Effect removed |

### Behavior Summary

| Slice | User-visible change | Demoable? |
|---|---|---|
| S1: The backend owns readings | Invariant preserved: blocks and lamps update as today | No (contract review) |
| S2: Occupancy shows on connect | Blocks and lamps show state with nothing moving | Yes |
| S3: Readings follow the boards | State stays right across restarts, losses and layout changes | Yes |
| S4: Every gap says why | Each unavailable block or lamp shows its reason | Yes |
| S5: Signal aspects in text | Each signal names its aspect or reason | Yes |
| S6: Aspects on the track diagram | Signals are drawn with their lit lamps | Yes |

---

## Roadmap

| # | Slice title | Label | Blocked by | Status |
|---|---|---|---|---|
| S1 | The backend owns readings | HITL | None | done |
| S2 | Occupancy shows on connect | HITL | S1 | done |
| S3 | Readings follow the boards | AFK | S2 | done |
| S4 | Every gap says why | AFK | S3 | done |
| S5 | Signal aspects in text | AFK | S4 | done |
| S6 | Aspects on the track diagram | HITL | S5 | done |

"All four screens" means the Channels panel, Panel card, Block Signals editor and Block Signals card.

### S1: The backend owns readings [HITL]

**Intent**: No visible change. Live state moves from the frontend to the backend, preserving what every screen shows today.
**Boundary**: Component → Store → Orchestrator → API → Backend service → Backend domain
**Blocked by**: None
**Status**: done
**Complexity**: large
**User stories**: groundwork for US1; no user-visible change

**Acceptance criteria**:
- [x] Block and lamp states update from event reports as they do today, on every screen that shows them
- [x] Reports received before the configuration was read still count
- [x] Closing, switching or resetting a layout leaves no old state, and the screens fill again afterward
- [x] The old frontend state path (event state store and orchestrator, `resolve_channel_event_ids`, `lcc-event-state`) is gone
- [x] Documents that name the old store are updated: the ADR-0011 invariant, the glossary (retire **Event State Store**), and `aiwiki/` owners, flows and seams (Lifecycle Reset, Railroad Channels Panel, Channel Event-ID Resolution)

**Architecture note**: Creates the backend readings service and the snapshot contract ([contracts/readings.md](contracts/readings.md)) that every later slice uses (ADR-0021). Review the contract before build. Covers design findings F4, F6, F7.

**Decisions (approved 2026-12-27)**:
- D1: a missing entry means "no reading yet"; a channel that can't be asked carries `configNotRead` or `eventsNotConfigured`, both shown as "No config" until S4. A core test covers unheard channels. Accepted: after disconnect a "No config" row reads "Unknown".
- D2: the ledger lasts as long as the connection; a layout change only replaces the targets.

**Tasks**:
- [x] S1-T1: Integration tests: event reports fed to the backend service publish occupied/clear and lit/unlit readings; a published snapshot shows on the Channels panel and Panel card, and the screen stays filled across a layout reset
- [x] S1-T2: `bowties-core` channel events: one function gives any channel's state events (block and lamp); `signaling/detection.rs` uses it
- [x] S1-T3: `bowties-core` readings: targets from effective channels and held trees, the report ledger, and the snapshot with its sequence number
- [x] S1-T4: Backend: in-process layout change subscription beside the frontend announcement
- [x] S1-T5: Backend `readings.rs`: per-connection service reading the ordered bus stream from before the router starts, publishing `readings-changed`, empty on disconnect; `get_readings`
- [x] S1-T6: Frontend: `api/readings.ts`, readings store (highest sequence wins) and orchestrator (fetch after a layout reset), registered with the lifecycle
- [x] S1-T7: Screens render readings: Channels panel, Panel card, Facilities and Block Signals occupancy; `channelState.ts` keeps labels only
- [x] S1-T8: Remove the old path: event state store and orchestrator, `resolve_channel_event_ids`, `lcc-event-state`, the route effect and unused style event mappings
- [x] S1-T9: Records: ADR-0011 invariant, glossary, `aiwiki/` owners, flows and seams (including the stale effective-tree wording under Channel Event-ID Resolution)
- [x] S1-T10: Validate: `cargo test`, Vitest and diagnostics pass; no remaining reference to the removed names

### S2: Occupancy shows on connect [HITL]

**Intent**: Blocks and lamps show their state with nothing moving.
**Boundary**: Protocol library → Backend domain → Backend service
**Blocked by**: S1
**Status**: done
**Complexity**: medium
**User stories**: US1

**Acceptance criteria**:
- [x] With one train standing and another block empty, connecting shows Occupied and Clear on all four screens
- [x] Lamps show lit or unlit
- [x] Bowties sends only Identify Producer, once per distinct event
- [x] 16 blocks show within 2 seconds of their board being found (SC-001)
- [x] Finding boards and reading configuration are not noticeably slower
- [x] If incoming reports are lost, Bowties drops what it holds and asks again

**From S1**: the service already subscribes before the router and maps aliases to node IDs. It records event reports only, so this slice adds the report-or-answer kind to the ledger (data-model.md) and handles stream lag, which is ignored today.

**Architecture note**: First traffic this feature sends on the bus. Asking only producers is narrower than JMRI; record the difference in `aiwiki/architecture-health.md` (ADR-0019).

**Decisions (approved 2026-12-27)**:
- D1: the ledger remembers when each event was last asked and when each board was found. An event is due if never asked, or asked before its owner was found. One query covers every board present. Initialization Complete counts as a new arrival; a repeated Verified Node does not.
- D2: stream lag clears reports and asked marks, reloads board identity from the transport's alias map, and asks again once caught up. This adds an alias snapshot to `lcc-rs`.

**Tasks**:
- [x] S2-T1: Integration test: found boards are asked and their answers published as occupied/clear and lit/unlit
- [x] S2-T2: `lcc-rs`: `TransportHandle` gives an alias snapshot, learned from Alias Map Definition, Verified Node and Initialization Complete, and updated before the frame is broadcast
- [x] S2-T3: `bowties-core`: the ledger records Valid, Invalid and Unknown answers; answers count only from the owner (any node for lamps)
- [x] S2-T4: `bowties-core`: the next event due (D1), never the all-zero event; lag reset
- [x] S2-T5: Service: paced Identify Producer through the queued `send` without stalling receive; a failed send is retried after a pause
- [x] S2-T6: Service: lag recovery (D2), one ask pass however many lags
- [x] S2-T7: Records: ADR-0021 extension, `aiwiki/` owners, flows and architecture health (JMRI difference)
- [x] S2-T8: Validate: `cargo test`, Vitest and diagnostics pass

### S3: Readings follow the boards [AFK]

**Intent**: The screens stay right as boards and the layout change.
**Boundary**: Backend domain → Backend service
**Blocked by**: S2
**Status**: done
**Complexity**: medium
**User stories**: US1

**Acceptance criteria**:
- [x] A board that joins or restarts is filled in without reconnecting
- [x] A restarted, offline or removed board leaves no earlier state, including state another node reported on its events (SC-003)
- [x] Disconnecting clears all state, and reconnecting asks the boards again
- [x] A channel or facility added or changed while connected fills in without reconnecting

Triggers follow [research.md](research.md) R6. Covers design findings F1, F2, F3. S1 built the layout change subscription (F3) and already fills in channels and facilities changed while connected from what has been heard; this slice adds the asking.

**From S2**: found, restarted and newly targeted events are already asked, and disconnect ends the service. What is missing is forgetting. A restart keeps the old reports, and Alias Map Reset, "not responding" and removal by refresh never reach the ledger. The last two are not bus frames, so `live_values.rs` passes them to the service.

**Tasks**:
- [x] S3-T1: Integration test: a restarted, reset, offline or removed board empties its channels, including state another node reported, and is asked again when it returns
- [x] S3-T2: `bowties-core` ledger: forget a board's channels' events (every source), its own reports and its ask times
- [x] S3-T3: Service: Initialization Complete forgets then asks; Alias Map Reset forgets and drops the board; both publish
- [x] S3-T4: `live_values.rs`: marking not responding and removing a board tell the running service
- [x] S3-T5: Pin with tests: a channel added or changed while connected is asked; a new connection asks again
- [x] S3-T6: Records: `aiwiki/` owners, flows and seams
- [x] S3-T7: Validate: `cargo test` passes (no frontend change, so Vitest was not run)

### S4: Every gap says why [AFK]

**Intent**: Each unavailable block or lamp shows its reason.
**Boundary**: Backend domain → Component
**Blocked by**: S3
**Status**: done
**Complexity**: medium
**User stories**: US3 (occupancy and lamps)

**From S3**: losses reach the service through `ReadingsBoard::board_lost`, which does not say offline or removed. `verifyNodeStatus` has no caller, so nothing in the app marks a board not responding today. A lag reloads boards from the transport alias map, which may still list a lost one, and a later report from another node on a lost board's events shows a state until this slice adds the board reasons.

**Acceptance criteria**:
- [x] Each reason appears on screen for its cause: not connected, board not found, board offline, configuration not read, events not configured, changes not yet written, no answer, board doesn't know
- [x] When several apply, the first in the order in [data-model.md](data-model.md) is shown
- [x] The reason is visible on every screen that shows the unavailable state, without leaving that screen (SC-006)
- [x] A board that does not answer is not asked again

**Tasks**:
- [x] S4-T1: Integration tests: the service publishes each reason for its cause, and the screens show it
- [x] S4-T2: `bowties-core` ledger and readings: board not found and board offline outrank everything; a lost board is found again only by a bus frame, not by a lag reload
- [x] S4-T3: `bowties-core`: no answer and board doesn't know, counting only answers that could show a state
- [x] S4-T4: `bowties-core`: changes not yet written (held tree against effective tree, held events kept for forgetting); an all-zero event is not configured
- [x] S4-T5: Service: say whether a lost board is offline or removed; publish when a board is found and when events are asked
- [x] S4-T6: Frontend: one owner of reason wording, plus Not connected; shown on the Channels panel, Panel card, Block Signals editor and card
- [x] S4-T7: Records: ADR-0021 extension, `aiwiki/` owners and seams
- [x] S4-T8: Validate: `cargo test`, Vitest and diagnostics pass

### S5: Signal aspects in text [AFK]

**Intent**: Each signal shows Stop, Approach, Clear or why it can't.
**Boundary**: Backend domain → Backend service → Component
**Blocked by**: S4
**Status**: done
**Complexity**: medium
**User stories**: US2, US3

**From S4**: every reason, its order and its wording (`utils/channelState.ts`) already exist, so signals reuse them. `derive_targets` compares the held and effective trees; S5 adds signal targets and `appearanceCurrent` there. No reason has a visual style of its own: all use the `unavailable` dot.

**Acceptance criteria**:
- [x] The Channels panel and Block Signals card name each signal's aspect, after connecting and after a train moves
- [x] An unavailable signal shows its reason on both screens
- [x] A signal with no following signal is not blocked by a missing Approach event
- [x] Pending changes that leave the aspect events unchanged keep the aspect showing
- [x] An unwritten signal type change still names the aspect and marks the appearance not current
- [x] When a board reports one aspect and then another, the later one shows
- [x] App and user guide wording says the board has *selected* the aspect, never that lamps are lit or wired correctly (FR-015)
- [x] On the two-signal bench layout, every occupancy combination matches the physical signals (SC-002, [quickstart.md](quickstart.md))

Covers design finding F5.

**Choices made while tasking** (from the spec and research; no new decision):
- A signal's events come from its saved facility record (mast, and whether a signal follows), in one function beside `aspect_events_of`. Each usable event is asked; a missing one does not block the others.
- Events shared between aspects read as Stop.
- `appearanceCurrent` follows R5: false only when pending changes alter the mast's lamp selections. A change among three-pin types writes nothing to the board.
- A signal channel in no facility record reads "Events not configured".
- The card names aspects in a text list under the diagram; S6 may move the names beside the signals. Signals get no new dot colors.

**Tasks**:
- [x] S5-T1: Integration tests: aspect reports fed to the service publish stop/approach/clear, latest wins; the Channels panel and Block Signals card name them
- [x] S5-T2: `bowties-core`: signal targets from the saved signals and held trees; Approach only when a signal follows; reasons, including changes not yet written
- [x] S5-T3: `bowties-core`: `appearanceCurrent` from held against effective lamp selections
- [x] S5-T4: Service: pass the effective facilities to the targets
- [x] S5-T5: Frontend: aspect labels and the "selected" wording; Channels panel rows and Block Signals card show aspect or reason
- [x] S5-T6: User guide and records: `docs/user/railroad.md`, ADR-0021, `aiwiki/` owners, flows and seams
- [x] S5-T7: Validate: `cargo test`, Vitest (4137 pass) and diagnostics pass; bench check (SC-002) passed

### S6: Aspects on the track diagram [HITL]

**Intent**: The Block Signals card draws each signal with its lit lamps.
**Boundary**: Utility → Component
**Blocked by**: S5
**Status**: done
**Complexity**: medium
**User stories**: US2, US3

**From S5**: `Reading.appearanceCurrent` reaches the frontend, but `signalAspectMap` carries only the state, so S6 passes the flag through to the drawing. The card lists aspects as text in `SignalAspectList.svelte`; decide whether the names beside the signals replace it.

**User direction (2026-12-27)**: the list under the diagram isn't useful on this card. Name each aspect beside its signal and remove the list. An unavailable signal reads "Unknown" beside it, with a tooltip giving the reason.

**Acceptance criteria**:
- [x] Each signal has its signal type's shape, turned a quarter turn so its top is at the head end of its mast
- [x] The lamps for the aspect are lit, with the aspect named beside the signal and to screen readers
- [x] An unavailable signal, or one whose appearance is not current, keeps its shape with no lamps lit, and looks different from a signal showing an aspect
- [x] Eight signals over four blocks are readable without overlap, for every signal type
- [x] The editor's diagrams keep their current plain signals
- [x] The card has no separate aspect list
- [x] An unavailable signal reads "Unknown", and its reason shows on hover and on keyboard focus, and is read by screen readers (SC-006)
- [x] The drawing and its screen reader description present the appearance expected for the aspect, not proof that lamps are lit

**Architecture note**: The lamp drawing in `SignalHeadPreview.svelte` becomes a shared SVG piece used by the editor preview and `TrackDiagram.svelte` ([research.md](research.md) R7). Review the drawing.

**Found while tasking**:
- Signal type comes from the facility settings and lit lamps from `preview.lampSets`; no new backend data is needed.
- `appearanceCurrent` is dropped where a reading becomes a `ChannelState`.
- A position light's centre lamp is drawn lit even with no lamps lit.
- Removing the list removes the FR-015 "selected" wording with it, so each signal's accessible name must carry it.
- Card diagrams are currently "nothing focusable", which the focus criterion changes.

**Decisions (approved 2026-12-27)**:
- D1: live signal drawings reach `TrackDiagram` as a prop beside `occupancy`, built by a new module in `BlockSignals/`. `TrackInput` stays layout only; typed heads are drawn only in summary mode. An unavailable or not-current signal carries no lamp list.
- D2: a signal takes keyboard focus only when it has something to explain. One tooltip per diagram, shown on hover and focus, kept outside the scroller so it isn't clipped. The summary contract becomes "no controls; focus only where there is an explanation".
- D3: block dots on the card use the same tooltip and focus rule.
- Wording: "No reading yet" (also on the Channels panel row); "Lamps not shown: changes not yet written"; accessible names say the aspect is "selected" (FR-015).

**Tasks**:
- [x] S6-T1: Integration tests: published readings draw each card signal's lit lamps and name the aspect beside it; an unavailable one reads "Unknown" with its reason; no list; editor diagrams unchanged
- [x] S6-T2: Utility: a signal's drawing (type, lit lamps, label, reason) from its state and `appearanceCurrent`
- [x] S6-T3: Component: shared lamp `<g>` piece used by `SignalHeadPreview.svelte`, with no lamp lit when there is none to show
- [x] S6-T4: `trackGeometry.ts` / `TrackDiagram.svelte`: rotated heads, names and room for them; reason on hover and focus
- [x] S6-T5: `FacilityCard.svelte` passes the drawing data; remove `SignalAspectList.svelte`
- [x] S6-T6: User guide and records: `docs/user/railroad.md`, `aiwiki/` owners, flows and seams
- [x] S6-T7: Validate: Vitest (2596 pass) and svelte-check (no errors) pass; checked by the user in the running app (eight signals, tooltip, focus ring). Posts lengthened from 8 to 20 px after that review

<!-- Session: 2026-12-27 — Completed S1 (automated tests pass; validated by the user in the app). Next: S2 (HITL). -->
<!-- Session: 2026-12-27 — Completed S2 (4107 tests pass; validated by the user on the bench). Next: S3 (AFK). -->
<!-- Session: 2026-12-27 — Completed S3 (Rust tests pass; validated by the user on the bench). Next: S4 (AFK). -->
<!-- Session: 2026-12-27 — Completed S4 (Rust and Vitest tests pass; validated by the user). Next: S5 (AFK). -->
<!-- Session: 2026-12-27 — Completed S5 (4137 tests pass; validated by the user on the bench). Next: S6 (HITL). -->
<!-- Session: 2026-12-27 — Completed S6 (2596 tests pass; validated by the user in the app). All slices done. Next: /feature-finish. -->
