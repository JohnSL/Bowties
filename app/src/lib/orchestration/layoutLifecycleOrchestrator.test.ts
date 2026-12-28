/**
 * layoutLifecycleOrchestrator tests — see ADR-0011.
 *
 * Contracts:
 *   1. `resetForNewLayout()` clears in-memory placeholders (R7 fix).
 *   2. `resetForFreshLiveSession()` preserves placeholders even with no layout.
 *   3. Both methods clear the in-memory inputs the facade reads
 *      (`partialCaptureNodesStore`, `nodeTreeStore`, `configReadNodesStore`).
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';
import { get } from 'svelte/store';

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
  emit: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ save: vi.fn(), open: vi.fn() }));
vi.mock('$lib/api/layout', () => ({
  addPlaceholderBoardIpc: vi.fn(),
  getNodeTree: vi.fn(),
  listBundledProfiles: vi.fn().mockResolvedValue([]),
}));

const { nodeInfoStore } = await import('$lib/stores/nodeInfo');
const { nodeTreeStore } = await import('$lib/stores/nodeTree.svelte');
const { configReadNodesStore, markNodeConfigRead } = await import('$lib/stores/configReadStatus');
const { nodeRoster } = await import('$lib/stores/nodeRoster.svelte');
const { partialCaptureNodesStore } = await import('$lib/stores/partialCaptureNodes.svelte');
const { layoutNodeSnapshotsStore } = await import('$lib/stores/layoutNodeSnapshots.svelte');
const { layoutStore } = await import('$lib/stores/layout.svelte');
const { channelsStore } = await import('$lib/stores/channels.svelte');
const { facilitiesStore } = await import('$lib/stores/facilities.svelte');
const { readingsStore } = await import('$lib/stores/readings.svelte');
const { facilityCascadeOrchestrator } = await import(
  './facilityCascadeOrchestrator.svelte'
);
const { layoutLifecycleOrchestrator, layoutScopedParticipants } = await import('./layoutLifecycleOrchestrator');
const { bowtieCatalogStore } = await import('$lib/stores/bowties.svelte');

const LIVE_KEY = '020157000001';
const PLACEHOLDER_KEY = 'placeholder:11111111-2222-4333-8444-555555555555';

function seedLive(): void {
  const map = new Map(get(nodeInfoStore));
  map.set(LIVE_KEY, {
    node_id: [2, 1, 87, 0, 0, 1],
    alias: 0,
    snip_data: {
      manufacturer: 'Mfg',
      model: 'Mod',
      hardware_version: '',
      software_version: '',
      user_name: '',
      user_description: '',
    },
    snip_status: 'Complete',
    connection_status: 'Connected',
    last_verified: '',
    last_seen: '',
    cdi: null,
    pip_flags: null,
    pip_status: 'NotSupported',
  } as never);
  nodeInfoStore.set(map);
  nodeTreeStore.setTree(LIVE_KEY, { segments: [] } as never);
  markNodeConfigRead(LIVE_KEY);
}

function seedPlaceholder(): void {
  const map = new Map(get(nodeInfoStore));
  map.set(PLACEHOLDER_KEY, {
    node_id: [0, 0, 0, 0, 0, 0],
    alias: 0,
    snip_data: {
      manufacturer: 'Mfg',
      model: 'Mod',
      hardware_version: '',
      software_version: '',
      user_name: 'Placeholder',
      user_description: '',
    },
    snip_status: 'Complete',
    connection_status: 'NotApplicable',
    last_verified: '',
    last_seen: '',
    cdi: null,
    pip_flags: null,
    pip_status: 'NotSupported',
  } as never);
  nodeInfoStore.set(map);
  nodeRoster.addPlaceholder({
    nodeKey: PLACEHOLDER_KEY,
    profileStem: 'stem',
    info: get(nodeInfoStore).get(PLACEHOLDER_KEY)!,
    tree: { segments: [] } as never,
  });
}

beforeEach(() => {
  nodeInfoStore.set(new Map());
  nodeTreeStore.reset();
  nodeRoster.clearLayoutScope();
  partialCaptureNodesStore.clear();
  layoutNodeSnapshotsStore.clear();
  layoutStore.reset();
});

describe('layoutLifecycleOrchestrator.resetForNewLayout', () => {
  it('clears the saved node snapshots of the closed layout', async () => {
    layoutNodeSnapshotsStore.replace([{ nodeKey: LIVE_KEY, capturedAt: 't1' } as never]);

    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });

    expect(layoutNodeSnapshotsStore.hasAny).toBe(false);
  });

  it('clears placeholders so they do not leak into the new layout (R7)', async () => {
    seedPlaceholder();
    expect(nodeRoster.placeholderEntries.length).toBe(1);

    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });

    expect(nodeRoster.placeholderEntries.length).toBe(0);
    expect(get(nodeInfoStore).has(PLACEHOLDER_KEY)).toBe(false);
  });

  it('clears every in-memory input the facade reads', async () => {
    seedLive();
    partialCaptureNodesStore.replace([LIVE_KEY]);

    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });

    expect(get(nodeInfoStore).size).toBe(0);
    expect(nodeTreeStore.trees.size).toBe(0);
    expect(get(configReadNodesStore).size).toBe(0);
    expect(partialCaptureNodesStore.nodes.size).toBe(0);
  });

  it('stops the facility cascade orchestrator (S6 D3)', async () => {
    const stopSpy = vi.spyOn(facilityCascadeOrchestrator, 'stopCascade');
    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });
    expect(stopSpy).toHaveBeenCalledOnce();
    stopSpy.mockRestore();
  });

  it('reprobes for live nodes when connected and reprobeLiveNodes is true', async () => {
    const probe = vi.fn().mockResolvedValue(undefined);
    await layoutLifecycleOrchestrator.resetForNewLayout({
      connected: true,
      reprobeLiveNodes: true,
      probeForNodes: probe,
    });
    expect(probe).toHaveBeenCalledTimes(1);
  });

  it('does not reprobe when disconnected', async () => {
    const probe = vi.fn().mockResolvedValue(undefined);
    await layoutLifecycleOrchestrator.resetForNewLayout({
      connected: false,
      reprobeLiveNodes: true,
      probeForNodes: probe,
    });
    expect(probe).not.toHaveBeenCalled();
  });

  it('resets channelsStore so stale channels do not leak into next layout (S6)', async () => {
    channelsStore.addPendingChannels([{
      id: 'stale-ch',
      name: 'Stale Channel',
      role: 'block-occupancy',
      style: 'bod-block-detector-input',
      ownership: 'hardware-owned',
      binding: { kind: 'connectorInput', nodeKey: LIVE_KEY, connector: 'connector-a', input: 1 },
    }]);
    expect(channelsStore.channels.length).toBe(1);

    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });

    expect(channelsStore.channels.length).toBe(0);
    expect(channelsStore.isEmpty).toBe(true);
  });

  it('resets facilitiesStore so stale facilities do not leak into next layout (Spec 018 / S1)', async () => {
    facilitiesStore.addFacility(
      {
        templateId: 'block-indicator',
        displayName: 'Block Indicator',
        slots: [
          { label: 'input', displayLabel: 'block', kind: 'producer', requiredRole: 'block-occupancy', minChannels: 1, maxChannels: 1 },
          { label: 'output', displayLabel: 'indicator', kind: 'consumer', requiredRole: 'lamp-indicator', minChannels: 1, maxChannels: 1 },
        ],
        mapping: [],
      },
      'Stale Block',
    );
    expect(facilitiesStore.facilities.length).toBe(1);

    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });

    expect(facilitiesStore.facilities.length).toBe(0);
    expect(facilitiesStore.isEmpty).toBe(true);
    expect(facilitiesStore.isDirty).toBe(false);
  });

  it('clears bowtieCatalogStore catalog on layout close (regression)', async () => {
    bowtieCatalogStore.setCatalog({ bowties: [], node_id: '020157000001' } as never);
    expect(bowtieCatalogStore.catalog).not.toBeNull();
    expect(bowtieCatalogStore.readComplete).toBe(true);

    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });

    expect(bowtieCatalogStore.catalog).toBeNull();
    expect(bowtieCatalogStore.readComplete).toBe(false);
  });
});

describe('layoutLifecycleOrchestrator.resetForFreshLiveSession', () => {
  it('keeps the saved node snapshots (disconnect rehydrates from them)', () => {
    layoutNodeSnapshotsStore.replace([{ nodeKey: LIVE_KEY, capturedAt: 't1' } as never]);

    layoutLifecycleOrchestrator.resetForFreshLiveSession();

    expect(layoutNodeSnapshotsStore.hasAny).toBe(true);
  });

  it('preserves placeholders (they are layout-scoped, not bus-scoped)', () => {
    seedPlaceholder();
    seedLive();

    layoutLifecycleOrchestrator.resetForFreshLiveSession();

    expect(get(nodeInfoStore).has(PLACEHOLDER_KEY)).toBe(true);
    expect(get(nodeInfoStore).has(LIVE_KEY)).toBe(false);
  });

  it('clears live config-read status and trees', () => {
    seedLive();
    expect(nodeTreeStore.trees.size).toBe(1);

    layoutLifecycleOrchestrator.resetForFreshLiveSession();

    expect(nodeTreeStore.trees.size).toBe(0);
    expect(get(configReadNodesStore).size).toBe(0);
  });

  it('drops the readings of the previous bus session (spec 016 / S2)', () => {
    readingsStore.apply({ sequence: 1, readings: [{ channelId: 'b1', state: 'occupied', appearanceCurrent: true }] });
    expect(readingsStore.readings.size).toBe(1);

    layoutLifecycleOrchestrator.resetForFreshLiveSession();

    expect(readingsStore.readings.size).toBe(0);
  });
});

describe('layoutLifecycleOrchestrator.closeLayout', () => {
  it('runs the backend close IPC before wiping frontend stores (offline_file)', async () => {
    seedPlaceholder();
    const calls: string[] = [];
    const closeLayoutIpc = vi.fn(async () => {
      calls.push('ipc');
      // Snapshot at this moment: frontend wipe must not have happened yet.
      expect(get(nodeInfoStore).has(PLACEHOLDER_KEY)).toBe(true);
      return { closed: true };
    });
    const clearRecentLayout = vi.fn(async () => {
      calls.push('clearRecent');
    });
    const afterReset = vi.fn(() => {
      calls.push('afterReset');
      expect(nodeRoster.placeholderEntries.length).toBe(0);
    });

    const closed = await layoutLifecycleOrchestrator.closeLayout({
      activeMode: 'offline_file',
      closeLayoutIpc,
      clearRecentLayout,
      connected: false,
      afterReset,
    });

    expect(closed).toBe(true);
    expect(closeLayoutIpc).toHaveBeenCalledWith('discard');
    expect(clearRecentLayout).not.toHaveBeenCalled();
    expect(calls).toEqual(['ipc', 'afterReset']);
    expect(nodeRoster.placeholderEntries.length).toBe(0);
  });

  it('leaves frontend state untouched when backend refuses to close', async () => {
    seedPlaceholder();
    const closeLayoutIpc = vi.fn(async () => ({ closed: false, reason: 'cancelled' }));
    const clearRecentLayout = vi.fn(async () => {});

    const closed = await layoutLifecycleOrchestrator.closeLayout({
      activeMode: 'offline_file',
      closeLayoutIpc,
      clearRecentLayout,
      connected: false,
    });

    expect(closed).toBe(false);
    expect(nodeRoster.placeholderEntries.length).toBe(1);
  });

  it('clears the recent legacy layout path for legacy_file mode and still resets', async () => {
    seedPlaceholder();
    const closeLayoutIpc = vi.fn(async () => ({ closed: true }));
    const clearRecentLayout = vi.fn(async () => {});

    const closed = await layoutLifecycleOrchestrator.closeLayout({
      activeMode: 'legacy_file',
      closeLayoutIpc,
      clearRecentLayout,
      connected: false,
    });

    expect(closed).toBe(true);
    expect(closeLayoutIpc).not.toHaveBeenCalled();
    expect(clearRecentLayout).toHaveBeenCalledTimes(1);
    expect(nodeRoster.placeholderEntries.length).toBe(0);
  });

  it('reports recent-layout errors via the callback but still resets', async () => {
    seedPlaceholder();
    const warning = vi.fn();

    const closed = await layoutLifecycleOrchestrator.closeLayout({
      activeMode: 'legacy_file',
      closeLayoutIpc: vi.fn(async () => ({ closed: true })),
      clearRecentLayout: vi.fn(async () => {
        throw new Error('disk busy');
      }),
      onRecentLayoutClearError: warning,
      connected: false,
    });

    expect(closed).toBe(true);
    expect(warning).toHaveBeenCalledTimes(1);
    expect(nodeRoster.placeholderEntries.length).toBe(0);
  });

  it('calls disconnectBeforeClose before resetting stores when connected (regression: connection indicator stays Online after close)', async () => {
    seedPlaceholder();
    const calls: string[] = [];
    const disconnectBeforeClose = vi.fn(async () => {
      calls.push('disconnect');
      // Frontend stores must not have been wiped yet when disconnect runs.
      expect(get(nodeInfoStore).has(PLACEHOLDER_KEY)).toBe(true);
    });
    const afterReset = vi.fn(() => {
      calls.push('afterReset');
    });

    const closed = await layoutLifecycleOrchestrator.closeLayout({
      activeMode: 'offline_file',
      closeLayoutIpc: vi.fn(async () => { calls.push('ipc'); return { closed: true }; }),
      clearRecentLayout: vi.fn(async () => {}),
      connected: true,
      disconnectBeforeClose,
      afterReset,
    });

    expect(closed).toBe(true);
    expect(disconnectBeforeClose).toHaveBeenCalledTimes(1);
    expect(calls).toEqual(['ipc', 'disconnect', 'afterReset']);
  });

  it('does not call disconnectBeforeClose when not connected', async () => {
    const disconnectBeforeClose = vi.fn(async () => {});

    await layoutLifecycleOrchestrator.closeLayout({
      activeMode: 'offline_file',
      closeLayoutIpc: vi.fn(async () => ({ closed: true })),
      clearRecentLayout: vi.fn(async () => {}),
      connected: false,
      disconnectBeforeClose,
    });

    expect(disconnectBeforeClose).not.toHaveBeenCalled();
  });

  it('does not call disconnectBeforeClose when backend refuses to close', async () => {
    const disconnectBeforeClose = vi.fn(async () => {});

    const closed = await layoutLifecycleOrchestrator.closeLayout({
      activeMode: 'offline_file',
      closeLayoutIpc: vi.fn(async () => ({ closed: false, reason: 'cancelled' })),
      clearRecentLayout: vi.fn(async () => {}),
      connected: true,
      disconnectBeforeClose,
    });

    expect(closed).toBe(false);
    expect(disconnectBeforeClose).not.toHaveBeenCalled();
  });
});

describe('registry-based dispatch', () => {
  it('registers the Panel editor so a layout reset closes it', async () => {
    const { panelEditorOrchestrator } = await import('./panelEditorOrchestrator');
    expect(layoutScopedParticipants).toContain(panelEditorOrchestrator);
  });

  it('registers the mismatch refresher so a layout reset clears mismatches', async () => {
    const { mismatchRefreshOrchestrator } = await import('./mismatchRefreshOrchestrator.svelte');
    const { mismatchesStore } = await import('$lib/stores/mismatches.svelte');
    expect(layoutScopedParticipants).toContain(mismatchRefreshOrchestrator);

    mismatchesStore.replace({ mismatches: [{ nodeKey: 'A' } as any], unchecked: [], pinClashes: [] }, 4);
    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });
    expect(mismatchesStore.list).toEqual([]);
  });

  it('registers the re-read store so a layout reset forgets re-read sessions', async () => {
    const { nodeRereadStore } = await import('$lib/stores/nodeReread.svelte');
    expect(layoutScopedParticipants).toContain(nodeRereadStore);

    nodeRereadStore.start('02.01.57.00.00.01', 'r1');
    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });
    expect(nodeRereadStore.get('02.01.57.00.00.01')).toBeUndefined();
  });

  it('registers the captured-changes store so a layout reset forgets staged re-read changes', async () => {
    const { capturedChangesStore } = await import('$lib/stores/capturedChanges.svelte');
    expect(layoutScopedParticipants).toContain(capturedChangesStore);

    capturedChangesStore.recordStaged('02.01.57.00.00.01', Array.from({ length: 2 }, () => ({ space: null, address: null })));
    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });
    expect(capturedChangesStore.editCount).toBe(0);
  });

  it('registers the board write store so a layout reset closes the board write dialog', async () => {
    const { boardWriteStore } = await import('$lib/stores/boardWrite.svelte');
    expect(layoutScopedParticipants).toContain(boardWriteStore);

    boardWriteStore.start('r1');
    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });
    expect(boardWriteStore.isOpen).toBe(false);
  });

  it('resetForNewLayout dispatches to all registered participants', async () => {
    const spies = layoutScopedParticipants
      .flatMap((p) => (typeof p.resetForNewLayout === 'function' ? [vi.spyOn(p, 'resetForNewLayout')] : []));

    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });

    for (const spy of spies) {
      expect(spy).toHaveBeenCalledOnce();
      spy.mockRestore();
    }
    expect(spies.length).toBeGreaterThan(0);
  });

  it('resetForFreshLiveSession dispatches to all registered participants', () => {
    const spies = layoutScopedParticipants
      .flatMap((p) => (typeof p.resetForFreshLiveSession === 'function' ? [vi.spyOn(p, 'resetForFreshLiveSession')] : []));

    layoutLifecycleOrchestrator.resetForFreshLiveSession();

    for (const spy of spies) {
      expect(spy).toHaveBeenCalledOnce();
      spy.mockRestore();
    }
    expect(spies.length).toBeGreaterThan(0);
  });
});
