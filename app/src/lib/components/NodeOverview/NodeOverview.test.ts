import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import NodeOverview from './NodeOverview.svelte';
import { nodeInfoStore } from '$lib/stores/nodeInfo';
import { layoutNodeSnapshotsStore } from '$lib/stores/layoutNodeSnapshots.svelte';
import type { DiscoveredNode } from '$lib/api/tauri';
import type { OfflineNodeSnapshot } from '$lib/api/layout';

const NODE_KEY = '020157000001';

function liveNode(snip: Partial<Record<string, string>> = {}): DiscoveredNode {
  return {
    node_id: [0x02, 0x01, 0x57, 0x00, 0x00, 0x01],
    alias: 0x123,
    snip_data: {
      user_name: 'East Panel',
      user_description: '',
      manufacturer: 'ACME',
      model: 'Node-8',
      hardware_version: '1.2',
      software_version: '3.4',
      ...snip,
    },
  } as unknown as DiscoveredNode;
}

function seedNode(node: DiscoveredNode) {
  nodeInfoStore.set(new Map([[NODE_KEY, node]]));
}

function seedSnapshot(capturedAt: string) {
  layoutNodeSnapshotsStore.replace([
    { nodeKey: NODE_KEY, capturedAt } as unknown as OfflineNodeSnapshot,
  ]);
}

describe('NodeOverview', () => {
  beforeEach(() => {
    nodeInfoStore.set(new Map());
    layoutNodeSnapshotsStore.clear();
  });

  it('renders the node identity fields and dotted Node ID', () => {
    seedNode(liveNode());
    render(NodeOverview, { nodeId: NODE_KEY });

    expect(screen.getByRole('heading', { name: 'East Panel' })).toBeInTheDocument();
    expect(screen.getByText('ACME')).toBeInTheDocument();
    expect(screen.getByText('Node-8')).toBeInTheDocument();
    expect(screen.getByText('1.2')).toBeInTheDocument();
    expect(screen.getByText('3.4')).toBeInTheDocument();
    expect(screen.getByText('02.01.57.00.00.01')).toBeInTheDocument();
  });

  it('shows a dash for empty identity values', () => {
    seedNode(liveNode({ hardware_version: '', software_version: '' }));
    render(NodeOverview, { nodeId: NODE_KEY });

    expect(screen.getAllByText('—')).toHaveLength(2);
  });

  it('shows the formatted last-read time from the saved snapshot', () => {
    seedNode(liveNode());
    seedSnapshot('2026-04-25T12:00:00.000Z');
    render(NodeOverview, { nodeId: NODE_KEY });

    expect(
      screen.getByText(new Date('2026-04-25T12:00:00.000Z').toLocaleString()),
    ).toBeInTheDocument();
  });

  it('says the node is not saved when there is no snapshot', () => {
    seedNode(liveNode());
    render(NodeOverview, { nodeId: NODE_KEY });

    expect(screen.getByText('Not saved in this layout')).toBeInTheDocument();
  });

  it('shows a placeholder note instead of a Node ID for placeholder boards', () => {
    render(NodeOverview, { nodeId: 'placeholder:abc-123' });

    expect(screen.getByText('Placeholder board')).toBeInTheDocument();
    expect(screen.queryByText('Node ID')).not.toBeInTheDocument();
  });
});
