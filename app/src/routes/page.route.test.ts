import { describe, it, expect, vi, beforeEach } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { get } from 'svelte/store';
import type { CloseLayoutResult, OpenLayoutResult } from '$lib/api/layout';
import { clearConfigReadStatus, configReadNodesStore, markNodeConfigRead } from '$lib/stores/configReadStatus';
import { configSidebarStore } from '$lib/stores/configSidebar';
import { nodeInfoStore } from '$lib/stores/nodeInfo';
import { layoutNodeSnapshotsStore } from '$lib/stores/layoutNodeSnapshots.svelte';
import { nodeTreeStore } from '$lib/stores/nodeTree.svelte';
import { layoutStore } from '$lib/stores/layout.svelte';
import { bowtieMetadataStore } from '$lib/stores/bowtieMetadata.svelte';
import { connectorSelectionsStore } from '$lib/stores/connectorSelections.svelte';
import { pendingChangesStore } from '$lib/stores/pendingChanges.svelte';
import { channelsStore } from '$lib/stores/channels.svelte';
import { eventStateStore } from '$lib/stores/eventState.svelte';
import { resetLayoutOpenPhase } from '$lib/stores/layoutOpenLifecycle';
import { nodeRereadStore } from '$lib/stores/nodeReread.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import { capturedChangesStore } from '$lib/stores/capturedChanges.svelte';
import { effectiveNodeStore } from '$lib/layout';
import { configChangesStore } from '$lib/stores/configChanges.svelte';
import { editKeyForLeaf } from '$lib/utils/editKey';
import { discardLayoutEdits } from '$lib/orchestration/layoutDiscardOrchestrator';
import { boardWriteStore } from '$lib/stores/boardWrite.svelte';
import { saveLayoutDirectory, saveLayoutWithBusWrites, switchToLayoutCopy } from '$lib/api/layout';
import { addKnownLayout } from '$lib/api/startup';

const {
  eventHandlers,
  getRecentLayoutRef,
  invokeRef,
  dialogOpenRef,
  openLayoutFileRef,
  closeLayoutRef,
  discardCapturedRef,
  probeNodesRef,
  refreshAllNodesRef,
  registerNodeRef,
  querySnipRef,
  queryPipRef,
  getCdiXmlRef,
  readAllConfigValuesRef,
  startListeningRef,
  listChannelsRef,
  openFacilityEditorRef,
  closeRequestedHandler,
  appWindowMock,
} = vi.hoisted(() => ({
  openFacilityEditorRef: vi.fn(async (_facilityId: string) => {}),
  closeRequestedHandler: { current: null as ((event: any) => unknown) | null },
  appWindowMock: {
    onCloseRequested: vi.fn(async (handler: (event: any) => unknown) => {
      closeRequestedHandler.current = handler;
      return () => { closeRequestedHandler.current = null; };
    }),
    setTitle: vi.fn(async () => {}),
    close: vi.fn(),
  },
  eventHandlers: new Map<string, (event: any) => unknown>(),
  getRecentLayoutRef: vi.fn<() => Promise<{ path?: string | null } | null>>(async () => null),
  invokeRef: vi.fn(),
  dialogOpenRef: vi.fn<() => Promise<string | null>>(async () => null),
  openLayoutFileRef: vi.fn<(path: string) => Promise<OpenLayoutResult>>(async () => ({
    layoutId: 'restored-layout',
    capturedAt: '2026-04-25T00:00:00.000Z',
    layout: { schemaVersion: '1.0', bowties: {}, roleClassifications: {} } as OpenLayoutResult['layout'],
    offlineMode: true,
    nodeCount: 0,
    pendingChangeCount: 0,
    partialNodes: [],
    nodeSnapshots: [],
    recoveryOccurred: false,
    loadWarnings: [],
  })),
  closeLayoutRef: vi.fn<(decision: 'discard') => Promise<CloseLayoutResult>>(async () => ({ closed: true })),
  discardCapturedRef: vi.fn(async () => undefined),
  probeNodesRef: vi.fn(async () => {}),
  refreshAllNodesRef: vi.fn<() => Promise<string[]>>(async () => []),
  registerNodeRef: vi.fn(async () => {}),
  querySnipRef: vi.fn(async () => ({
    status: 'Complete',
    snip_data: {
      user_name: 'East Panel',
      user_description: '',
      manufacturer: 'ACME',
      model: 'Node-8',
      hardware_version: '1.0',
      software_version: '1.0',
    },
  })),
  queryPipRef: vi.fn(async () => ({
    status: 'Complete',
    pip_flags: {
      cdi: true,
      memory_configuration: true,
    },
  })),
  getCdiXmlRef: vi.fn(async () => ({ xmlContent: '<cdi />' })),
  readAllConfigValuesRef: vi.fn(async () => ({ failedReads: 0, totalElements: 0 })),
  startListeningRef: vi.fn(async () => {}),
  listChannelsRef: vi.fn<() => Promise<unknown[]>>(async () => []),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeRef,
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (eventName: string, handler: (event: any) => unknown) => {
    eventHandlers.set(eventName, handler);
    return () => eventHandlers.delete(eventName);
  }),
}));

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: dialogOpenRef,
  save: vi.fn(async () => null),
}));

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  WebviewWindow: class {},
  getCurrentWebviewWindow: () => appWindowMock,
}));

vi.mock('$lib/api/tauri', () => ({
  probeNodes: probeNodesRef,
  registerNode: registerNodeRef,
  querySnip: querySnipRef,
  queryPip: queryPipRef,
  refreshAllNodes: refreshAllNodesRef,
}));

vi.mock('$lib/api/bowties', () => ({
  getRecentLayout: getRecentLayoutRef,
  clearRecentLayout: vi.fn(async () => {}),
  buildBowtieCatalog: vi.fn(async () => ({ bowties: [], built_at: '', source_node_count: 0, total_slots_scanned: 0 })),
}));

vi.mock('$lib/api/channels', () => ({
  listChannels: listChannelsRef,
}));

vi.mock('$lib/api/layout', () => ({
  closeLayout: closeLayoutRef,
  saveLayoutDirectory: vi.fn(async () => ({ warnings: [] })),
  openLayoutDirectory: openLayoutFileRef,
  buildOfflineNodeTree: vi.fn(async () => {
    throw new Error('not needed in route discovery test');
  }),
  createNewLayoutCapture: vi.fn(async () => ({
    layoutId: 'created-layout',
    capturedAt: '2026-04-25T00:00:00.000Z',
    layout: { schemaVersion: '1.0', bowties: {}, roleClassifications: {} },
    offlineMode: true,
    nodeCount: 0,
    pendingChangeCount: 0,
    partialNodes: [],
    nodeSnapshots: [],
    recoveryOccurred: false,
    loadWarnings: [],
  })),
  saveLayoutWithBusWrites: vi.fn(),
  switchToLayoutCopy: vi.fn(),
  syncLayoutDrafts: vi.fn(async () => undefined),
  clearLayoutDrafts: vi.fn(async () => undefined),
  discardCapturedChanges: discardCapturedRef,
}));

vi.mock('$lib/api/startup', () => ({
  getKnownLayouts: vi.fn(async () => []),
  addKnownLayout: vi.fn(async () => []),
  removeKnownLayout: vi.fn(async () => []),
}));

vi.mock('$lib/api/cdi', () => ({
  readAllConfigValues: readAllConfigValuesRef,
  cancelConfigReading: vi.fn(async () => {}),
  getCdiXml: getCdiXmlRef,
  downloadCdi: vi.fn(async () => ({ success: true })),
}));

vi.mock('../lib/keyboard/menuShortcuts', () => ({
  installMenuShortcuts: vi.fn(() => () => {}),
}));

vi.mock('$lib/stores/bowties.svelte', async () => {
  const actual = await vi.importActual<object>('$lib/stores/bowties.svelte');
  return {
    ...actual,
    bowtieCatalogStore: {
      startListening: startListeningRef,
      setCatalog: vi.fn(),
      effectiveNodeSlotMap: new Map(),
      getRoleForSlot: vi.fn(() => undefined),
    },
  };
});


vi.mock('$lib/components/CdiXmlViewer.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/components/Bowtie/BowtieCatalogPanel.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/components/DiscoveryProgressModal.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/components/ElementCardDeck/SaveControls.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/components/CdiDownloadDialog.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/components/CdiRedownloadDialog.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/components/ErrorDialog.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/components/Layout/MissingCaptureBadge.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/ConnectionManager.svelte', async () => await import('$lib/test/ConnectionManagerStub.svelte'));

vi.mock('$lib/components/Sync/SyncPanel.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/components/Layout/OfflineBanner.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/components/LayoutPicker/LayoutPicker.svelte', async () => await import('$lib/test/StubComponent.svelte'));

vi.mock('$lib/orchestration/facilityEditorEntry', () => ({ openFacilityEditor: openFacilityEditorRef }));

vi.mock('$lib/components/Railroad/RailroadPanel.svelte', async () => await import('$lib/test/StubComponent.svelte'));

import Page from './+page.svelte';

function makeOfflineLayout() {
  return {
    schemaVersion: '1.0',
    bowties: {},
    roleClassifications: {},
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  eventHandlers.clear();
  closeRequestedHandler.current = null;

  invokeRef.mockImplementation(async (command: string) => {
    if (command === 'get_connection_status') {
      return {
        connected: true,
        config: { name: 'Bench Bus' },
      };
    }
    if (command === 'list_pending_changes') {
      return [];
    }
    return null;
  });

  clearConfigReadStatus();
  configSidebarStore.reset();
  nodeInfoStore.set(new Map());
  nodeTreeStore.reset();
  connectorSelectionsStore.reset();
  channelsStore.reset();
  layoutStore.reset();
  bowtieMetadataStore.clearAll();
  pendingChangesStore.clear();
  resetLayoutOpenPhase();
  getCdiXmlRef.mockReset();
  getCdiXmlRef.mockImplementation(async () => ({ xmlContent: '<cdi />' }));
  dialogOpenRef.mockReset();
  dialogOpenRef.mockImplementation(async () => null);
  closeLayoutRef.mockReset();
  closeLayoutRef.mockImplementation(async () => ({ closed: true }));
  readAllConfigValuesRef.mockReset();
  readAllConfigValuesRef.mockImplementation(async () => ({ failedReads: 0, totalElements: 0 }));
  refreshAllNodesRef.mockReset();
  refreshAllNodesRef.mockImplementation(async () => []);
  getRecentLayoutRef.mockReset();
  getRecentLayoutRef.mockImplementation(async () => null);
  listChannelsRef.mockReset();
  listChannelsRef.mockImplementation(async () => []);
  openLayoutFileRef.mockReset();
  openLayoutFileRef.mockImplementation(async () => ({
    layoutId: 'restored-layout',
    capturedAt: '2026-04-25T00:00:00.000Z',
    layout: makeOfflineLayout(),
    offlineMode: true,
    nodeCount: 0,
    pendingChangeCount: 0,
    partialNodes: [],
    nodeSnapshots: [],
    recoveryOccurred: false,
    loadWarnings: [],
  }));

  // Spec 013 / S6: pre-seed an active layout context so the picker gate
  // (which now blocks the main UI when no layout is active) does not hide
  // the toolbar and ConnectionManager that these legacy discovery tests
  // exercise. Tests that explicitly close the layout re-seed as needed.
  layoutStore.setActiveContext({
    layoutId: 'test-pre-seeded',
    rootPath: '',
    mode: 'legacy_file',
    pendingChangeCount: 0,
  });
});

function makeJmriSnipData() {
  return {
    user_name: 'JMRI',
    user_description: '',
    manufacturer: 'JMRI',
    model: 'LccPro',
    hardware_version: '',
    software_version: '5.11.6',
  };
}

async function discoverJmriNode(): Promise<void> {
  const discovered = eventHandlers.get('lcc-node-discovered');
  expect(discovered).toBeTypeOf('function');

  await discovered?.({
    payload: {
      nodeId: '09.00.99.05.01.C1',
      alias: 0x345,
      timestamp: '2026-04-25T12:00:00.000Z',
    },
  });
}

describe('+page route discovery CTA', () => {
  it('keeps a new JMRI node CDI-less after open, close, and connect', async () => {
    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'get_connection_status') {
        return {
          connected: false,
          config: null,
        };
      }
      if (command === 'list_pending_changes') {
        return [];
      }
      return null;
    });
    querySnipRef.mockResolvedValueOnce({
      status: 'Complete',
      snip_data: makeJmriSnipData(),
    });
    queryPipRef.mockResolvedValueOnce({
      status: 'Complete',
      pip_flags: {
        cdi: false,
        memory_configuration: false,
      },
    });

    render(Page);

    await waitFor(() => {
      expect(screen.getByTestId('connect-manager-button')).toBeInTheDocument();
    });

    // Close the pre-seeded layout to simulate the open/close cycle that
    // resets node/CDI state. (Since Spec 013 / S7+, menu-open-layout no
    // longer loads a file directly — it surfaces the picker, which is
    // stubbed in this suite. The discovery-CTA scenario only needs the
    // post-close re-seed for the connect+discover phase below.)
    const closeLayout = eventHandlers.get('menu-close-layout');
    expect(closeLayout).toBeTypeOf('function');
    await closeLayout?.({});

    await waitFor(() => {
      expect(layoutStore.activeContext).toBe(null);
    });

    // Spec 013 / S6: the picker is stubbed in this suite, so re-seed an
    // active layout context so the ConnectionManager continues to render
    // for the remainder of this discovery-CTA scenario.
    layoutStore.setActiveContext({
      layoutId: 'test-pre-seeded',
      rootPath: '',
      mode: 'legacy_file',
      pendingChangeCount: 0,
    });

    await waitFor(() => {
      expect(screen.getByTestId('connect-manager-button')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByTestId('connect-manager-button'));

    await waitFor(() => {
      expect(probeNodesRef).toHaveBeenCalledTimes(1);
    });

    await discoverJmriNode();

    await waitFor(() => {
      expect(screen.getByText('JMRI')).toBeInTheDocument();
    });

    expect(screen.queryByText(/1 unread/i)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /read node configuration/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /read configuration/i })).not.toBeInTheDocument();
  });

  it('keeps a direct-connect JMRI node CDI-less', async () => {
    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'get_connection_status') {
        return {
          connected: false,
          config: null,
        };
      }
      if (command === 'list_pending_changes') {
        return [];
      }
      return null;
    });
    querySnipRef.mockResolvedValueOnce({
      status: 'Complete',
      snip_data: makeJmriSnipData(),
    });
    queryPipRef.mockResolvedValueOnce({
      status: 'Complete',
      pip_flags: {
        cdi: false,
        memory_configuration: false,
      },
    });

    render(Page);

    await waitFor(() => {
      expect(screen.getByTestId('connect-manager-button')).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByTestId('connect-manager-button'));

    await waitFor(() => {
      expect(probeNodesRef).toHaveBeenCalledTimes(1);
    });

    await discoverJmriNode();

    await waitFor(() => {
      expect(screen.getByText('JMRI')).toBeInTheDocument();
    });

    expect(screen.queryByText(/1 unread/i)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /read node configuration/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /read configuration/i })).not.toBeInTheDocument();
  });

  it('shows the fresh-session config CTA and friendly name after live discovery', async () => {
    render(Page);

    await waitFor(() => {
      expect(probeNodesRef).toHaveBeenCalledTimes(1);
    });

    const discovered = eventHandlers.get('lcc-node-discovered');
    expect(discovered).toBeTypeOf('function');

    await discovered?.({
      payload: {
        nodeId: '02.01.57.00.00.01',
        alias: 0x123,
        timestamp: '2026-04-25T12:00:00.000Z',
      },
    });

    await waitFor(() => {
      expect(screen.getByText('East Panel')).toBeInTheDocument();
      expect(screen.getByRole('button', { name: /read node configuration/i })).toBeInTheDocument();
      expect(screen.getByText(/1 unread/i)).toBeInTheDocument();
    });

    expect(screen.queryByText('02.01.57.00.00.01')).not.toBeInTheDocument();
  });

  it('clears stale config-read status before a fresh live discovery session', async () => {
    markNodeConfigRead('02.01.57.00.00.01');

    render(Page);

    await waitFor(() => {
      expect(probeNodesRef).toHaveBeenCalledTimes(1);
    });

    const discovered = eventHandlers.get('lcc-node-discovered');
    expect(discovered).toBeTypeOf('function');

    await discovered?.({
      payload: {
        nodeId: '02.01.57.00.00.01',
        alias: 0x123,
        timestamp: '2026-04-25T12:00:00.000Z',
      },
    });

    await waitFor(() => {
      expect(screen.getByText('East Panel')).toBeInTheDocument();
      expect(screen.getByRole('button', { name: /read node configuration/i })).toBeInTheDocument();
      expect(screen.getByText(/1 unread/i)).toBeInTheDocument();
    });
  });

  it('clears stale sidebar selection before a fresh live discovery session', async () => {
    configSidebarStore.setSelectedNode('AA.BB.CC.DD.EE.FF');

    render(Page);

    await waitFor(() => {
      expect(probeNodesRef).toHaveBeenCalledTimes(1);
    });

    const discovered = eventHandlers.get('lcc-node-discovered');
    expect(discovered).toBeTypeOf('function');

    await discovered?.({
      payload: {
        nodeId: '02.01.57.00.00.01',
        alias: 0x123,
        timestamp: '2026-04-25T12:00:00.000Z',
      },
    });

    await waitFor(() => {
      expect(screen.getByText('East Panel')).toBeInTheDocument();
      expect(screen.getByRole('button', { name: /read node configuration/i })).toBeInTheDocument();
      expect(screen.getByText(/1 unread/i)).toBeInTheDocument();
    });
  });

  it('shows a CDI error banner instead of the download prompt when preflight fails for another reason', async () => {
    getCdiXmlRef.mockRejectedValueOnce('RetrievalFailed: timed out');

    render(Page);

    await waitFor(() => {
      expect(probeNodesRef).toHaveBeenCalledTimes(1);
    });

    const discovered = eventHandlers.get('lcc-node-discovered');
    expect(discovered).toBeTypeOf('function');

    await discovered?.({
      payload: {
        nodeId: '02.01.57.00.00.01',
        alias: 0x123,
        timestamp: '2026-04-25T12:00:00.000Z',
      },
    });

    const readButton = await screen.findByRole('button', { name: /read node configuration/i });
    await fireEvent.click(readButton);

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent(
        'Cannot read configuration for East Panel: CDI retrieval failed. Check node connection and try again.',
      );
    });

    expect(readAllConfigValuesRef).not.toHaveBeenCalled();
  });

  it('restores the recent layout during startup before probing the live bus', async () => {
    getRecentLayoutRef.mockResolvedValueOnce({ path: 'D:/Layouts/yard.layout.yaml' });
    openLayoutFileRef.mockResolvedValueOnce({
      layoutId: 'yard-layout',
      capturedAt: '2026-04-25T00:00:00.000Z',
      layout: makeOfflineLayout(),
      offlineMode: true,
      nodeCount: 0,
      pendingChangeCount: 0,
      partialNodes: [],
      nodeSnapshots: [],
      recoveryOccurred: false,
      loadWarnings: [],
    });

    render(Page);

    await waitFor(() => {
      expect(layoutStore.activeContext?.rootPath).toBe('D:/Layouts/yard.layout.yaml');
      expect(probeNodesRef).toHaveBeenCalledTimes(1);
    });
  });

  it('clears stale node state on refresh when the selected node disappears', async () => {
    refreshAllNodesRef.mockResolvedValueOnce(['02.01.57.00.00.01']);

    render(Page);

    await waitFor(() => {
      expect(probeNodesRef).toHaveBeenCalledTimes(1);
    });

    const discovered = eventHandlers.get('lcc-node-discovered');
    expect(discovered).toBeTypeOf('function');

    await discovered?.({
      payload: {
        nodeId: '02.01.57.00.00.01',
        alias: 0x123,
        timestamp: '2026-04-25T12:00:00.000Z',
      },
    });

    await waitFor(() => {
      expect(screen.getByText('East Panel')).toBeInTheDocument();
    });

    markNodeConfigRead('02.01.57.00.00.01');
    configSidebarStore.setSelectedNode('02.01.57.00.00.01');

    const refresh = eventHandlers.get('menu-refresh');
    expect(refresh).toBeTypeOf('function');
    await refresh?.({});

    await waitFor(() => {
      expect(screen.queryByText('East Panel')).not.toBeInTheDocument();
    });

    const sidebarState = get(configSidebarStore);
    expect(sidebarState.selectedNodeId).toBe(null);
    expect(sidebarState.selectedSegment).toBe(null);
    expect(get(configReadNodesStore).has('02.01.57.00.00.01')).toBe(false);
  });

  it('clears stale connector state when the selected node has no connector profile', async () => {
    const nodeId = '02.01.57.00.00.01';
    const connectorProfile = {
      nodeId,
      carrierKey: 'rr-cirkits::tower-lcc',
      slots: [
        {
          slotId: 'connector-a',
          label: 'Connector A',
          order: 0,
          allowNoneInstalled: true,
          supportedDaughterboardIds: ['BOD4-CP'],
          affectedPaths: ['Port I/O/Line'],
          resolvedAffectedPaths: [['seg:0', 'elem:0']],
          baseBehaviorWhenEmpty: null,
          supportedDaughterboardConstraints: [],
        },
      ],
      supportedDaughterboards: [
        {
          daughterboardId: 'BOD4-CP',
          displayName: 'BOD4-CP',
          kind: 'detection',
          description: 'Detector board',
        },
      ],
    };

    await connectorSelectionsStore.loadNode(nodeId, connectorProfile as any);
    connectorSelectionsStore.setCompatibilityWarnings(nodeId, ['Connector A requires a supported daughterboard.']);

    expect(connectorSelectionsStore.getProfile(nodeId)?.carrierKey).toBe('rr-cirkits::tower-lcc');
    expect(connectorSelectionsStore.getDocument(nodeId)).not.toBe(null);
    expect(connectorSelectionsStore.getWarnings(nodeId)).toEqual(['Connector A requires a supported daughterboard.']);

    render(Page);

    nodeTreeStore.setTree(nodeId, {
      nodeId,
      identity: null,
      connectorProfile: null,
      segments: [],
    });
    configSidebarStore.setSelectedNode(nodeId);

    await waitFor(() => {
      expect(connectorSelectionsStore.getProfile(nodeId)).toBe(null);
      expect(connectorSelectionsStore.getDocument(nodeId)).toBe(null);
      expect(connectorSelectionsStore.getWarnings(nodeId)).toEqual([]);
    });
  });
});

describe('window close unsaved-changes guard', () => {
  it('shows unsaved-changes dialog and prevents close when dirty', async () => {
    render(Page);
    await waitFor(() => expect(closeRequestedHandler.current).toBeTypeOf('function'));

    // Make the layout dirty
    bowtieMetadataStore.createBowtie('00.00.00.00.00.00.00.01');

    const event = { preventDefault: vi.fn() };
    await closeRequestedHandler.current!(event);

    expect(event.preventDefault).toHaveBeenCalled();
    // The unsaved-changes dialog should be visible
    await waitFor(() => {
      expect(screen.getByText('Unsaved Changes')).toBeInTheDocument();
    });
  });

  it('does not prompt when only saved Pending Changes are waiting for the board', async () => {
    pendingChangesStore.setRows([
      {
        changeId: 'row-1',
        kind: 'config',
        nodeId: '05.02.01.02.03.00',
        space: 253,
        offset: '0x00000010',
        baselineValue: '1',
        plannedValue: '5',
        status: 'conflict',
        error: 'The board kept 3',
      },
    ]);
    render(Page);
    await waitFor(() => expect(closeRequestedHandler.current).toBeTypeOf('function'));

    const event = { preventDefault: vi.fn() };
    await closeRequestedHandler.current!(event);

    expect(screen.queryByText('Unsaved Changes')).not.toBeInTheDocument();
    await waitFor(() => expect(appWindowMock.close).toHaveBeenCalled());
  });

  it('disconnects gracefully and closes when no unsaved changes', async () => {
    render(Page);
    await waitFor(() => expect(closeRequestedHandler.current).toBeTypeOf('function'));

    const event = { preventDefault: vi.fn() };
    await closeRequestedHandler.current!(event);

    // Should still prevent close (to do async disconnect first)
    expect(event.preventDefault).toHaveBeenCalled();
    // Should invoke disconnect then close
    await waitFor(() => {
      expect(invokeRef).toHaveBeenCalledWith('disconnect_lcc');
      expect(appWindowMock.close).toHaveBeenCalled();
    });
  });
});

describe('+page Railroad tab (Spec 015 / S1)', () => {
  it('shows Railroad tab in the toolbar with correct ARIA roles', async () => {
    render(Page);
    await waitFor(() => {
      expect(screen.getByRole('tab', { name: /railroad/i })).toBeInTheDocument();
    });
  });

  it('tab strip displays Config, Railroad, Bowties in order with Config selected initially', async () => {
    render(Page);
    await waitFor(() => {
      const tablist = screen.getByRole('tablist', { name: /view mode/i });
      expect(tablist).toBeInTheDocument();
      const tabs = screen.getAllByRole('tab');
      expect(tabs.map(t => t.textContent?.trim())).toEqual(['Config', 'Railroad', 'Bowties']);
      expect(tabs[0]).toHaveAttribute('aria-selected', 'true');
    });
  });

  it('arrow keys select tabs in displayed order and wrap around', async () => {
    render(Page);
    await waitFor(() => expect(screen.getByRole('tab', { name: 'Config' })).toHaveAttribute('aria-selected', 'true'));

    for (const [key, expected] of [
      ['ArrowRight', 'Railroad'],
      ['ArrowRight', 'Bowties'],
      ['ArrowRight', 'Config'],
      ['ArrowLeft', 'Bowties'],
      ['ArrowLeft', 'Railroad'],
      ['ArrowLeft', 'Config'],
    ]) {
      await fireEvent.keyDown(screen.getByRole('tab', { selected: true }), { key });
      expect(screen.getByRole('tab', { selected: true })).toHaveTextContent(expected);
    }
  });

  it('no icon spans exist in the tab strip', async () => {
    render(Page);
    await waitFor(() => {
      const tablist = screen.getByRole('tablist', { name: /view mode/i });
      expect(tablist.querySelectorAll('.tb-icon')).toHaveLength(0);
    });
  });

  it('clicking Railroad tab switches active tab', async () => {
    render(Page);
    const railroadTab = await waitFor(() => screen.getByRole('tab', { name: /railroad/i }));
    await fireEvent.click(railroadTab);
    expect(railroadTab.getAttribute('aria-selected')).toBe('true');
  });

  it('active tab has tab-active class', async () => {
    render(Page);
    const railroadTab = await waitFor(() => screen.getByRole('tab', { name: /railroad/i }));
    await fireEvent.click(railroadTab);
    expect(railroadTab.classList.contains('tab-active')).toBe(true);
  });
});

describe('+page disconnect lifecycle (Spec 016 / S2)', () => {
  it('clears the event state store when disconnecting via the menu', async () => {
    // Layout context seeded in beforeEach uses mode='legacy_file' →
    // hasLayoutFile=false, so disconnect takes the no-layout branch which
    // calls the `clearLiveState` lambda. This test exercises that wiring.
    render(Page);
    await waitFor(() => expect(eventHandlers.has('menu-disconnect')).toBe(true));

    // Seed PCER events as if the bus had been active during this session.
    eventStateStore.record('0501010101000001', 1000);
    eventStateStore.record('0501010101000002', 2000);
    expect(eventStateStore.size).toBe(2);

    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'disconnect_lcc') return null;
      if (command === 'list_pending_changes') return [];
      return null;
    });

    await eventHandlers.get('menu-disconnect')!({ payload: null });

    await waitFor(() => {
      expect(eventStateStore.size).toBe(0);
    });
  });

  it('delegates lcc-connection-lost to the orchestrator: reports the reason and never calls disconnect_lcc', async () => {
    render(Page);
    await waitFor(() => expect(eventHandlers.has('lcc-connection-lost')).toBe(true));
    // Wait for the startup connection status to mark the orchestrator's
    // session live (connectionLabel rendered in the status pill).
    await waitFor(() => expect(screen.getByText('Bench Bus')).toBeInTheDocument());

    invokeRef.mockClear();

    await eventHandlers.get('lcc-connection-lost')!({ payload: { reason: 'transport read error' } });

    await waitFor(() => {
      expect(screen.getByRole('alert')).toHaveTextContent('transport read error');
    });
    expect(layoutStore.isConnected).toBe(false);
    expect(invokeRef).not.toHaveBeenCalledWith('disconnect_lcc');
  });
});

describe('+page channel resolution timing (Spec 017 / S1)', () => {
  it('re-resolves channel event IDs after live node discovery without a CDI read', async () => {
    // Reproduces the Spec 016 timing gap: on connect with a saved layout, the
    // resolve $effect ran once with empty backend state, then never re-ran
    // because nodeTreeStore.trees.size did not change on discovery. Channels
    // stayed at 'unknown' until the user forced a CDI read.
    //
    // S1 fix: depend on `nodeRoster.liveEntries.length` so the effect re-runs
    // each time a live proxy is registered — backend proxies are seeded with
    // the saved tree at register time (node_registry.rs L100), so resolution
    // succeeds with no CDI read in the path.

    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'get_connection_status') {
        return { connected: true, config: { name: 'Bench Bus' } };
      }
      if (command === 'list_pending_changes') return [];
      if (command === 'resolve_channel_event_ids') return [];
      if (command === 'register_node') return null;
      return null;
    });

    // Seed a channel via the listChannels IPC so it survives the route's
    // automatic `channelsStore.loadChannels()` on layout mount.
    listChannelsRef.mockImplementation(async () => [{
      id: 'ch-1',
      name: 'East Block',
      role: 'block-occupancy',
      style: 'bod-block-detector-input',
      ownership: 'hardware-owned',
      binding: { kind: 'connectorInput', nodeKey: '09.00.99.05.01.C1', connector: 'connector-a', input: 1 },
    }]);

    render(Page);
    await waitFor(() => expect(eventHandlers.has('lcc-node-discovered')).toBe(true));
    // Wait for the channels store to hydrate from the mocked IPC so the
    // effect's `channels.length > 0` precondition holds before discovery.
    await waitFor(() => expect(channelsStore.channels.length).toBeGreaterThan(0));

    // Clear the invoke history so we only see calls triggered by discovery.
    invokeRef.mockClear();

    await discoverJmriNode();

    // After discovery, the resolve effect must re-run and call the IPC.
    await waitFor(() => {
      const calls = invokeRef.mock.calls.map((c) => c[0]);
      expect(calls).toContain('resolve_channel_event_ids');
    });

    // And no CDI read should be needed to make that happen.
    const calls = invokeRef.mock.calls.map((c) => c[0]);
    expect(calls).not.toContain('read_all_config_values');
  });
});
describe('+page node overview (Spec 022 / S1)', () => {
  const nodeId = '02.01.57.00.00.01';

  async function discoverReadNodeWithSnapshot() {
    layoutNodeSnapshotsStore.replace([
      { nodeKey: '020157000001', capturedAt: '2026-04-25T12:00:00.000Z' } as any,
    ]);
    render(Page);
    await waitFor(() => expect(probeNodesRef).toHaveBeenCalledTimes(1));

    const discovered = eventHandlers.get('lcc-node-discovered');
    await discovered?.({
      payload: { nodeId, alias: 0x123, timestamp: '2026-04-25T12:00:00.000Z' },
    });
    await waitFor(() => expect(screen.getByText('East Panel')).toBeInTheDocument());
    markNodeConfigRead(nodeId);
  }

  it('shows the node overview when a node row is clicked, and not once a segment is selected', async () => {
    await discoverReadNodeWithSnapshot();

    await fireEvent.click(screen.getByRole('treeitem', { name: /East Panel/ }));

    await waitFor(() => {
      expect(screen.getByRole('region', { name: 'Node overview' })).toBeInTheDocument();
    });
    expect(screen.getByRole('heading', { name: 'East Panel' })).toBeInTheDocument();
    expect(
      screen.getByText(new Date('2026-04-25T12:00:00.000Z').toLocaleString()),
    ).toBeInTheDocument();
    expect(get(configSidebarStore).expandedNodeIds).toContain(get(configSidebarStore).selectedNodeId);

    configSidebarStore.selectSegment(nodeId, 'seg:0', 'Segment A');

    await waitFor(() => {
      expect(screen.queryByRole('region', { name: 'Node overview' })).not.toBeInTheDocument();
    });
  });
});

describe('+page re-read node configuration (Spec 022 / S2)', () => {
  const nodeId = '02.01.57.00.00.01';
  const OLD = '2026-04-25T12:00:00.000Z';
  const NEW = '2026-05-01T08:30:00.000Z';

  function outcome(overrides: Record<string, unknown> = {}) {
    return {
      nodeKey: '020157000001', valuesRead: 12, cdiChanged: false, changes: [], addedPaths: [],
      removedPaths: [], dispositions: [], bowtieEffects: [], bowtieRemovals: [],
      hasLayoutChanges: false, ...overrides,
    };
  }

  function complete(extra: Record<string, unknown> = {}, o: Record<string, unknown> = {}) {
    return { kind: 'complete', outcome: outcome(o), staged: false, capturedAtPersisted: false, ...extra };
  }

  /** Make `reread_node_config` wait until the test resolves it. */
  function holdReread() {
    let resolve!: (r: unknown) => void;
    const pending = new Promise((r) => { resolve = r; });
    const calls: { nodeId: string; readId: string }[] = [];
    invokeRef.mockImplementation(async (command: string, args?: any) => {
      if (command === 'get_connection_status') return { connected: true, config: { name: 'Bench Bus' } };
      if (command === 'list_pending_changes') return [];
      if (command === 'reread_node_config') { calls.push(args); return await pending; }
      return null;
    });
    return { resolve, calls };
  }

  async function openOverview() {
    nodeRereadStore.resetForNewLayout();
    capturedChangesStore.clear();
    discardCapturedRef.mockClear();
    layoutNodeSnapshotsStore.replace([{ nodeKey: '020157000001', capturedAt: OLD } as any]);
    render(Page);
    await waitFor(() => expect(probeNodesRef).toHaveBeenCalledTimes(1));
    await eventHandlers.get('lcc-node-discovered')?.({
      payload: { nodeId, alias: 0x123, timestamp: OLD },
    });
    await waitFor(() => expect(screen.getByText('East Panel')).toBeInTheDocument());
    markNodeConfigRead(nodeId);
    await fireEvent.click(screen.getByRole('treeitem', { name: /East Panel/ }));
    await waitFor(() => expect(screen.getByRole('region', { name: 'Node overview' })).toBeInTheDocument());
  }

  const CHANGE = {
    path: 'seg:0/elem:3', space: 253, offset: '0x10', oldValue: '5', newValue: '9', group: 'unmanaged',
    hidden: false, elementPath: ['Port I/O', 'Delay'], treePath: ['seg:0', 'elem:3'],
  };

  const rereadButton = () => screen.getByRole('button', { name: 'Re-read Configuration' });
  const overview = () => within(screen.getByRole('region', { name: 'Node overview' }));
  const row = () => within(screen.getByRole('treeitem', { name: /East Panel/ }));

  it('shows progress on the row and overview, then "No changes" and the new last-read time', async () => {
    const held = holdReread();
    await openOverview();

    await fireEvent.click(rereadButton());
    await waitFor(() => expect(held.calls).toHaveLength(1));
    expect(held.calls[0].nodeId).toBe('020157000001');

    await eventHandlers.get('node-reread-progress')?.({
      payload: { nodeId: '020157000001', elementsRead: 5, totalElements: 10, percentage: 50 },
    });
    await waitFor(() => expect(row().getByRole('progressbar')).toHaveAttribute('aria-valuenow', '50'));
    expect(row().getByText('East Panel')).toBeInTheDocument();
    expect(overview().getByRole('progressbar')).toHaveAttribute('aria-valuenow', '50');
    expect(rereadButton()).toBeDisabled();

    held.resolve(complete({ capturedAtPersisted: true, nodeSnapshot: { nodeKey: '020157000001', capturedAt: NEW } }));

    await waitFor(() => expect(row().getByText('No changes')).toBeInTheDocument());
    expect(overview().getByText('No changes')).toBeInTheDocument();
    expect(overview().queryByText(/values/)).not.toBeInTheDocument();
    expect(overview().getByText(new Date(NEW).toLocaleString())).toBeInTheDocument();
  });

  it('returns to normal after a cancel: no cancelled text or Retry, Re-read is enabled and starts a new read id', async () => {
    const held = holdReread();
    await openOverview();
    await fireEvent.click(rereadButton());
    await waitFor(() => expect(held.calls).toHaveLength(1));

    held.resolve({ kind: 'cancelled' });

    await waitFor(() => expect(rereadButton()).not.toBeDisabled());
    expect(screen.queryByText(/cancelled/i)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Retry' })).not.toBeInTheDocument();
    expect(row().queryByRole('progressbar')).not.toBeInTheDocument();
    expect(row().getByText('East Panel')).toBeInTheDocument();

    const second = holdReread();
    await fireEvent.click(rereadButton());
    await waitFor(() => expect(second.calls).toHaveLength(1));
    expect(second.calls[0].readId).not.toBe(held.calls[0].readId);
  });

  it('blocks Re-read while this node has an unsaved field edit, but not for an edit on another node', async () => {
    await openOverview();
    configChangesStore.resetForNewLayout();
    for (const id of [nodeId, '02.01.57.00.00.99']) {
      nodeTreeStore.setTree(id, {
        nodeId: id, identity: null, connectorProfile: null,
        segments: [{ name: 'Port I/O', description: null, origin: 0, space: 253, children: [{
          kind: 'leaf', name: 'Delay', description: null, elementType: 'int', address: 0, size: 1, space: 253,
          path: ['seg:0', 'elem:0'], value: null, eventRole: null, constraints: null,
        }] }],
      } as any);
    }
    configChangesStore.set(editKeyForLeaf('02.01.57.00.00.99', 253, 0), { type: 'int' as const, value: 99 });
    await Promise.resolve();
    expect(rereadButton()).not.toBeDisabled();

    configChangesStore.set(editKeyForLeaf(nodeId, 253, 0), { type: 'int' as const, value: 99 });
    await waitFor(() => expect(rereadButton()).toBeDisabled());
    expect(rereadButton()).toHaveAttribute('title', 'Save or discard your edits to this node first');
    configChangesStore.resetForNewLayout();
  });

  it('blocks Re-read on another node while one node is being read', async () => {
    const held = holdReread();
    await openOverview();
    await fireEvent.click(rereadButton());
    await waitFor(() => expect(held.calls).toHaveLength(1));

    const other = '02.01.57.00.00.02';
    await eventHandlers.get('lcc-node-discovered')?.({
      payload: { nodeId: other, alias: 0x124, timestamp: OLD },
    });
    markNodeConfigRead(other);
    configSidebarStore.selectNode(other);

    await waitFor(() => expect(rereadButton()).toBeDisabled());
    expect(rereadButton()).toHaveAttribute('title', 'Another node is being read');
  });

  it('shows the failure reason, with no Retry, for an offline result', async () => {
    const held = holdReread();
    await openOverview();
    await fireEvent.click(rereadButton());
    await waitFor(() => expect(held.calls).toHaveLength(1));

    held.resolve({ kind: 'failed', reason: 'offline', message: 'gone' });

    await waitFor(() => expect(overview().getByRole('alert')).toHaveTextContent('Node is offline'));
    expect(row().getByText('Read failed')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Retry' })).not.toBeInTheDocument();
  });

  it('reports changes without moving the last-read time', async () => {
    const held = holdReread();
    await openOverview();
    await fireEvent.click(rereadButton());
    await waitFor(() => expect(held.calls).toHaveLength(1));

    held.resolve(complete({}, { hasLayoutChanges: true, changes: [CHANGE] }));

    await waitFor(() => expect(row().getByText('1 changed')).toBeInTheDocument());
    expect(overview().getByText('1 changed on the node')).toBeInTheDocument();
    expect(overview().getByText(new Date(OLD).toLocaleString())).toBeInTheDocument();
  });

  it('disables Re-read with a reason for an offline node', async () => {
    await openOverview();
    expect(rereadButton()).not.toBeDisabled();

    nodeInfoStore.update((m) => {
      const next = new Map(m);
      for (const [k, v] of next) next.set(k, { ...v, connection_status: 'NotResponding' } as any);
      return next;
    });

    await waitFor(() => expect(rereadButton()).toBeDisabled());
    expect(rereadButton()).toHaveAttribute('title', expect.stringMatching(/offline/i));
  });

  it('stages outside changes: lists them, links to the card, blocks Re-read until Discard restores', async () => {
    const held = holdReread();
    await openOverview();
    nodeTreeStore.setTree(nodeId, {
      nodeId, identity: null, connectorProfile: null,
      segments: [{ name: 'Port I/O', description: null, origin: 0, space: 253, children: [{
        kind: 'leaf', name: 'Delay', description: null, elementType: 'int', address: 16, size: 1, space: 253,
        path: ['seg:0', 'elem:3'], value: null, eventRole: null, constraints: null,
      }] }],
    } as any);
    await fireEvent.click(rereadButton());
    await waitFor(() => expect(held.calls).toHaveLength(1));

    held.resolve(complete({ staged: true }, { hasLayoutChanges: true, changes: [CHANGE] }));

    await waitFor(() => expect(row().getByText('1 changed')).toBeInTheDocument());
    expect(overview().getByRole('columnheader', { name: 'Was' })).toBeInTheDocument();
    expect(overview().getByText('Port I/O.Delay')).toBeInTheDocument();
    // SaveControls is stubbed in this file; its own tests cover the toolbar.
    // Here the Dirty Aggregation seam must count the staged change so Save enables.
    expect(effectiveNodeStore.dirtyBreakdown.capturedChanges).toBe(1);
    expect(effectiveNodeStore.isDirty).toBe(true);
    expect(rereadButton()).toBeDisabled();
    expect(rereadButton()).toHaveAttribute('title', expect.stringMatching(/save or discard/i));

    // The focused card scrolls into view once it renders; jsdom has no layout.
    Element.prototype.scrollIntoView = vi.fn();
    await fireEvent.click(overview().getByRole('button', { name: /^Go to .*Delay in configuration$/ }));
    await waitFor(() => expect(get(configSidebarStore).selectedSegment?.segmentId).toBe('seg:0'));

    await discardLayoutEdits();

    expect(discardCapturedRef).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(capturedChangesStore.hasChangesFor(nodeId)).toBe(false));
    configSidebarStore.selectNode(nodeId);
    await waitFor(() => expect(screen.getByRole('region', { name: 'Node overview' })).toBeInTheDocument());
    expect(rereadButton()).not.toBeDisabled();
    expect(overview().queryByText('Delay')).not.toBeInTheDocument();
  });
});

describe('+page channel mismatches (Spec 022 / S6 T1)', () => {
  const nodeId = '02.01.57.00.00.01';
  const OLD = '2026-04-25T12:00:00.000Z';
  const OWNER = { kind: 'channel', channelId: 'ch-1', name: 'Yard Lamp', style: 'output' };
  const MISMATCH = {
    nodeKey: '020157000001', path: 'seg:0/elem:3', space: 253, offset: '0x00000010',
    elementPath: ['seg:0', 'elem:3'], kind: 'valueBreaksRule', effectiveValue: '9',
    rule: { kind: 'fixed', value: '5' }, owner: OWNER, restoreValue: '5',
    resolutions: ['restore', 'changeSetup', 'leave'], explanations: [],
  };
  const MANAGED = { owners: [{ owner: OWNER, fields: [{ path: 'seg:0/elem:3', label: 'Port I/O.Delay' }] }] };

  function stubInvoke(mismatches: unknown[]) {
    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'get_connection_status') return { connected: true, config: { name: 'Bench Bus' } };
      if (command === 'list_pending_changes') return [];
      if (command === 'get_layout_mismatches') return { mismatches, unchecked: [], pinClashes: [] };
      if (command === 'get_managed_fields') return mismatches.length ? MANAGED : { owners: [] };
      return null;
    });
  }

  async function openOverview() {
    nodeRereadStore.resetForNewLayout();
    layoutNodeSnapshotsStore.replace([{ nodeKey: '020157000001', capturedAt: OLD } as any]);
    render(Page);
    await waitFor(() => expect(probeNodesRef).toHaveBeenCalledTimes(1));
    await eventHandlers.get('lcc-node-discovered')?.({ payload: { nodeId, alias: 0x123, timestamp: OLD } });
    await waitFor(() => expect(screen.getByText('East Panel')).toBeInTheDocument());
    markNodeConfigRead(nodeId);
    await fireEvent.click(screen.getByRole('treeitem', { name: /East Panel/ }));
    await waitFor(() => expect(screen.getByRole('region', { name: 'Node overview' })).toBeInTheDocument());
  }

  // Surfaces not reachable here (RailroadPanel and SaveControls are stubbed in this file):
  // the Railroad ChannelRow chip and the unchanged Save toolbar are left to the component tests.
  it('shows a mismatch on the overview and sidebar row, and clears it when layout-state-changed finds none', async () => {
    stubInvoke([MISMATCH]);
    await openOverview();
    await eventHandlers.get('layout-state-changed')?.({ payload: { revision: 1 } });

    const overview = within(screen.getByRole('region', { name: 'Node overview' }));
    const mismatchRegion = within(await screen.findByRole('region', { name: "Doesn't match the board" }));
    expect(mismatchRegion.getByText(/Yard Lamp/)).toBeInTheDocument();
    expect(mismatchRegion.getByText(/Port I\/O\.Delay/)).toBeInTheDocument();
    expect(mismatchRegion.getByText('9')).toBeInTheDocument();
    expect(mismatchRegion.getByText('5')).toBeInTheDocument();
    expect(overview.getByRole('heading', { name: /Managed by Bowties/ })).toBeInTheDocument();
    expect(within(overview.getByRole('region', { name: 'Managed by Bowties' })).getByText('Yard Lamp')).toBeInTheDocument();
    const row = screen.getByRole('treeitem', { name: /East Panel/ });
    expect(within(row).getByTitle(/Doesn't match the board|mismatch/i)).toBeInTheDocument();

    stubInvoke([]);
    await eventHandlers.get('layout-state-changed')?.({ payload: { revision: 2 } });
    await waitFor(() => expect(within(row).queryByTitle(/Doesn't match the board|mismatch/i)).not.toBeInTheDocument());
    expect(overview.queryByText(/Yard Lamp/)).not.toBeInTheDocument();
  });

  function setMismatchLeaf() {
    nodeTreeStore.setTree(nodeId, {
      nodeId, identity: null, connectorProfile: null,
      segments: [{ name: 'Port I/O', description: null, origin: 0, space: 253, children: [{
        kind: 'leaf', name: 'Delay', description: null, elementType: 'int', address: 16, size: 1, space: 253,
        path: ['seg:0', 'elem:3'], value: { type: 'int', value: 9 }, eventRole: null, constraints: null,
      }] }],
    } as any);
  }

  it('Restore on the overview stages the expected value as an unsaved edit, and the mismatch clears once the layout agrees', async () => {
    configChangesStore.resetForNewLayout();
    stubInvoke([MISMATCH]);
    await openOverview();
    setMismatchLeaf();
    await eventHandlers.get('layout-state-changed')?.({ payload: { revision: 1 } });

    const region = within(await screen.findByRole('region', { name: "Doesn't match the board" }));
    expect(effectiveNodeStore.dirtyBreakdown.configChanges).toBe(0);
    await fireEvent.click(region.getByRole('button', { name: 'Restore' }));

    expect(configChangesStore.visibleValue(editKeyForLeaf('020157000001', 253, 16))).toEqual({ type: 'int', value: 5 });
    expect(effectiveNodeStore.dirtyBreakdown.configChanges).toBe(1);

    stubInvoke([]);
    await eventHandlers.get('layout-state-changed')?.({ payload: { revision: 2 } });
    await waitFor(() => expect(screen.queryByRole('region', { name: "Doesn't match the board" })).not.toBeInTheDocument());
    const row = screen.getByRole('treeitem', { name: /East Panel/ });
    expect(within(row).queryByTitle(/Doesn't match the board|mismatch/i)).not.toBeInTheDocument();
    nodeTreeStore.removeTree(nodeId);
    configChangesStore.resetForNewLayout();
  });

  it('disables Restore with the re-read tooltip while a re-read is running', async () => {
    stubInvoke([MISMATCH]);
    await openOverview();
    await eventHandlers.get('layout-state-changed')?.({ payload: { revision: 1 } });
    const region = within(await screen.findByRole('region', { name: "Doesn't match the board" }));
    expect(region.getByRole('button', { name: 'Restore' })).not.toBeDisabled();

    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'reread_node_config') return new Promise(() => {});
      if (command === 'get_layout_mismatches') return { mismatches: [MISMATCH], unchecked: [], pinClashes: [] };
      if (command === 'get_managed_fields') return MANAGED;
      if (command === 'get_connection_status') return { connected: true, config: { name: 'Bench Bus' } };
      if (command === 'list_pending_changes') return [];
      return null;
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Re-read Configuration' }));

    await waitFor(() => expect(region.getByRole('button', { name: 'Restore' })).toBeDisabled());
    expect(region.getByRole('button', { name: 'Restore' })).toHaveAttribute('title', 'Configuration re-read in progress');
  });

  it('shows "1 mismatch" on the row after a re-read whose change is in group mismatch', async () => {
    stubInvoke([MISMATCH]);
    await openOverview();
    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'get_connection_status') return { connected: true, config: { name: 'Bench Bus' } };
      if (command === 'list_pending_changes') return [];
      if (command === 'reread_node_config') {
        return {
          kind: 'complete', staged: true, capturedAtPersisted: false,
          outcome: {
            nodeKey: '020157000001', valuesRead: 3, cdiChanged: false, addedPaths: [], removedPaths: [],
            dispositions: [], bowtieEffects: [], bowtieRemovals: [], hasLayoutChanges: true,
            changes: [{
              path: 'seg:0/elem:3', space: 253, offset: '0x10', oldValue: '5', newValue: '9', group: 'mismatch',
              hidden: false, owner: OWNER, elementPath: ['Port I/O', 'Delay'], treePath: ['seg:0', 'elem:3'],
            }],
          },
        };
      }
      return null;
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Re-read Configuration' }));
    const row = screen.getByRole('treeitem', { name: /East Panel/ });
    await waitFor(() => expect(within(row).getByText('1 mismatch')).toBeInTheDocument());
  });
});

describe('+page facility mismatches (Spec 022 / S8 T1)', () => {
  const nodeId = '02.01.57.00.00.01';
  const OLD = '2026-04-25T12:00:00.000Z';
  const ABS_OWNER = { kind: 'facility', facilityId: 'fac-abs', name: 'Main Line Signals' };
  const MISMATCH = {
    nodeKey: '020157000001', path: 'seg:0/elem:3', space: 253, offset: '0x00000010',
    elementPath: ['seg:0', 'elem:3'], kind: 'valueBreaksRule', effectiveValue: '9',
    rule: { kind: 'fixed', value: '5' }, owner: ABS_OWNER, restoreValue: '5',
    resolutions: ['restore', 'changeSetup', 'leave'], explanations: [],
  };
  const UNCHECKED = {
    facilityId: 'fac-panel', name: 'Yard Panel', nodeKeys: ['020157000001'],
    reason: 'occupancyEventsMissing', detail: 'a block has no occupancy event',
  };
  const MANAGED = {
    owners: [
      { owner: ABS_OWNER, fields: [{ path: 'seg:0/elem:3', label: 'Port I/O.Delay' }] },
      { owner: { kind: 'facility', facilityId: 'fac-panel', name: 'Yard Panel' }, fields: [{ path: 'seg:0/elem:4', label: 'Lamp On' }] },
    ],
  };

  it('lists a facility mismatch with Restore and Edit facility (no accept), a can\'t-check notice, both owners, and the row marker; Restore stages a facility draft', async () => {
    configChangesStore.resetForNewLayout();
    mismatchesStore.reset();
    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'get_connection_status') return { connected: true, config: { name: 'Bench Bus' } };
      if (command === 'list_pending_changes') return [];
      if (command === 'get_layout_mismatches') return { mismatches: [MISMATCH], unchecked: [UNCHECKED], pinClashes: [] };
      if (command === 'get_managed_fields') return MANAGED;
      return null;
    });
    nodeRereadStore.resetForNewLayout();
    layoutNodeSnapshotsStore.replace([{ nodeKey: '020157000001', capturedAt: OLD } as any]);
    render(Page);
    await waitFor(() => expect(probeNodesRef).toHaveBeenCalledTimes(1));
    await eventHandlers.get('lcc-node-discovered')?.({ payload: { nodeId, alias: 0x123, timestamp: OLD } });
    await waitFor(() => expect(screen.getByText('East Panel')).toBeInTheDocument());
    markNodeConfigRead(nodeId);
    await fireEvent.click(screen.getByRole('treeitem', { name: /East Panel/ }));
    await waitFor(() => expect(screen.getByRole('region', { name: 'Node overview' })).toBeInTheDocument());
    nodeTreeStore.setTree(nodeId, {
      nodeId, identity: null, connectorProfile: null,
      segments: [{ name: 'Port I/O', description: null, origin: 0, space: 253, children: [{
        kind: 'leaf', name: 'Delay', description: null, elementType: 'int', address: 16, size: 1, space: 253,
        path: ['seg:0', 'elem:3'], value: { type: 'int', value: 9 }, eventRole: null, constraints: null,
      }] }],
    } as any);
    await eventHandlers.get('layout-state-changed')?.({ payload: { revision: 1 } });

    const region = within(await screen.findByRole('region', { name: "Doesn't match the board" }));
    expect(region.getByText(/Main Line Signals/)).toBeInTheDocument();
    expect(region.getByText(/Port I\/O\.Delay/)).toBeInTheDocument();
    expect(region.getByText('9')).toBeInTheDocument();
    expect(region.getByText('5')).toBeInTheDocument();
    expect(region.getByRole('button', { name: 'Edit facility' })).toBeInTheDocument();
    expect(region.queryByRole('button', { name: /accept/i })).not.toBeInTheDocument();

    const overview = within(screen.getByRole('region', { name: 'Node overview' }));
    expect(overview.getByText(/can't check Yard Panel: a block has no occupancy event/)).toBeInTheDocument();
    const managed = within(overview.getByRole('region', { name: 'Managed by Bowties' }));
    expect(managed.getByText('Main Line Signals')).toBeInTheDocument();
    expect(managed.getByText('Yard Panel')).toBeInTheDocument();
    const row = screen.getByRole('treeitem', { name: /East Panel/ });
    expect(within(row).getByTitle(/Doesn't match the board|mismatch/i)).toBeInTheDocument();

    await fireEvent.click(region.getByRole('button', { name: 'Restore' }));
    expect(configChangesStore.draftEntries()).toEqual([
      expect.objectContaining({ value: { type: 'int', value: 5 }, origin: { facilityId: 'fac-abs' } }),
    ]);
    expect(effectiveNodeStore.dirtyBreakdown.configChanges).toBe(1);

    nodeTreeStore.removeTree(nodeId);
    configChangesStore.resetForNewLayout();
  });

  it('Edit facility switches to the Railroad tab and opens that facility\'s editor', async () => {
    openFacilityEditorRef.mockClear();
    mismatchesStore.reset();
    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'get_connection_status') return { connected: true, config: { name: 'Bench Bus' } };
      if (command === 'list_pending_changes') return [];
      if (command === 'get_layout_mismatches') return { mismatches: [MISMATCH], unchecked: [], pinClashes: [] };
      if (command === 'get_managed_fields') return MANAGED;
      return null;
    });
    nodeRereadStore.resetForNewLayout();
    layoutNodeSnapshotsStore.replace([{ nodeKey: '020157000001', capturedAt: OLD } as any]);
    render(Page);
    await waitFor(() => expect(probeNodesRef).toHaveBeenCalledTimes(1));
    await eventHandlers.get('lcc-node-discovered')?.({ payload: { nodeId, alias: 0x123, timestamp: OLD } });
    await waitFor(() => expect(screen.getByText('East Panel')).toBeInTheDocument());
    markNodeConfigRead(nodeId);
    await fireEvent.click(screen.getByRole('treeitem', { name: /East Panel/ }));
    await eventHandlers.get('layout-state-changed')?.({ payload: { revision: 1 } });

    const region = within(await screen.findByRole('region', { name: "Doesn't match the board" }));
    await fireEvent.click(region.getByRole('button', { name: 'Edit facility' }));

    expect(openFacilityEditorRef).toHaveBeenCalledWith('fac-abs');
    expect(screen.getByRole('tab', { name: /Railroad/ })).toHaveAttribute('aria-selected', 'true');
  });
});

describe('+page Write Layout to Boards (Spec 023 / S1)', () => {
  function useBus(connected: boolean) {
    invokeRef.mockImplementation(async (command: string) => {
      if (command === 'get_connection_status') {
        return { connected, config: connected ? { name: 'Bench Bus' } : null };
      }
      if (command === 'list_pending_changes') return [];
      if (command === 'compare_layout_to_boards') {
        return {
          kind: 'complete',
          boards: [{ nodeKey: '050101010101', status: 'skipped', reason: 'The board is offline.' }],
        };
      }
      return null;
    });
  }

  async function renderWithOpenLayout() {
    boardWriteStore.resetForNewLayout();
    layoutStore.setActiveContext({
      layoutId: 'Club Layout',
      rootPath: 'C:/layouts/Club Layout',
      mode: 'offline_file',
      pendingChangeCount: 0,
    });
    render(Page);
    await waitFor(() => expect(eventHandlers.has('menu-write-layout-to-boards')).toBe(true));
  }

  const menuStates = () => invokeRef.mock.calls.filter(([c]) => c === 'update_menu_state').map(([, a]) => a);

  it('enables the menu item and shows the comparison from the menu event', async () => {
    useBus(true);
    await renderWithOpenLayout();
    await waitFor(() => expect(menuStates().at(-1)?.canWriteLayoutToBoards).toBe(true));

    await eventHandlers.get('menu-write-layout-to-boards')!({ payload: null });

    const dialog = await screen.findByRole('dialog');
    await waitFor(() => expect(dialog).toHaveTextContent('The board is offline.'));
    expect(dialog).toHaveTextContent('Write Layout to Boards');
    expect(dialog).toHaveTextContent('Club Layout');
  });

  it('opens nothing without a connection', async () => {
    useBus(false);
    await renderWithOpenLayout();
    await waitFor(() => expect(menuStates().at(-1)?.canWriteLayoutToBoards).toBe(false));

    await eventHandlers.get('menu-write-layout-to-boards')!({ payload: null });

    expect(screen.queryByText('Write Layout to Boards')).not.toBeInTheDocument();
    expect(invokeRef).not.toHaveBeenCalledWith('compare_layout_to_boards', expect.anything());
  });
});

describe('+page Save Layout As', () => {
  const ORIGINAL = 'C:/layouts/Yard';
  const COPY = 'C:/layouts/Yard 2';

  async function renderConnectedWithOpenLayout() {
    boardWriteStore.resetForNewLayout();
    layoutStore.setActiveContext({
      layoutId: 'Yard',
      rootPath: ORIGINAL,
      mode: 'offline_file',
      pendingChangeCount: 0,
    });
    render(Page);
    await waitFor(() => expect(eventHandlers.has('menu-save-layout-as')).toBe(true));
    await waitFor(() => expect(listChannelsRef).toHaveBeenCalled());
  }

  const menuStates = () => invokeRef.mock.calls.filter(([c]) => c === 'update_menu_state').map(([, a]) => a);

  it('copies to the chosen folder and saves unsaved edits there, never to the boards', async () => {
    vi.mocked(switchToLayoutCopy).mockResolvedValue({
      layoutId: 'Yard 2',
      rootPath: COPY,
      mode: 'offline_file',
      capturedAt: null,
      pendingChangeCount: 0,
      layoutNodeKeys: [],
    });
    vi.mocked(saveLayoutDirectory).mockResolvedValue({
      warnings: [],
      layout: makeOfflineLayout(),
      persistedNodeIds: [],
      nodeSnapshots: [],
    } as any);
    dialogOpenRef.mockImplementation(async () => 'C:/layouts');
    // Slower than a channel reload, as the real file write can be.
    vi.mocked(addKnownLayout).mockImplementationOnce(
      () => new Promise((resolve) => setTimeout(() => resolve([]), 20)),
    );
    await renderConnectedWithOpenLayout();
    channelsStore.addPendingChannels([{ id: 'unsaved-channel', name: 'Block 1' } as any]);

    await eventHandlers.get('menu-save-layout-as')!({ payload: null });
    const dialog = await screen.findByRole('dialog', { name: 'Save Layout As' });
    await fireEvent.input(within(dialog).getByTestId('new-layout-name'), { target: { value: 'Yard 2' } });
    await fireEvent.click(within(dialog).getByText('Browse…'));
    await waitFor(() => expect(within(dialog).getByTestId('new-layout-create')).toBeEnabled());
    await fireEvent.click(within(dialog).getByTestId('new-layout-create'));

    await waitFor(() => expect(saveLayoutDirectory).toHaveBeenCalled());
    expect(switchToLayoutCopy).toHaveBeenCalledWith(COPY);
    expect(saveLayoutDirectory).toHaveBeenCalledWith(COPY, true, [
      expect.objectContaining({ type: 'createChannel' }),
    ]);
    expect(saveLayoutWithBusWrites).not.toHaveBeenCalled();
    expect(layoutStore.activeContext?.rootPath).toBe(COPY);
    expect(screen.queryByRole('dialog', { name: 'Save Layout As' })).not.toBeInTheDocument();
  });

  it('is not offered while the boards are being compared', async () => {
    await renderConnectedWithOpenLayout();
    await waitFor(() => expect(menuStates().at(-1)?.canSaveLayoutAs).toBe(true));

    boardWriteStore.start('run-1');
    await waitFor(() => expect(menuStates().at(-1)?.canSaveLayoutAs).toBe(false));
    await eventHandlers.get('menu-save-layout-as')!({ payload: null });

    expect(screen.queryByRole('dialog', { name: 'Save Layout As' })).not.toBeInTheDocument();
    boardWriteStore.resetForNewLayout();
  });
});
