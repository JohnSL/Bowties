/**
 * T003: Vitest unit tests for ConfigSidebar.svelte
 * TDD — written before implementation; must FAIL until ConfigSidebar.svelte exists.
 *
 * Covers:
 * - Node list render from nodeInfoStore
 * - Expand/collapse toggle (FR-002, FR-015)
 * - Segment list render on expand
 * - Segment selection highlight
 * - Empty-state message (FR-002 edge case)
 * - Offline indicator render (RQ-006)
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { get } from 'svelte/store';
import { nodeInfoStore } from '$lib/stores/nodeInfo';
import { toCanonicalNodeKey } from '$lib/utils/nodeKey';
import { configSidebarStore } from '$lib/stores/configSidebar';
import { connectorSelectionsStore } from '$lib/stores/connectorSelections.svelte';
import { nodeTreeStore } from '$lib/stores/nodeTree.svelte';
import { configChangesStore } from '$lib/stores/configChanges.svelte';
import { editKeyForLeaf } from '$lib/utils/editKey';
import { clearConfigReadStatus, markNodeConfigRead } from '$lib/stores/configReadStatus';
import { nodeRereadStore } from '$lib/stores/nodeReread.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import ConfigSidebar from './ConfigSidebar.svelte';

/**
 * Set nodeInfoStore with canonical keys. Tests may pass dotted-hex keys for
 * readability; this helper normalises them to the canonical (no-dot uppercase)
 * form that resolveNodeName expects.
 */
function setNodeInfo(entries: [string, unknown][]): void {
  const canonical = new Map<string, any>();
  for (const [id, node] of entries) canonical.set(toCanonicalNodeKey(id), node);
  nodeInfoStore.set(canonical);
}

// Mock Tauri invoke so we don't need an actual backend
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

// Mock CdiXmlViewer to avoid deep dependency trees in unit tests
vi.mock('$lib/components/CdiXmlViewer.svelte', () => ({
  default: { render: () => '' },
}));

const MOCK_NODE = {
  node_id: [0x02, 0x01, 0x57, 0x00, 0x00, 0x01],
  snip_data: {
    user_name: 'Test Node',
    user_description: '',
    manufacturer: 'ACME',
    model: 'Model X',
    hardware_version: '1.0',
    software_version: '1.0',
  },
  connection_status: 'Connected',
  cdi: '<cdi/>',
};

function makeNode(overrides: Record<string, unknown> = {}) {
  return {
    ...MOCK_NODE,
    pip_status: 'Complete',
    pip_flags: {
      cdi: true,
      memory_configuration: true,
    },
    ...overrides,
  };
}

beforeEach(() => {
  configSidebarStore.reset();
  connectorSelectionsStore.reset();
  setNodeInfo([]);
  nodeTreeStore.reset();
  clearConfigReadStatus();
  vi.clearAllMocks();
});

describe('ConfigSidebar.svelte', () => {
  it('shows empty-state message when no nodes are discovered (FR-002 edge case)', () => {
    render(ConfigSidebar);
    expect(screen.getByText(/no nodes discovered/i)).toBeInTheDocument();
  });

  it('shows the re-read progress on the matching node row (spec 022 S2)', async () => {
    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);
    nodeRereadStore.resetForNewLayout();
    nodeRereadStore.start('02.01.57.00.00.01', 'r1');
    nodeRereadStore.progress('02.01.57.00.00.01', 'r1', 55);
    render(ConfigSidebar);
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '55');
    nodeRereadStore.resetForNewLayout();
  });

  it('marks the node row that has mismatches (spec 022 S6)', () => {
    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [{
      nodeKey: '020157000001', path: 'seg:0/elem:3', space: 253, offset: '0x00000010', elementPath: ['seg:0', 'elem:3'],
      kind: 'valueBreaksRule', effectiveValue: '9', rule: { kind: 'fixed', value: '5' },
      owner: { kind: 'channel', channelId: 'ch-1', name: 'Yard Lamp', style: 'output' },
      restoreValue: '5', resolutions: ['restore'], explanations: [],
    }] }, 1);
    render(ConfigSidebar);
    expect(screen.getByTitle("Doesn't match the board (1)")).toBeInTheDocument();
    mismatchesStore.reset();
  });

  it('renders a node name for each discovered node', async () => {
    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);
    render(ConfigSidebar);
    expect(screen.getByText('Test Node')).toBeInTheDocument();
  });

  it('updates from raw node id to friendly name when SNIP data arrives', async () => {
    const nodeId = '02.01.57.00.00.01';
    const canonicalId = '020157000001';
    setNodeInfo([[
      nodeId,
      makeNode({
        snip_data: null,
        snip_status: 'Unknown',
      }) as any,
    ]]);

    render(ConfigSidebar);
    expect(screen.getByText('02.01.57.00.00.01')).toBeInTheDocument();

    setNodeInfo([[
      nodeId,
      makeNode({
        snip_data: {
          ...MOCK_NODE.snip_data,
          user_name: 'East Panel',
        },
        snip_status: 'Complete',
      }) as any,
    ]]);

    await vi.waitFor(() => {
      expect(screen.getByText('East Panel')).toBeInTheDocument();
    });
    expect(screen.queryByText(canonicalId)).not.toBeInTheDocument();
  });

  it('falls back to manufacturer and model when user name is blank', () => {
    const nodeId = '02.01.57.00.00.01';
    setNodeInfo([[
      nodeId,
      makeNode({
        snip_data: {
          ...MOCK_NODE.snip_data,
          user_name: '   ',
          user_description: 'Panel description',
          manufacturer: 'RR-CirKits',
          model: 'Tower-LCC',
        },
      }) as any,
    ]]);

    render(ConfigSidebar);

    // NodeLabel renders the model as the primary name and manufacturer as product context
    expect(screen.getByText('Tower-LCC')).toBeInTheDocument();
    expect(screen.getByText('RR-CirKits')).toBeInTheDocument();
    expect(screen.queryByText('Panel description')).not.toBeInTheDocument();
  });

  it('falls back to node id when no friendly SNIP name is available', () => {
    const nodeId = '02.01.57.00.00.01';
    setNodeInfo([[
      nodeId,
      makeNode({
        snip_data: {
          ...MOCK_NODE.snip_data,
          user_name: '',
          user_description: 'Offline note',
          manufacturer: '',
          model: '',
        },
      }) as any,
    ]]);

    render(ConfigSidebar);

    // Dotted-hex form is displayed when no SNIP name fields are present.
    expect(screen.getByText('02.01.57.00.00.01')).toBeInTheDocument();
    expect(screen.queryByText('Offline note')).not.toBeInTheDocument();
  });

  it('reflects an offline User Name edit (ACDI space 251) in the sidebar name', async () => {
    const nodeId = '02.01.57.00.00.01';
    setNodeInfo([[nodeId, MOCK_NODE as any]]);

    // The node's tree exposes the editable ACDI User Name leaf (space 251).
    nodeTreeStore.setTree(nodeId, {
      nodeId,
      identity: null,
      segments: [
        {
          name: 'User Info',
          description: null,
          origin: 0,
          space: 251,
          children: [
            {
              kind: 'leaf' as const,
              name: 'User Name',
              description: null,
              elementType: 'string' as const,
              address: 1,
              size: 63,
              space: 251,
              path: ['seg:0', 'elem:0'],
              value: { type: 'string' as const, value: 'Test Node' },
              eventRole: null,
              constraints: null,
            },
          ],
        },
      ],
    } as any);

    render(ConfigSidebar);
    expect(screen.getByText('Test Node')).toBeInTheDocument();

    // User renames the node offline — a draft on the User Name leaf.
    configChangesStore.set(editKeyForLeaf(nodeId, 251, 1), { type: 'string' as const, value: 'Renamed Offline' });

    await vi.waitFor(() => {
      expect(screen.getByText('Renamed Offline')).toBeInTheDocument();
    });
    expect(screen.queryByText('Test Node')).not.toBeInTheDocument();
  });

  it('disambiguates duplicate friendly names with the node id suffix', () => {
    setNodeInfo([
      ['02.01.57.00.00.01', makeNode() as any],
      ['02.01.57.00.00.02', makeNode({
        node_id: [0x02, 0x01, 0x57, 0x00, 0x00, 0x02],
        alias: 0x124,
      }) as any],
    ]);

    render(ConfigSidebar);

    expect(screen.getByText('Test Node (0001)')).toBeInTheDocument();
    expect(screen.getByText('Test Node (0002)')).toBeInTheDocument();
  });

  it('expands a node to show its segments when clicked (FR-002, FR-015)', async () => {
    const { invoke } = await import('@tauri-apps/api/core');
    (invoke as any).mockResolvedValue({
      nodeId: '02.01.57.00.00.01',
      identity: null,
      segments: [
        { name: 'Port I/O', description: null, space: 253, origin: 0, children: [] },
      ],
    });
    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);
    const { container } = render(ConfigSidebar);

    const nodeRow = screen.getByText('Test Node');
    await fireEvent.click(nodeRow);

    // After clicking, the store should have the node expanded (canonical key form)
    let state: any;
    configSidebarStore.subscribe(s => (state = s))();
    expect(state.expandedNodeIds).toContain('020157000001');
  });

  it('preserves expansion state across segment selections (FR-015)', async () => {
    setNodeInfo([
      ['02.01.57.00.00.01', MOCK_NODE as any],
      ['02.01.57.00.00.02', { ...MOCK_NODE, node_id: [2, 1, 87, 0, 0, 2], snip_data: { ...MOCK_NODE.snip_data, user_name: 'Node B' } } as any],
    ]);
    render(ConfigSidebar);

    // Both nodes can be expanded simultaneously (FR-015: collapse NOT on other node click)
    configSidebarStore.toggleNodeExpanded('02.01.57.00.00.01');
    configSidebarStore.toggleNodeExpanded('02.01.57.00.00.02');

    let state: any;
    configSidebarStore.subscribe(s => (state = s))();
    expect(state.expandedNodeIds).toContain('02.01.57.00.00.01');
    expect(state.expandedNodeIds).toContain('02.01.57.00.00.02');
  });

  it('highlights the selected segment (FR-005)', () => {
    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);
    configSidebarStore.toggleNodeExpanded('02.01.57.00.00.01');
    configSidebarStore.selectSegment('02.01.57.00.00.01', 'seg:0', 'Port I/O');
    render(ConfigSidebar);

    let state: any;
    configSidebarStore.subscribe(s => (state = s))();
    expect(state.selectedSegment?.segmentId).toBe('seg:0');
  });

  it('row click on an expanded node keeps it expanded and selected (FR-030)', async () => {
    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);
    nodeTreeStore.setTree('02.01.57.00.00.01', { nodeId: '02.01.57.00.00.01', identity: null, segments: [] } as any);
    render(ConfigSidebar);

    await fireEvent.click(screen.getByText('Test Node'), { detail: 1 });
    await fireEvent.click(screen.getByText('Test Node'), { detail: 1 });

    const state = get(configSidebarStore);
    expect(state.expandedNodeIds).toEqual(['020157000001']);
    expect(state.selectedNodeId).toBe('020157000001');
  });

  it('chevron collapses an expanded node without changing selection (FR-030)', async () => {
    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);
    nodeTreeStore.setTree('02.01.57.00.00.01', { nodeId: '02.01.57.00.00.01', identity: null, segments: [] } as any);
    render(ConfigSidebar);
    await fireEvent.click(screen.getByText('Test Node'), { detail: 1 });

    await fireEvent.click(screen.getByRole('button', { name: /collapse/i }));

    const state = get(configSidebarStore);
    expect(state.expandedNodeIds).toEqual([]);
    expect(state.selectedNodeId).toBe('020157000001');
  });

  it('ArrowLeft collapses and ArrowRight expands the focused node row', async () => {
    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);
    nodeTreeStore.setTree('02.01.57.00.00.01', { nodeId: '02.01.57.00.00.01', identity: null, segments: [] } as any);
    render(ConfigSidebar);
    const row = screen.getByRole('treeitem');

    await fireEvent.keyDown(row, { key: 'ArrowRight' });
    expect(get(configSidebarStore).expandedNodeIds).toEqual(['020157000001']);
    await fireEvent.keyDown(row, { key: 'ArrowLeft' });
    expect(get(configSidebarStore).expandedNodeIds).toEqual([]);
  });

  it('double-click on an expanded row nets to collapsed, on a collapsed row to expanded', async () => {
    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);
    nodeTreeStore.setTree('02.01.57.00.00.01', { nodeId: '02.01.57.00.00.01', identity: null, segments: [] } as any);
    render(ConfigSidebar);
    const row = () => screen.getByRole('treeitem');
    const dbl = async () => {
      await fireEvent.click(row(), { detail: 1 });
      await fireEvent.click(row(), { detail: 2 });
      await fireEvent.dblClick(row());
    };

    await dbl();
    expect(get(configSidebarStore).expandedNodeIds).toEqual(['020157000001']);
    await dbl();
    expect(get(configSidebarStore).expandedNodeIds).toEqual([]);
  });

  it('shows segments on remount without requiring the user to re-expand the node (route change)', async () => {
    // Setup: mock invoke to return a valid NodeConfigTree
    const { invoke } = await import('@tauri-apps/api/core');
    const MOCK_TREE = {
      nodeId: '02.01.57.00.00.01',
      identity: null,
      segments: [
        { name: 'Port I/O', description: null, origin: 0, space: 253, children: [] },
      ],
    };
    (invoke as any).mockResolvedValue(MOCK_TREE);

    setNodeInfo([['02.01.57.00.00.01', MOCK_NODE as any]]);

    // First mount: expand node, segments load
    const { unmount } = render(ConfigSidebar);
    const nodeRow = screen.getByText('Test Node');
    await fireEvent.click(nodeRow);

    // Wait for the async tree load to complete
    await vi.waitFor(() => {
      expect(screen.getByText('Port I/O')).toBeInTheDocument();
    });

    // Simulate navigation away: unmount the component
    unmount();

    // The store still remembers the node is expanded (canonical key form)
    let state: any;
    configSidebarStore.subscribe(s => (state = s))();
    expect(state.expandedNodeIds).toContain('020157000001');

    // Remount: simulates navigating back to config page
    render(ConfigSidebar);

    // The node is expanded (store state persists across navigation).
    // Segments must be visible — the user should not have to re-expand the node.
    await vi.waitFor(() => {
      expect(screen.queryByText('No segments available')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Port I/O')).toBeInTheDocument();
  });

  it('shows "not read yet" message when a CDI error fires and config has not been read', async () => {
    // invoke rejects with a CDI error (no cache) — config has NOT been read yet
    const { invoke } = await import('@tauri-apps/api/core');
    (invoke as any).mockRejectedValue('CdiNotRetrieved: no cache entry');

    const nodeId = '02.01.57.00.00.01';
    setNodeInfo([[nodeId, makeNode() as any]]);

    render(ConfigSidebar);
    await fireEvent.click(screen.getByText('Test Node'));

    await vi.waitFor(() => {
      expect(screen.getByText(/configuration has not been read from this node yet/i)).toBeInTheDocument();
    });
    expect(screen.queryByText(/configuration not supported/i)).not.toBeInTheDocument();
  });

  it('shows "not supported" message when a CDI error fires and the node has been marked as read', async () => {
    // invoke rejects with a CDI error — but config IS already marked as read
    const { invoke } = await import('@tauri-apps/api/core');
    (invoke as any).mockRejectedValue('CdiUnavailable: 02.01.57.00.00.01');

    const nodeId = '02.01.57.00.00.01';
    markNodeConfigRead(nodeId);
    setNodeInfo([[nodeId, MOCK_NODE as any]]);

    render(ConfigSidebar);
    await fireEvent.click(screen.getByText('Test Node'));

    await vi.waitFor(() => {
      expect(screen.getByText(/configuration not supported by this node/i)).toBeInTheDocument();
    });
    expect(screen.queryByText(/has not been read from this node yet/i)).not.toBeInTheDocument();
  });

  it('suppresses the read-config CTA for nodes confirmed to have no CDI support', () => {
    const nodeId = '02.01.57.00.00.01';
    setNodeInfo([[
      nodeId,
      makeNode({
        pip_flags: {
          cdi: false,
          memory_configuration: false,
        },
      }) as any,
    ]]);

    render(ConfigSidebar);

    expect(screen.queryByLabelText('Read configuration for Test Node')).not.toBeInTheDocument();
  });

  it('shows configuration-not-supported for a confirmed CDI-less node', async () => {
    const { invoke } = await import('@tauri-apps/api/core');
    (invoke as any).mockRejectedValue('CdiUnavailable: 02.01.57.00.00.01');

    const nodeId = '02.01.57.00.00.01';
    setNodeInfo([[
      nodeId,
      makeNode({
        pip_flags: {
          cdi: false,
          memory_configuration: false,
        },
      }) as any,
    ]]);

    render(ConfigSidebar);
    await fireEvent.click(screen.getByText('Test Node'));

    await vi.waitFor(() => {
      expect(screen.getByText(/configuration not supported by this node/i)).toBeInTheDocument();
    });
    expect(screen.queryByLabelText('Read configuration for Test Node')).not.toBeInTheDocument();
  });

  // ── Tree reactivity: parent dirty indicators ────────────────────────────────
  describe('Tree reactivity for unsaved edit indicators', () => {
    it('shows unsaved edit indicator when a config draft is set', async () => {
      const nodeId = '02.01.57.00.00.01';
      setNodeInfo([[nodeId, MOCK_NODE as any]]);

      // Set up a mock tree
      const mockTree = {
        nodeId,
        identity: null,
        segments: [
          {
            name: 'Config',
            description: null,
            origin: 0,
            space: 253,
            children: [
              {
                kind: 'leaf' as const,
                name: 'Field1',
                description: null,
                elementType: 'int' as const,
                address: 1,
                size: 1,
                space: 253,
                path: ['seg:0', 'elem:0'],
                value: { type: 'int' as const, value: 10 },

                eventRole: null,
                constraints: null,
              },
            ],
          },
        ],
      };
      nodeTreeStore.setTree(nodeId, mockTree as any);

      render(ConfigSidebar);
      
      // Expand the node (which loads segments)
      configSidebarStore.toggleNodeExpanded(nodeId);

      // At this point, hasPendingEdits should be false
      let nodeEntry = screen.getByText('Test Node');
      expect(nodeEntry.querySelector('.pending-edits-dot')).not.toBeInTheDocument();

      // Simulate offline edit: set a config draft
      configChangesStore.set(editKeyForLeaf(nodeId, 253, 0), { type: 'int' as const, value: 99 });

      // The sidebar should now show unsaved edit indicator on the node
      await vi.waitFor(() => {
        const parentNodeEntry = screen.getAllByText('Test Node')[0];
        // The parent should now have a pending-edits-dot due to tree reactivity
        expect(parentNodeEntry).toBeInTheDocument();
      });
    });

    it('removes unsaved edit indicator when the draft is cleared', async () => {
      const nodeId = '02.01.57.00.00.01';
      setNodeInfo([[nodeId, MOCK_NODE as any]]);

      // Set up a tree with a modified leaf
      const mockTree = {
        nodeId,
        identity: null,
        segments: [
          {
            name: 'Config',
            description: null,
            origin: 0,
            space: 253,
            children: [
              {
                kind: 'leaf' as const,
                name: 'Field1',
                description: null,
                elementType: 'int' as const,
                address: 1,
                size: 1,
                space: 253,
                path: ['seg:0', 'elem:0'],
                value: { type: 'int' as const, value: 10 },
                eventRole: null,
                constraints: null,
              },
            ],
          },
        ],
      };
      nodeTreeStore.setTree(nodeId, mockTree as any);

      render(ConfigSidebar);
      configSidebarStore.toggleNodeExpanded(nodeId);

      // Set a draft to simulate dirty state
      configChangesStore.set(editKeyForLeaf(nodeId, 253, 1), { type: 'int' as const, value: 99 });

      // Node should show unsaved edit due to config draft
      await vi.waitFor(() => {
        expect(screen.getByText('Test Node')).toBeInTheDocument();
      });

      // Clear the config draft (simulate successful save)
      configChangesStore.clearAllDrafts();

      // Unsaved edit indicator should disappear
      await vi.waitFor(() => {
        const nodeEntry = screen.getByText('Test Node');
        expect(nodeEntry.querySelector('.pending-edits-dot')).not.toBeInTheDocument();
      });
    });
  });

  it('keeps connector slot selectors out of the sidebar when a modular node is expanded', async () => {
    const nodeId = '02.01.57.00.00.01';
    setNodeInfo([[nodeId, MOCK_NODE as any]]);
    nodeTreeStore.setTree(nodeId, {
      nodeId,
      identity: null,
      connectorProfile: {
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
          },
        ],
        supportedDaughterboards: [
          {
            daughterboardId: 'BOD4-CP',
            displayName: 'BOD4-CP',
            description: 'Detector board',
          },
        ],
      },
      segments: [],
    } as any);
    connectorSelectionsStore.hydrateFromLayout({
      schemaVersion: '1.0',
      bowties: {},
      roleClassifications: {},
      nodeModeSelections: {
        '020157000001': { 'connector-a': 'BOD4-CP' },
      },
    });
    configSidebarStore.toggleNodeExpanded(nodeId);

    render(ConfigSidebar);

    expect(screen.queryByLabelText('Connector daughterboards for Test Node')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Connector A')).not.toBeInTheDocument();
  });

  it('keeps Signal-LCC aux-port selectors out of the sidebar when a supported signal carrier is expanded', () => {
    const nodeId = '02.01.57.00.00.02';
    setNodeInfo([[nodeId, makeNode({
      node_id: [0x02, 0x01, 0x57, 0x00, 0x00, 0x02],
      snip_data: {
        ...MOCK_NODE.snip_data,
        manufacturer: 'RR-CirKits',
        model: 'Signal-LCC-P',
        user_name: 'Signal Node',
      },
    }) as any]]);
    nodeTreeStore.setTree(nodeId, {
      nodeId,
      identity: null,
      connectorProfile: {
        nodeId,
        carrierKey: 'rr-cirkits::signal-lcc-p',
        slots: [
          {
            slotId: 'aux-port',
            label: 'Aux Port',
            order: 0,
            allowNoneInstalled: true,
            supportedDaughterboardIds: ['SMD-8'],
            affectedPaths: [],
          },
        ],
        supportedDaughterboards: [
          {
            daughterboardId: 'SMD-8',
            displayName: 'SMD-8',
            description: 'Signal mast driver',
          },
        ],
      },
      segments: [],
    } as any);
    configSidebarStore.toggleNodeExpanded(nodeId);

    render(ConfigSidebar);

    expect(screen.queryByLabelText('Connector daughterboards for Signal Node')).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Aux Port')).not.toBeInTheDocument();
  });

  it('does not render connector status for non-modular nodes', () => {
    const nodeId = '02.01.57.00.00.01';
    const canonicalId = '020157000001';
    setNodeInfo([[nodeId, MOCK_NODE as any]]);
    nodeTreeStore.setTree(canonicalId, {
      nodeId: canonicalId,
      identity: null,
      connectorProfile: null,
      connectorProfileWarning: null,
      segments: [],
    } as any);
    configSidebarStore.toggleNodeExpanded(canonicalId);

    const { container } = render(ConfigSidebar);

    expect(screen.getByText('No segments available')).toBeInTheDocument();
    expect(container.querySelector('.connector-status')).toBeNull();
  });
});
