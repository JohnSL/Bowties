# Workflow Module Participation

Which modules participate in each major workflow. For full ownership rules, see `product/architecture/`.

---

## Node Discovery
- **Route:** `+page.svelte` (discovery modal lifecycle)
- **Orchestrator:** `discoveryOrchestrator.ts`
- **Store:** `nodeInfo.ts`, `nodes.ts`
- **API:** `tauri.ts`
- **Backend:** `commands/discovery.rs` (`discover_nodes`, `register_node`, `query_snip_*`, `query_pip_*`)
- **lcc-rs:** `discovery.rs` (alias allocation, node probing)
- **Invariant — live-only inputs:** `handleDiscoveredNode`, `refreshReinitializedNode`, and `reconcileRefreshState` must receive only live-node `DiscoveredNode[]` arrays (i.e. `liveNodes`, not `nodes`/`allEntries`). Placeholder entries have `node_id: []`, which crashes `keyOf()`→`nodeKey("")`. `replaceLiveRoster` also skips entries with empty `node_id` as a belt-and-braces defense.
- **Invariant — off-bus saved node visibility:** After each `replaceLiveRoster` in the discovery and refresh handlers, `nodeRoster.injectOffBusSavedNodes(savedNodeIds)` synthesizes `NotResponding` entries for saved layout nodes not present on the bus. Also called after `probeForNodes()` to cover the "all nodes offline" case where no discovery events fire. Idempotent; overwritten when a node later responds.

## Disconnect / Offline Fallback
- **Explicit path:** `syncSessionOrchestrator.svelte.ts` (`disconnect()` → `disconnectWithOfflineFallback()` → `disconnect_lcc`)
- **Unexpected path:** `TransportActor` publishes typed `TransportTermination`; backend `ConnectionSession` atomically claims and cleans the active session, then emits `lcc-connection-lost`; `SyncSessionOrchestrator.connectionLost()` applies the same offline fallback without calling `disconnect_lcc` again.
- **Transition matrix:** `lifecycleTransitionMatrix.ts` (`resolveDisconnectTransition`)
- **Paths:** `rehydrated_offline` (layout + snapshots → rehydrate), `preserved_layout` (layout, no snapshots → clear live state), `cleared_to_connection` (no layout → clear + show dialog)
- **Lifetime invariant:** Explicit disconnect and unexpected termination compete for one session claim. Exactly one path owns cleanup; only unexpected loss emits `lcc-connection-lost`, and duplicate frontend loss notifications are ignored.
- **Sidebar invariant:** The `rehydrateOffline` callback in `+page.svelte` calls `configSidebarStore.pruneToAvailableNodes()` *after* hydration to keep the selection if the node survived into the offline roster. The `clearLiveState` callback calls `configSidebarStore.reset()` unconditionally (no nodes survive when there are no snapshots).

## SNIP / PIP Query
- **Orchestrator:** `discoveryOrchestrator.ts` (embedded in discovery; also `reconcileRefreshState()`)
- **Store:** `nodeInfo.ts`
- **API:** `tauri.ts`
- **Backend:** `commands/discovery.rs` (`query_snip_single/batch`, `query_pip_single/batch`, `verify_node_status`)
- **lcc-rs:** `snip.rs`, `pip.rs`

## CDI Download
- **Component:** `CdiDownloadDialog.svelte`
- **Orchestrator:** `cdiDialogOrchestrator.ts`
- **API:** `cdi.ts`
- **Backend:** `commands/cdi.rs` (`download_cdi`, `get_cdi_xml`, `cancel_cdi_download`) — thin intent translator. Resolves a `PeerSessionHandle` via `state.sessions` (fetch-per-call) and dispatches `PeerCommand::DownloadCdi`; per-peer FIFO serialisation is structural inside the actor (`PeerSession::cdi_pending`). `cancel_cdi_download` snapshots every session via `PeerSessionRegistry::snapshot_handles()` and dispatches `PeerCommand::Cancel` to each (global-cancel semantic preserved). **S3 (2026-07-08, ADR-0018):** retired `bowties_core::cdi_inflight::CdiInflightRegistry` and `AppState::cdi_download_cancel`.
- **lcc-rs:** `peer_session.rs::ActiveExchange::CdiDownload` (multi-chunk state machine, DR-with-resend-OK retry, OIR-terminal decode, per-chunk timeout with one `TerminateDueToError` emission per exchange), `protocol/memory_config.rs`, `protocol/datagram.rs`, `cdi/parser.rs`. `discovery.rs::read_cdi_cancellable_with_stats` is `#[deprecated]` — remains as a shim for external `LccConnection` consumers, retired in S5.

## Config Read Session
- **Route:** `+page.svelte` (progress modal lifecycle)
- **Component:** `DiscoveryProgressModal.svelte` (per-node progress through the shared `NodeProgressList.svelte` + building-catalog phase)
- **Orchestrator:** `configReadSessionOrchestrator.ts` (session lifecycle, phase transitions), `configReadOrchestrator.ts` (eligibility, sequential read + tree reload)
- **Store:** `configReadStatus.ts`
- **API:** `config.ts`
- **Orchestrator (acquisition):** `configAcquisitionOrchestrator.svelte.ts` creates a `readId` per node read and cancels by it (Spec 022 S2).
- **Backend:** `commands/cdi.rs` (`read_all_config_values` — acquires `config_read_guard`, runs `BoardRead` (no state change), commits through `config_read.rs::commit_first_read` only when the read is Complete; emits `BuildingCatalog` status on last node before event-role exchange and catalog build, `get_node_tree`, `cancel_config_reading(readId)`)
- **lcc-rs:** `protocol/memory_config.rs`, `protocol/datagram.rs`

## Node Re-read (Spec 022)
- **Component:** `NodeOverview.svelte` (Re-read / Cancel, no Retry, result summary with each changed field, old → new, and a `focusField(treePath)` link; emits intents), `NodeEntry.svelte` (second line: progress, then the brief result)
- **Route:** `+page.svelte` (gathers the facts for `utils/rereadEligibility.ts` — placeholder, offline, this node reading, another node reading, first-read acquisition, Sync Panel applying, `effectiveNodeStore.hasUnsavedEditsForNode` — and shows `rereadBlockMessage`; wires intents; `focusField` → `configFocusStore.focusConfigField`)
- **Orchestrator:** `nodeRereadOrchestrator.ts` (one re-read per node, readId, progress subscription, cancel (the store restores the pre-read session), 3 s flash; replaces the node's entry in `layoutNodeSnapshotsStore` from the returned snapshot; on a staged result feeds `capturedChangesStore`)
- **Store:** `nodeReread.svelte.ts` (session state per node, change list, `anyReading`; layout-scoped participant). `SyncPanel.svelte` disables Apply while `anyReading` ("Configuration re-read in progress"), `capturedChanges.svelte.ts` (dirty bucket; Discard → `discard_captured_changes`)
- **API:** `api/reread.ts` (`rereadNodeConfig`, `listenRereadProgress`)
- **Backend:** `commands/reread.rs` → `reread/mod.rs` (eligibility, offline/CDI checks, `config_read_guard`, `BoardRead` emitting `node-reread-progress`, `apply_reread_read`)
- **Live values (Spec 023 S5):** values of fields excluded from the layout are never compared or staged. After the layout lock is released, `deliver_reread` stores them on the board's proxy and `node-tree-updated` is sent, even when nothing was staged. `get_node_tree` overlays them.
- **Core:** `reread::reconcile_reread` (saved snapshot leaves vs fresh tree by path; S6: groups each change Unmanaged / ManagedCompatible / Mismatch from `managed_fields::check_expectations` against the fresh tree, and sets `hidden`), `layout::update_node_captured_at` (no changes: journaled `capturedAt` write), `LayoutState::install_reread` / `effective_pending_changes` / `pending_changes_to_save` / `commit_dispositions` / `discard_unsaved_captures` (changes: staged in captured, committed on Save, dropped on Discard)

## Write Layout to Boards (Spec 023, only with `BOWTIES_ADVANCED=1`)
- **Menu:** `menu.rs` optional Tools item → `menu-write-layout-to-boards` → `menuListeners.ts` → `+page.svelte`
- **Component:** `BoardWrite/BoardWriteDialog.svelte`
- **Orchestrator:** `boardWriteOrchestrator.ts` (unsaved-changes check, run id, cancel, overwrite); `syncSessionOrchestrator.svelte.ts` starts no automatic session while the dialog is open
- **Store:** `boardWrite.svelte.ts` (layout-scoped participant)
- **API:** `api/boardWrite.ts` (`compareLayoutToBoards`, `writeLayoutToBoards`, `listenBoardWriteProgress`), `api/cdi.ts` (`cancelConfigReading`)
- **Backend:** `commands/board_write.rs` → `board_write/mod.rs` (identity check of every board, then `BoardRead` and `bowties_core::board_compare` for each ready one, emitting `board-write-progress`; holds `config_read_guard` for the whole run and never changes the layout; keeps the result as `LastComparison`). Overwrite: `write_layout` → `sync::writer::write_board_fields` per board → one Update Complete per written board (step shared with `apply_write_effects`)

## Profile Tree Annotation
- **Bootstrap/refinement source:** `profile-extractions/<node>/event-roles.json` classifies exact EventId `childFields`; `.claude/skills/_lib/profile_tools.py assemble` validates capture-derived event roles and relevance rules into a `*.bootstrap.profile.yaml` candidate.
- **Graduation and bundling:** after a candidate is graduated, `app/src-tauri/profiles/*.profile.yaml` is the durable authored product and runtime source of truth. Shipping profiles are maintained directly rather than regenerated wholesale from extraction artifacts. Runtime contract tests own bundled behavior against CDI fixtures; assembler unit tests independently own bootstrap generation behavior.
- **Runtime owner:** `bowties-core::profile::annotate_tree` resolves each path. Event-role segment/group declarations may apply broadly. Field presentation supports exact integer leaves and eligible non-replicated groups; group controls fan out only to immediate integer-leaf children. Exact leaf presentation overrides its immediate parent group, which overrides the CDI hint; invalid targets surface in `AnnotationReport.warnings`.
- **Consumers:** live config trees (`commands/cdi.rs`), offline/captured trees (`commands/layout_capture.rs`), and role-filtered channel-event resolution (`bowties-core::channel_events`).
- **Invariant:** mixed-role children under one CDI group must be separate leaf targets. A replicated group suffix such as `Rule#2` selects an instance; it does not identify a role-bearing sibling. Presentation declarations never recurse from groups or selectors.

## Config Editing (Online)
- **Route:** `config/+page.svelte`
- **Component:** `ElementCardDeck/`, `ConfigSidebar/`
- **Orchestrator:** `configDraftOrchestrator.ts`
- **Store:** `configChanges.svelte.ts`, `configEditor.svelte.ts`
- **API:** `config.ts`
- **Backend:** drafts stay in the frontend until Save; `commands/layout_capture.rs` `save_layout_with_bus_writes` → `bowties-core` `sync::writer::write_recorded_changes` via `commands/sync_panel.rs` `LivePort` (Spec 020 E3b-1)
- **lcc-rs:** `protocol/memory_config.rs`

## Config Editing (Offline)
- **Route:** `config/+page.svelte`
- **Orchestrator:** `configDraftOrchestrator.ts` (`stageDraftsForOfflineSave()`)
- **Store:** `configChanges.svelte.ts`, `pendingChanges.svelte.ts`
- **API:** `sync.ts`
- **Backend:** `commands/sync_panel.rs` (`record_pending_changes`, `revert_pending_change`)
- **No protocol** — local-only until sync apply

## Configuration Target Navigation
- **Producers:** `Bowtie/ElementEntry.svelte`, `Facilities/SlotCard.svelte` through `FacilityCard.svelte`, and `Railroad/ChannelRow.svelte`.
- **Resolver:** `utils/channelConfigNavigation.ts` translates supported channel bindings into CDI-aware `ConfigTarget[]`; `types/nodeTree.ts::buildPathLabel` and its shared instance-aware traversal resolve labels and replicated paths.
- **Store:** `configFocus.svelte.ts` owns the one-shot `{nodeId, elementPath}` navigation request.
- **Route consumer:** `+page.svelte` switches to Config, selects the node/segment, resolves replicated-group pill selections, and clears the request.
- **Degradation invariant:** missing cached tree, connector profile, or target path leaves plain non-navigable location text; presentation components never synthesize a guessed path.

## Layout Open / Save
- **Route:** `+page.svelte` (`saveCurrentCaptureToFile` — save path; `openLayoutAction` — open path)
- **Orchestrator:** `offlineLayoutOrchestrator.ts` (calls `buildBowtieCatalog` after offline hydration), `saveLayoutOrchestrator.ts` (tested save→rebuild→clean sequence)
- **Store:** `layout.svelte.ts`, `bowtieMetadata.svelte.ts`, `layoutOpenLifecycle.ts`, `bowties.svelte.ts` (receives offline catalog via `setCatalog`), `configSidebar.ts` (reset on layout open/close)
- **API:** `layout.ts`, `bowties.ts`
- **Backend:** `commands/bowties.rs` (`load_layout`, `save_layout`, `build_bowtie_catalog_command` — offline fallback via `OfflineBowtieData`), `commands/layout_capture.rs` (`create_new_layout_capture`, `capture_layout_snapshot`, `build_offline_node_tree`, `close_layout`; snapshot tree-walking delegates to `bowties_core::layout::capture`)
- **State:** `state.rs` (`OfflineBowtieData` — config values, profile roles, CDI XML accumulated per node during offline tree build). `node_registry.rs` (`saved_trees` — config trees built from saved snapshots during layout open; seeded into live proxies on bus rediscovery so previously-captured config is the base layer).
- **Save As:** `+page.svelte` opens `NewLayoutDialog`, then `saveLayoutAsOrchestrator.saveLayoutAs` runs `switch_to_layout_copy` (`commands/layout_capture.rs` → `bowties_core::layout::copy_layout` + `LayoutState::relocate`) and then the ordinary offline save against the copy, connected or not. No board writes.
- **Inventory reload invariant:** the route loads channels and facilities when a layout *becomes* active, not on every active-context change. A reload drops unsaved channel and facility edits, which Save As must carry into the copy.
- **Sidebar clearing:** `openOfflineLayoutWithReplay` resets sidebar before hydration; `resetLayoutStateForNoLayout` resets sidebar during teardown. Both use injected `resetSidebar` callback.
- **Save invariant:** `saveCurrentCaptureToFile` must call `buildBowtieCatalog` after `saveLayoutFile` to rebuild the catalog with merged metadata (names, tags, role classifications). Without this, the stale pre-save catalog is used and bowties appear incomplete.
- **Save invariant — no partial downgrade:** `save_layout_directory` never persists a `Partial` snapshot when a `Complete` previous snapshot exists for the same node. The previous snapshot is preserved as-is. This prevents data loss when a saved node is on the bus but hasn't been config-re-read.
- **Save invariant — snapshot cache:** After a successful save, `saveLayoutOrchestrated` returns `nodeSnapshots` (from the backend `SaveLayoutResult`). `+page.svelte` caches these in `currentLayoutSnapshots` so the disconnect transition matrix sees `hasSnapshots: true` and takes the `rehydrated_offline` path. Without this, saves that create new snapshots leave the cache stale and disconnect falls through to `preserved_layout` (which clears all nodes).
- **Drafts-cleared-on-save invariant (ADR-0004 / spec 013 S2c):** `saveLayoutOrchestrator` clears `configChangesStore` drafts after the catalog has been rebuilt and persisted (`clearPersistedDrafts` callback injected from `+page.svelte`). The merge in `buildEffectiveBowtiePreview` no longer has a fast/slow branch — it is one derivation, so stale drafts can no longer pin a stale tree-scan view while the catalog swap is in flight. This eliminates the "blank diagram during save" failure mode.
- **Journaled in-place writes (ADR-0006 / spec 013 S2e):** every layout mutation (full save and partial offline-change / snapshot updates) routes through `layout/journal.rs::execute`. The companion directory is never renamed during a save; files are overwritten in place under a `.save-in-progress` marker + `.restore/` backup mirror. `read_capture` calls `recover_if_needed` first and surfaces `recovery_occurred` up to `OpenLayoutResult`, which `+page.svelte` translates into a "Previous save was interrupted and has been restored." toast.
- **No protocol** — YAML snapshot I/O

## Bowtie Catalog Build
- **Route:** `+page.svelte` (trigger on startup/changes)
- **Orchestrator:** `offlineLayoutOrchestrator.ts` (offline path)
- **Store:** `bowties.svelte.ts` — `bowtieCatalogStore` holds the catalog; `buildEffectiveBowtiePreview()` is the **single** merge derivation (catalog × tree × metadata × layout). Per ADR-0004 the merge is consumed only by `$lib/layout/effectiveLayoutStore`; components and routes never call it directly.
- **Facade:** `$lib/layout/effectiveLayoutStore` is the sole read surface for components/routes. It composes `buildEffectiveBowtiePreview()` with the `hasPendingDeletion` filter and adds the leaf-level resolvers (`effectiveRole`, `effectiveValue`, `slotsByRole`, `isSlotFree`, `usedInMap`).
- **API:** `bowties.ts`
- **Backend:** `commands/bowties.rs` (`build_bowtie_catalog_command`, `query_event_roles`, `get_bowties`)

## Sync Session (Classification)
- **Route:** `+page.svelte`
- **Orchestrator:** `syncSessionOrchestrator.svelte.ts`
- **Store:** `syncPanel.svelte.ts`
- **API:** `sync.ts`
- **Backend:** `commands/sync_panel.rs` (thin coordinator; delegates scoring to `bowties_core::sync::classifier`, CDI field resolution to `bowties_core::sync::field_meta`, change helpers to `bowties_core::sync::changes`)

## Sync Apply
- **Orchestrator:** `syncApplyOrchestrator.ts`, `syncPanelViewOrchestrator.ts`
- **Store:** `pendingChanges.svelte.ts`, `syncPanel.svelte.ts`
- **API:** `sync.ts`
- **Backend:** `commands/sync_panel.rs` (bus I/O and AppState coordination; value conversion via `bowties_core::sync::field_meta`); every write goes through the one Pending Change writer, `bowties_core::sync::writer` (shared with a connected Save)
- **lcc-rs:** `protocol/memory_config.rs` (applies writes)

## Connector Selection
- **Route:** `+page.svelte` (confirmation dialog before board change when channels affected)
- **Orchestrator:** `connectorSelectionOrchestrator.ts`
- **Store:** `connectorSelections.svelte.ts`, `nodeTree.svelte.ts`, `channels.svelte.ts` (step 4)
- **Util:** `connectorConstraints.ts`, `connectorLeafDecision.ts`, `connectorSlotSelectors.ts`, `channelDefaults.ts` (step 4)
- **API:** `connectorProfiles.ts`, `channels.ts` (save-time only per ADR-0012)
- **Backend:** `commands/connector_profiles.rs`, `commands/channels.rs` (`create_channels`, `rename_channel`, `delete_channels` — invoked only by save workflow), `profile/loader.rs`, `profile/resolver.rs`
- **Steps:** 1. Update slot selection → 2. Refresh node tree → 3. Repair compatibility (`repairConnectorCompatibility`: stages the first allowed value for forbidden connector-governed values; this trigger only — tree reloads, config reads and field edits call `refreshConnectorCompatibilityWarnings`, warnings only, so node-sourced forbidden values stay Spec 022 mismatches) → 4. Remove old channels for slot + auto-create new channels from board `channelInputs` metadata in-memory (Spec 015 / S3+S5, ADR-0012). Route shows confirmation dialog before step 1 when existing channels would be affected. Backend IPC is deferred to save.

## Managed-field Mismatch Refresh (Spec 022 S6)
- **Trigger:** a draft change (config drafts, facility / channel / node-mode selection deltas), the backend `layout-state-changed` event (any `LayoutState` write: open, close, Save, Discard, Sync Apply, Pending Change edits, re-read, draft sync), or a layout open
- **Orchestrator:** `mismatchRefreshOrchestrator.svelte.ts` (started by `+page.svelte`; `$effect.root` watch of the draft signature → debounced `syncLayoutDraftsToBackend`; event coalescing; one serialized pump for push, fetch and managed-field loads; generation guard on reset; layout-scoped participant)
- **API:** `api/reread.ts` `getLayoutMismatches`, `getManagedFields`, `listenLayoutStateChanged`
- **Backend:** `commands/reread.rs` (`get_layout_mismatches`, `get_managed_fields`) → `bowties_core::managed_fields`; `layout_access.rs` `LayoutWriteGuard` sends `layout-state-changed`
- **Store / facade:** `stores/mismatches.svelte.ts` (latest revision wins) → `effectiveLayoutStore.mismatchesForNode` / `mismatchesForChannel` / `mismatchAt` / `managedFieldsForNode`
- **Views:** `NodeOverview`, `NodeEntry` (via `ConfigSidebar`), `ChannelRow` (via `ChannelsPanel`), `TreeLeafRow`

## Restore a Managed-field Mismatch (Spec 022 S7)
- **Trigger:** Restore on a `NodeOverview` mismatch row or beside the `TreeLeafRow` mismatch chip (disabled while any re-read runs)
- **Orchestrator:** `mismatchResolutionOrchestrator.restoreMismatch` → `parseLeafValue` → `configEditor.applyEdit` (config draft)
- **Then:** the debounced draft push (Managed-field Mismatch Refresh) clears the mismatch; Save promotes the draft to a Pending Change (`stageConfigDraftsAsPendingChanges`) and writes it when connected, or the Sync Panel applies it later. Discard drops the draft and the mismatch returns.

## Bowtie Metadata Editing
- **Store:** `bowtieMetadata.svelte.ts`
- **API:** `bowties.ts`
- **Backend:** `commands/bowties.rs` (`set_bowtie_metadata`)
- **No orchestrator** — direct store → backend

## Traffic Monitoring
- **Route:** `traffic/+page.svelte`
- **Component:** `TrafficMonitor.svelte`
- **Store:** `traffic.ts` (live stream)
- **Backend:** `traffic/mod.rs`, `events/router.rs`
- **lcc-rs:** `protocol/frame.rs` (GridConnect decode)

## Placeholder Board Lifecycle (Spec 014 / S8.8–S8.13)
- **Route:** `+page.svelte` (add/delete menu items, `canAddPlaceholderBoard`/`canDeletePlaceholderBoard` gates)
- **Component:** `AddBoardDialog.svelte` (profile picker)
- **Orchestrator:** `placeholderBoardOrchestrator.ts` (`addPlaceholderBoard` calls factory IPC + seeds roster; `deletePlaceholderBoard` with confirm gate)
- **Store:** `nodeRoster.svelte.ts` (`addPlaceholder`, `removePlaceholder`, `markPlaceholdersPersisted`, internal `_profileStems` map)
- **API:** `layout.ts` (`addPlaceholderBoardIpc`, `getNodeTree`)
- **Backend:** `placeholder.rs` (factory: `synthesize`, `reconstitute`), `commands/placeholders.rs` (`add_placeholder_board` IPC)
- **Registry:** `node_registry.rs` / `node_proxy.rs` — `Synthesized(SynthesizedNodeProxy)` variant inserted by factory
- **Save path:** unified with real nodes via `AddNode { node_key }` delta → `layout_capture.rs` one-arm save flow
- **No protocol** — factory synthesizes what the bus would have read

## Unsaved Changes Guard
- **Orchestrator:** `unsavedChangesGuard.ts`
- **Store:** `changeTracker.svelte.ts`, `configChanges.svelte.ts`
- **Component:** `DiscardConfirmDialog.svelte`
- **Discard:** `SaveControls` → `discardLayoutEdits()` (`layoutDiscardOrchestrator.ts`, via `$lib/layout`) → `layoutEditParticipants` in fixed order (Spec 021 S6). Placeholder add/delete is not undone yet (S7).
- **Window close:** `+page.svelte` `onCloseRequested` always prevents native close, checks `hasUnsavedPromptChanges`, shows the unsaved dialog when dirty, calls `disconnect_lcc` IPC for graceful LCC teardown before exiting. Menu Exit uses the same `promptUnsaved` + disconnect path.

## Native Menu Wiring (S4)
- **Route:** `+page.svelte` — builds the `MenuEnableInputs` snapshot in a reactive `$effect`, supplies `MenuActionHandlers` bodies, pushes enable bits via `update_menu_state` IPC
- **Util:** `menuEnableState.ts` (`computeMenuEnableState` — pure enable policy)
- **Orchestrator:** `menuListeners.ts` (`registerMenuListeners` — owns the `menu-*` listen/teardown lifecycle)
- **Keyboard:** `menuShortcuts.ts` (`installMenuShortcuts` — Ctrl/Cmd accelerator bindings)
- **Backend:** `update_menu_state` IPC command (native menu item enable/disable)

## Information Channel Inventory (Spec 015)
- **Route:** `+page.svelte` — 3rd tab ("Railroad") in segmented control; renders `RailroadPanel`
- **Component:** `Railroad/RailroadPanel.svelte` → `ChannelsPanel.svelte` → `ChannelRow.svelte`; facilities render `PanelCard` or the ABS `FacilityCard`, without legacy slot pickers.
- **Store:** `channels.svelte.ts` (`channelsStore` — hydrated on layout open, reset on close)
- **API:** `channels.ts` (`listChannels`, `createChannels`, `renameChannel`, `deleteChannels`)
- **Backend:** `commands/channels.rs` (`list_channels`, `create_channels`, `rename_channel`, `delete_channels`)
- **Core:** `bowties-core/layout/channels.rs` (`InformationChannel`, `ChannelsDocument`)
- **Lifecycle:** `layoutLifecycleOrchestrator.ts` resets `channelsStore` on layout close (S6)
- **Save flush:** `+page.svelte` save handler calls `deleteChannels` → `createChannels` → `renameChannel` for pending drafts, then re-reads authoritative state

## Block, Lamp and Signal Readings (Spec 016, rebuilt by Spec 025)
- **Start:** `app/src-tauri/src/state.rs` connect path starts `readings::ReadingsService` with the transport handle (it subscribes to `subscribe_all`) before the event router, so it hears every frame; `connection_session.rs` stops it, which publishes an empty snapshot.
- **Bus:** event reports and Producer Identified answers, taken in arrival order. The service maps aliases to node IDs from the same stream and ignores our own alias. Once a board is found (Verified Node, AMD, Initialization Complete) it sends Identify Producer for that board's events, once per distinct event. Initialization Complete forgets a board and asks again; Alias Map Reset forgets it until it is heard from again. `live_values::mark_not_responding` and `remove_board` are not bus frames, so they call `ReadingsBoard::board_lost`, and the service hears queued frames before forgetting. Forgetting knows only the events of current targets. On lag it drops reports and ask times, reloads identity from `TransportHandle::alias_map_snapshot` and asks again.
- **Layout:** `layout_access::LayoutChangeNotifier::subscribe` tells the service to recompute targets from `effective_channels` and the held `config_tree`.
- **Core:** `bowties-core/readings` (`derive_targets`, `ReadingLedger`, `channel_readings`); event choice from `channel_events::channel_state_events` for blocks and lamps, and from `signaling::compiler::signal_state_events` for signals.
- **Publish:** `readings-changed` (whole snapshot, app-wide `sequence`) and `commands/readings.rs` `get_readings`.
- **Frontend:** `api/readings.ts` → `orchestration/readingsOrchestrator.ts` (listen; fetch on start and after a layout reset) → `stores/readings.svelte.ts` (highest sequence wins).
- **Screens:** `ChannelsPanel`, `PanelCard` and `FacilitiesSection` (through `BlockSignals/occupancy.ts`) render readings; `utils/channelState.ts` owns the label and class, including every reason's wording (Spec 025 S4). A missing reading is "Unknown"; without a connection every channel reads "Not connected", the one reason the frontend adds.

## Automatic Block Signals (Spec 020)
- **Entry:** `FacilitiesSection.svelte` lists Automatic Block Signals beside Panel and a disabled Interlocking Plant. Selecting it opens the guided editor, named with the accepted Add facility name.
- **Blocks:** `BlocksStep` lists detected blocks in travel order for the selected direction, with placeholder turnouts under the block that contains them and a row "⋯" menu (`RowMenu`) to join a block to the one above. Live occupancy comes from `FacilitiesSection` and shows as unavailable without a reading. Blocks offers One direction (default) or Both directions, which derives a second, independent chain (`run: againstList`); APB is disabled. End chips on the shared `TrackDiagram` open `EndChipMenu` ("Choose a Plant…" disabled). Add block opens `SelectBlockPicker` (`SearchableSingleSelectDialog`).
- **Aspects / Appearance:** `AspectsStep` selects a signal and shows settings (out-of-scope choices disabled) and the backend's rules; `AppearanceStep` chooses one of five signal types (`setSignalType`, create and edit), draws the head with `SignalHeadPreview` and tabulates the lit lamps from the preview's `lampSets`; other settings are disabled.
- **Wiring:** `WiringStep` picks the Signal LCC ("Runs on", `SearchableSingleSelectDialog`), a pin for each lamp of the signal type, one at a time or by header (`placeHeader`, `utils/headerPins.ts`), from `preview.outputHosts`; when wiring is complete the orchestrator runs `composeBlockSignals` (zero writes, generation-guarded, wiring node's unsaved edits in the request) and shows blocking issues ("Choices needing attention"). A new preview makes checks out of date; a check never makes a preview out of date, and none starts while a preview is pending (separate preview and check generations). The editor has four steps; a Review step is deferred (slices.md E3r), so Done sits on Wiring.
- **Done:** `finish()` → `facilityOrchestrator.createBlockSignalsFacility`: sync facility/channel drafts → fresh compose → on issues stage nothing → create the `signal-indication` channel, `addFacility` with the `blockSignals` record (editor facility ID), attach to `signals`, `applyConfigEdits` → editor closes. Failure rolls everything back.
- **Save:** the facility, channel and configuration edits ride the existing draft layer: Save toolbar, unsaved-changes breakdown and close prompts; every Save records the configuration edits as Pending Changes (layout); Discard drops all three. a connected Save and the Sync Panel write them through the one writer, `bowties-core/src/sync/writer.rs` (E3b-1). Each row records the facility that staged it (`origin`), which drives the card's per-board outcome (`utils/facilityWriteOutcome.ts`).
- **Edit (E2a):** FacilityCard "Edit" (ABS only) → `startEditBlockSignalsEditor(facilityId)` → `syncDraftsForComposition` → IPC `get_facility_edit_seed` (core `saved_block_signals_input`; S8) seeds every step with the line and wiring, stale responses dropped (mode `edit`, saved facility ID; heading "Edit Automatic Block Signals · <name>"). Preview and compose for an existing facility ID read its record from the effective layout: saved signal IDs win by protected block (`chain.rs`), and the compiler recompiles into the record's claimed slots (`own_claims`), ignoring the facility's own pins. Done → `facilityOrchestrator.updateBlockSignalsFacility` (shared pipeline with create): replace the record, rename facility/channels, `channelsStore.rebindChannel` with compose's `style` (so a type change re-styles the channel; Spec 024 S5), stage edits (unchanged values no-op). Discard restores the saved record, pins and edits.
- **Remove (E2b; Spec 021 S4):** FacilityCard or PanelCard "Remove" → `FacilitiesSection` → `facilityOrchestrator.previewFacilityRemoval` (sync, `composeFacilityRemoval`, nothing staged) → `Facilities/FacilityRemoveDialog` (one clause per board from the returned `claims` via `utils/facilityRemovalText.ts`) → `removeFacility({facilityId, leaveBoard, previewedClaims})`: compose again, refuse on issues or a changed plan, reset only the claimed slots, drop the facility and its signal or lamp channels; blocks and hardware-owned block-detection channels stay.
- **Across boards (E3, E5):** the compiler and `logic_placement.rs` run per board (ADR-0020); a signal may protect blocks detected on another board, and writes still go through the one writer, board by board.
- **Railroad card diagram:** `FacilitiesSection` `$effect` → `facilityDiagramOrchestrator.sync(facilities)` (inside `untrack`) fetches `previewBlockSignals` for each new or changed ABS record (request = the `line` from IPC `get_facility_edit_seed` after `syncDraftsForComposition`, the same core mapping the editor's `startEdit` uses; S8) into `facilityDiagramsStore`; `FacilityCard` draws `TrackDiagram` in summary mode with occupancy from `blockOccupancyMap`. Reset on layout change via `layoutScopedParticipants`.
- **Facts and policy:** `app/src-tauri/src/signaling/mod.rs` (preview) and `compose.rs` (compose) read the effective layout and configuration; `bowties-core/src/signaling/chain.rs` derives signals and rules; `compiler.rs` compiles the terminal recipe; `slots.rs` finds free masts/Logic and resolves CDI paths.

## Legacy Block Indicator Conversion (Spec 021 S5)
- **Core read:** `layout/io.rs::read_layout_capture` normalizes references, then `layout/panel_migration.rs::migrate` converts the aggregate without compiling or allocating events. `LayoutState::from_loaded` receives the result.
- **Listings:** Tauri `list_facilities` / `list_channels` return the saved converted `LayoutState` projection; open/list expose the optional conversion summary.
- **Lifecycle:** `offlineLayoutOrchestrator` calls `facilitiesStore.beginOpen` after successful open. `facilitiesStore` counts its migration marker in the existing facility dirty bucket; `saveLayoutOrchestrated` acknowledges after successful Save. Discard keeps panels; an equivalent reload stays acknowledged, actual reopen starts conversion again.
- **Consumers:** `+page.svelte` shows counts and explicit warning toasts once per open; Railroad renders existing Panel cards, Save and close use the aggregate dirty breakdown, and Bowties retains old names. Conversion creates no configuration drafts or Sync work.
- **Retirement:** Block Indicator composer/API/IPC, slot picker components and route handlers are gone. Panel/ABS transactions, cascade membership detach and manual bowtie editing remain.

## Panel (Spec 021)
- **Entry:** `FacilitiesSection.svelte` lists the core `panel` template in Add facility. Block Indicator is migration input only. Confirming a name → `panelEditorActions.startPanelEditor(name)`; nothing is created until Done.
- **Blocks:** `Panel/BlocksStep` adds detected blocks one at a time from `effectiveLayoutStore.detectedBlocks` (grouped by detector `board`, with every signals facility in `facilities` as context); duplicates blocked by the store; × removes. Next works with zero blocks.
- **Wiring:** `goTo('wiring')` → `facilityOrchestrator.syncDraftsForComposition` → `panelWiringFacts()` (backend `app/src-tauri/src/panel/mod.rs` over the effective layout: Signal LCC hosts from `signaling::proposal_facts_from_layout`, owners attributed by core `attribute_output_facilities` incl. panel Direct Lamp rows). `Panel/WiringStep` pin clicks → `panelEditorOrchestrator.pinClick` → `utils/pinSeat.ts` (a pin another entry holds is not choosable). An outside pin sets `pendingRelease`; confirming → `confirmRelease` → `releaseAndSeat` (`utils/releasedOwners.ts`) and facts re-fetched with `release`, so the released pin reads free (S4).
- **Done:** `finish()` → `facilityOrchestrator.createPanelFacility` → staging transaction: sync drafts → `composePanel` (core `panel/compiler.rs`: row keep/allocate, Lamp Selection/On/Off/Description, issues) → stage nothing on issues → lamp channels (`lampRow`) + `addFacility` + `setPanelRecord` + attach to `lamps` + config edits with `{facilityId}`; any throw rolls back.
- **Edit (S4):** PanelCard "Edit" → `panelEditorOrchestrator.startEdit(facilityId)` (async; `syncDraftsForComposition` → IPC `get_facility_edit_seed`, core `saved_panel_input` with pins from the effective tree; S8) seeds entries and pins (mode `edit`, saved facility ID). Done → `facilityOrchestrator.updatePanelFacility`: backend `compose_panel` reads the saved rows from the layout, keeps same-board rows, resets dropped rows via `release_slots`; stage renames/rebinds/new lamp channels, `setPanelRecord`, edits; commit removes dropped lamp channels. Cancel stages nothing.
- **Remove (S4):** see Automatic Block Signals "Remove": the same `previewFacilityRemoval` → `FacilityRemoveDialog` → `removeFacility` path, claims are the panel's Direct Lamp rows.
- **Save / card:** facility, channel and configuration edits ride the draft layer; `Panel/PanelCard` shows `effectiveLayoutStore.panelStatus` (Empty / Incomplete N need a lamp / Wired), per-board waiting writes, and tiles from `panelCardEntries` coloured by live block occupancy (S2). Claims: core `claimed_slots_where(facilities, channels)` adds the panel's rows, so ABS compose and release treat them as owned.
