# Implementation Plan: Live Block and Signal State

**Branch**: `025-live-block-signal-state` | **Date**: 2026-12-27 | **Spec**: [spec.md](spec.md)
**Input**: Feature specification from `specs/025-live-block-signal-state/spec.md`

## Summary

Ask the boards for the state of each known block and signal, and show the answers.
The backend becomes the single owner of live state: it derives what to ask from the
held configuration, sends Identify Producer, reads replies and event reports in
arrival order, and publishes one snapshot of readings with a reason for each gap.
Screens render that snapshot. Decisions and alternatives are in
[research.md](research.md).

## Technical Context

**Language/Version**: Rust 2021, TypeScript with Svelte 5  
**Primary Dependencies**: Tauri 2, tokio, `lcc-rs`, `bowties-core`, SvelteKit 2; no new dependencies  
**Storage**: N/A (live state is not saved; no schema changes)  
**Testing**: `cargo test`, Vitest, bench check in [quickstart.md](quickstart.md)  
**Target Platform**: Windows, macOS and Linux desktop  
**Project Type**: Desktop application (Rust backend, web frontend, protocol library)  
**Performance Goals**: 16 standing blocks shown within 2 s of their board being found (SC-001)  
**Constraints**: queries only, nothing that can change the layout; no configuration reads for state; no retries on silence  
**Scale/Scope**: tens of blocks and signals; a few hundred queries at most

## Constitution Check

*GATE: checked before Phase 0 and again after Phase 1. Both pass.*

| Principle | Result |
|---|---|
| I, II Rust and Cargo | Pass. Existing crates only. |
| III Test-driven | Pass. The ledger and target rules are pure and tested first; the service is tested with frames; screens with Vitest. |
| IV Protocol correctness | Pass. Standard Identify Producer and replies; the difference from JMRI is recorded. |
| V UX first | Pass. Every gap has a visible reason; aspects are text as well as color. |
| VI TCP only | Not affected. The feature is independent of transport. |
| VII Event management | Pass. Frame-level tests stand in for a node; bench check before release. |

## Project Structure

### Documentation (this feature)

```text
specs/025-live-block-signal-state/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/readings.md
└── tasks.md              # /speckit.tasks
```

### Source Code (repository root)

```text
bowties-core/src/
├── readings/           # NEW: targets, ledger, readings and reasons (pure)
├── channel_events.rs     # lamp event mapping joins the block mapping
└── signaling/            # reuse detection events; expose mast aspect events

app/src-tauri/src/
├── readings.rs         # NEW: per-connection service: ask, listen, publish
├── connection_session.rs # starts and stops the service
├── events/router.rs      # remove event-report forwarding
└── commands/             # add get_readings; remove resolve_channel_event_ids

app/src/lib/
├── api/readings.ts                    # NEW
├── stores/readings.svelte.ts          # NEW: replaces eventState.svelte.ts
├── orchestration/readingsOrchestrator.ts  # replaces eventStateOrchestrator.ts
├── utils/channelState.ts               # reading-to-label only
└── components/
    ├── Railroad/ChannelsPanel.svelte   # aspect text and reasons
    ├── Panel/PanelCard.svelte          # reads the store
    ├── Facilities/                     # passes readings to the card and editor
    └── BlockSignals/                   # TrackDiagram aspects; shared head shape
```

**Structure Decision**: rules in `bowties-core`, bus work and lifecycle in the Tauri
backend, rendering in the frontend, per
`product/architecture/code-placement-and-ownership.md`. `lcc-rs` gains only an alias snapshot for lag recovery (S2).

## Delivery

The slices under [Architecture Assessment](#architecture-assessment) replace
these two steps.

1. **Occupancy on connect (Story 1)**: ledger, targets for blocks and lamps,
   service, store swap, reasons on existing screens.
2. **Aspects and trust (Stories 2 and 3)**: signal targets, pending-change rules,
   Channels panel text, track diagram drawing.

Alongside: a new ADR (live state has one backend owner; ask producers only), since
no existing ADR covers this; `aiwiki/` owners, flows and seams; user guide wording
per FR-015.

## Open Points For Design

None. Both assumptions in [research.md](research.md) were verified on 2026-12-27.

## Complexity Tracking

No constitution violations.

## Architecture Assessment

Assessed 2026-12-27. Findings F1 to F8 and the slice order were approved.

### Affected Modules

| Module | Layer | Impact | Notes |
|--------|-------|--------|-------|
| `bowties-core/src/readings/` | Backend domain | New | Targets, ledger, readings, reasons |
| `bowties-core/src/channel_events.rs` | Backend domain | Modified | One function for any channel's state events |
| `bowties-core/src/signaling/`, `facility_check/` | Backend domain | Modified | Shared saved signal to mast to aspect events |
| `app/src-tauri/src/readings.rs` | Backend service | New | Ask, listen, forget, publish |
| `app/src-tauri/src/layout_access.rs` | Backend | Modified | In-backend layout change subscription |
| `app/src-tauri/src/live_values.rs` | Backend | Modified | Tells the readings service of offline and removal |
| `app/src-tauri/src/connection_session.rs` | Backend | Modified | Starts and stops the service |
| `app/src-tauri/src/events/router.rs` | Backend | Modified | Event report forwarding removed |
| `readings` API, store, orchestrator | Frontend | New | Replace the event state pair |
| `ChannelsPanel`, `PanelCard`, `Facilities/`, `BlockSignals/` | Component | Modified | Render readings |
| `+page.svelte` | Route | Modified | Event resolution effect removed |

### Assessment Summary

One backend owner with pure rules in `bowties-core` and a mirroring frontend. No
duplicate owner and no conflict with an ADR's decision. The findings concern how
the service learns about changes and forgets old readings.

### Findings

**F1: Forgetting a board must not depend on who reported**
- Category: seam
- Affected: reading ledger
- Concern: entries are keyed by event and source node, so another node's report on a restarted board's events would survive.
- Decision: include. Forget every report on the events the board's channels own.

**F2: Two triggers are not bus frames**
- Category: seam
- Affected: readings service, `live_values.rs`
- Concern: "not responding" and "removed by refresh" cannot be seen on the bus stream.
- Decision: include. `live_values.rs` call sites notify the service. Restart is taken from the ordered stream only, so a late notice cannot wipe fresh replies.

**F3: Only one listener for layout changes**
- Category: depth
- Affected: `layout_access.rs`
- Concern: `LayoutChangeNotifier` has one emitter slot, used by the frontend announcement.
- Decision: include. Add an in-backend subscription (watch channel).

**F4: A layout reset can empty the mirror after the new snapshot**
- Category: locality
- Affected: readings store and orchestrator, lifecycle reset
- Concern: the backend sends only on change.
- Decision: include. Snapshots carry a sequence number, the highest wins, and the orchestrator fetches again after a reset.

**F5: Aspect events would be derived a third time**
- Category: duplication
- Affected: signaling, facility check
- Concern: Approach is needed only when a signal follows; asking all three could block an end signal.
- Decision: include. Extract and reuse the saved-signal derivation and `aspect_events_of`.

**F6: Channel event choice is split**
- Category: duplication
- Affected: command adapter, `channelStyles.ts`, `signaling/detection.rs`
- Concern: binding dispatch sits in the command adapter and the block mapping exists in TypeScript and Rust.
- Decision: include. One `bowties-core` function.

**F7: `live_state` collides with Live value**
- Category: locality
- Affected: all new modules
- Concern: `live_values` and the glossary's **Live value** mean something else.
- Decision: include. Code uses **readings**.

**F8: Records**
- Category: ADR
- Affected: ADRs, spec, glossary
- Decision: include. ADR-0021 written; FR-010 covers lamps; glossary has **Reading**. S1 rewrites the ADR-0011 invariant that names `eventStateStore` and retires **Event State Store**.

### Vertical Slices

**S1: The backend owns readings** `[REFACTOR]`
- Type: HITL (review the published contract)
- Layers: component, store, orchestrator, API, backend service, backend domain
- Blocked by: None
- Test: event reports reaching the backend give the same occupancy and lamp states on every screen as today; a layout reset leaves the screens filled.
- Acceptance: occupancy and lamps update as before, including reports received before configuration was read. The event state store, orchestrator, `resolve_channel_event_ids` and `lcc-event-state` are gone. ADR-0011 invariant, glossary, `aiwiki/` owners, flows and seams updated. Covers F4, F6, F7.

**S2: Occupancy shows on connect**
- Type: HITL
- Layers: protocol library, backend domain, backend service
- Blocked by: S1
- Test: a board found with a held tree is sent one Identify Producer per distinct event, and Valid answers from that board fill the reading.
- Acceptance: blocks and lamps show state with nothing moving; nothing but Identify Producer is sent; stream lag drops reports and asked marks, reloads board identity and asks again. Adds the JMRI difference to `aiwiki/architecture-health.md`. SC-001.

**S3: Readings follow the boards**
- Type: AFK
- Layers: backend domain, backend service
- Blocked by: S2
- Test: restart, offline, removal, disconnect, and channel or facility changes each forget or ask as in research R6, including another node's reports on a restarted board's events.
- Acceptance: no earlier reading survives a restart or loss; new channels fill in without reconnecting. Covers F1, F2, F3. SC-003.

**S4: Every gap says why**
- Type: AFK
- Layers: backend domain, component
- Blocked by: S3
- Test: each reason in the data model appears on screen for its cause, first match winning.
- Acceptance: the reason is visible for every unavailable block and lamp, including "Changes not yet written". SC-006.

**S5: Signal aspects in text**
- Type: AFK
- Layers: backend domain, backend service, component
- Blocked by: S4
- Test: a composed facility's signals show Stop, Approach or Clear; a signal with no following signal is not blocked by a missing Approach event.
- Acceptance: the Channels panel and the ABS card name each aspect or the reason; a pending lamp-only change names the aspect and marks the appearance not current. Covers F5.

**S6: Aspects on the track diagram**
- Type: HITL (the drawing)
- Layers: component
- Blocked by: S5
- Test: summary mode draws each signal as its signal type with the lit lamps, turned toward its head end, with the aspect named for screen readers; no lamps when unavailable or not current.
- Acceptance: eight signals over four blocks are readable (FR-007, FR-007a, FR-008).

### Deferred Improvements

None new. Moving event fan-out into `lcc-rs` is already issue #23.

### Architecture Decisions

[ADR-0021](../../product/architecture/adr/0021-backend-owns-readings.md): readings have one backend owner; ask producers only.
