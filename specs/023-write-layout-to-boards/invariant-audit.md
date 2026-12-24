# Invariant Audit: Write Layout to Boards

**Date**: 2026-12-24 | Produced by `/design`. Invariants are shortened; the ADRs hold the full text.

By source reading and grep. No tests were run. "Unknown" means not established here, not suspected broken. ADR-0020 (facility slot planning) is out of scope.

## ADR-0001: Save layout before bus writes

| Invariant | Status | Evidence |
|---|---|---|
| One writer (`sync::writer`) sends configuration to the bus | Drift | `write_config_value` (`commands/cdi.rs:3012`, registered at `lib.rs:440`) writes directly. Its wrapper `api/config.ts:23` has no caller |
| A connected Save writes only the rows it recorded | OK | `sync/writer.rs` `write_recorded_changes` filters on `recorded_ids` |
| "Written" means acknowledged, not read back | OK | `sync/writer.rs` `SaveWriteCounts::written` |

## ADR-0004: Layout facade

| Invariant | Status | Evidence |
|---|---|---|
| Components and routes import layout state only from `$lib/layout` | OK | No matching imports found; `facadeBoundary.test.ts` guards it (not run) |
| Display sites read through `effectiveLayoutStore` | Unknown | Not traced for every site; no `EditableBowtiePreviewStore` returned |
| Write entry points go through the facade | OK | Follows from the import boundary |
| The boundary covers all eight edit-bearing stores | OK | Same search, all eight names |
| `$lib/layout` re-exports no raw edit store | OK | `lib/layout/index.ts:47-48` exports only the two effective facades |
| Mismatches are derived, never stored | OK | `layout/facilities.rs:219,227` are error variants; no component reads `mismatchesStore` |

## ADR-0009: Placeholder factory and node proxy

| Invariant | Status | Evidence |
|---|---|---|
| One `NodeProxyHandle` enum | OK | `node_proxy.rs:576` |
| Registry keyed by `NodeKey` | OK | No map keyed by `NodeID` found |
| Live proxies hold no CDI | OK | `node_proxy.rs:309`; no `set_cdi_data` / `set_cdi_parsed` |
| Synthesized proxies own unsaved placeholder CDI | Unknown | Not traced; the feature skips placeholders |
| `placeholder.rs` is the only factory | OK | Production construction only at `placeholder.rs:79,135` |
| No key-prefix sniffing outside the carve-outs | Unknown | `layout/types.rs:502,516` test the prefix; not checked against the carve-out list |

## ADR-0011: Effective node facade

| Invariant | Status | Evidence |
|---|---|---|
| `effectiveNodeStore` is the only aggregate dirty signal | OK | `effectiveNodeStore.svelte.ts:263`; the others are per store |
| Consumers read it through the facade | OK | No `editCount` / `draftCount` reads outside it |
| Every layout-scoped store is in `layoutScopedParticipants` | OK | `layoutLifecycleOrchestrator.ts`; the seam entry lacked `mismatchRefreshOrchestrator` (corrected) |
| `closeLayout()` is the single close entry point | OK | `+page.svelte:783` passes the IPC into the orchestrator |
| `isConnected` is false after close | Unknown | Not traced |
| Event state is empty after disconnect | Unknown | `eventStateOrchestrator.ts:58` clears it; not every path traced |
| `isPersistableInLayout` is the only save predicate | OK | `effectiveNodeStore.svelte.ts:173,198` |

## ADR-0012: Draft layer

| Invariant | Status | Evidence |
|---|---|---|
| Layout files are written only by Save, or by journaled read-result writes | Drift | Also written by `save_layout_connections` (`commands/connection.rs:53`), Sync Panel effects (`commands/sync_panel.rs:849,887`) and legacy `save_layout` (issue #34) |
| Editable stores implement the four draft methods | Unknown | Not checked per store; this feature adds no editable store |
| Every draft store feeds `dirtyBreakdown` | OK | `effectiveNodeStore.svelte.ts:245-250` |
| Layout-mutation commands come only from the save orchestrator | Drift | `layout.svelte.ts:176,203` call legacy `save_layout` |
| No-op edits are suppressed | Unknown | Not checked per store |

## ADR-0015: Backend layout state

| Invariant | Status | Evidence |
|---|---|---|
| `LayoutState` is the only in-memory owner of layout documents | OK | No duplicate cache found |
| Save falls back to `LayoutState` for CDI | OK | `commands/layout_capture.rs:156`; tests at `state.rs:1054,1096` |
| Captured wins over saved | OK | `state.rs` `cdi_xml`, `config_tree`; test at `state.rs:980` |
| Live proxies emit no CDI | OK | `node_proxy.rs:309` |
| `node_registry.saved_trees` is a load-once cache | Drift | No such field exists any more; the ADR text is stale |
| `OfflineBowtieData` is gone | OK | Only comments remain, `commands/bowties.rs:359,400` |
| A confirmed bus write updates saved and captured together | OK today | `state.rs:447`. **This feature adds an exception** (finding F5) |
| Pending Changes have no backend row store outside `LayoutState` | OK | `commands/sync_panel.rs:702` |
| A decided row is removed in the same command | OK | `commands/sync_panel.rs:833` |
| Backend readers use `effective_config_tree` | Unknown | Not every reader checked |

## ADR-0016: Per-peer session actor

| Invariant | Status | Evidence |
|---|---|---|
| One session per peer; the registry is the only spawner | OK | `peer_session_registry.rs:275,407`; `reread/mod.rs:1037` is test code |
| Only VNI, InitComplete and AMD spawn a session | OK | `peer_session_registry.rs:345-366` |
| An alias change never re-spawns | OK | `peer_session_registry.rs:374-396` |
| One active exchange per peer | Unknown | Dispatch guards not traced |
| Outbound frames never use `send_direct` | Drift | `peer_session.rs:1635,1729`, tracked by issue #22 |
| One `TerminateDueToError` on a live wire | OK | Tests at `peer_session_cdi.rs:178`, `peer_session_config.rs:415` (not run) |
| None when the transport is wedged | OK | Tests at `peer_session_cdi.rs:491`, `peer_session_config.rs:684` (not run) |
| `TransportUnhealthy` maps one to one | OK | `peer_session.rs:206` |
| Live proxies cache no session handle | OK | `node_proxy.rs:114,153` are comments only |
| The registry owns its watcher's lifetime | OK | `peer_session_registry.rs:64,219`; `connection_session.rs:97` |
| Every configuration read holds `ConfigReadGuard` | OK | `commands/cdi.rs:2298`, `reread/mod.rs:585` |

## ADR-0019: JMRI as the compatibility target

| Invariant | Status | Evidence |
|---|---|---|
| New on-wire behaviour records its JMRI equivalent | Unknown | Past commits not checked; this feature adds none |
| Known divergences are listed in one place | OK | `aiwiki/architecture-health.md:30` |

## Seam audit dates

Bumped after a full re-check: Lifecycle Reset, Raw Config Bytes Hand-off. CDI Element Placement was already audited today.

Not bumped, because not every consumer was re-checked: Pending Changes, Layout In-Memory Persistence, Dirty Aggregation, Peer Session Ownership, Profile Tree Annotation.
