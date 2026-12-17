import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import type { NodeRereadSession } from '$lib/stores/nodeReread.svelte';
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

describe('NodeOverview re-read controls (spec 022 S2)', () => {
  beforeEach(() => {
    nodeInfoStore.set(new Map());
    layoutNodeSnapshotsStore.clear();
    seedNode(liveNode());
  });

  function setup(extra: Record<string, unknown> = {}) {
    const handlers = { onReread: vi.fn(), onCancel: vi.fn(), onRetry: vi.fn() };
    render(NodeOverview, { nodeId: NODE_KEY, ...handlers, ...extra });
    return handlers;
  }

  const reading: NodeRereadSession = { status: 'reading', percentage: 30, readId: 'r1' };

  it('Re-read Configuration emits onReread', async () => {
    const h = setup();
    await fireEvent.click(screen.getByRole('button', { name: 'Re-read Configuration' }));
    expect(h.onReread).toHaveBeenCalledTimes(1);
  });

  it('is disabled with the reason as a tooltip when a disabled reason is given', async () => {
    const h = setup({ rereadDisabledReason: 'Node is offline' });
    const button = screen.getByRole('button', { name: 'Re-read Configuration' });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute('title', 'Node is offline');
    await fireEvent.click(button);
    expect(h.onReread).not.toHaveBeenCalled();
  });

  it('while reading shows progress and Cancel, and disables Re-read', async () => {
    const h = setup({ rereadSession: reading, rereadDisabledReason: 'Already reading' });
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '30');
    expect(screen.getByRole('button', { name: 'Re-read Configuration' })).toBeDisabled();
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(h.onCancel).toHaveBeenCalledTimes(1);
  });

  it('summarizes an unchanged read', () => {
    setup({ rereadSession: { status: 'succeeded', percentage: 100, readId: 'r1', result: { kind: 'noChanges', valuesRead: 12 } } });
    expect(screen.getByText('Read 12 values · No changes')).toBeInTheDocument();
  });

  it('summarizes a read with changes', () => {
    setup({ rereadSession: { status: 'succeeded', percentage: 100, readId: 'r1', result: { kind: 'changed', count: 2, valuesRead: 12 } } });
    expect(screen.getByText('2 changed on the node')).toBeInTheDocument();
  });

  it('shows the failure reason and Retry', async () => {
    const h = setup({ rereadSession: { status: 'failed', percentage: 5, readId: 'r1', reason: 'offline', message: 'x' } });
    expect(screen.getByRole('alert')).toHaveTextContent('Node is offline');
    await fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(h.onRetry).toHaveBeenCalledTimes(1);
  });

  it('shows Re-read cancelled and Retry', async () => {
    const h = setup({ rereadSession: { status: 'cancelled', percentage: 5, readId: 'r1' } });
    expect(screen.getByText('Re-read cancelled')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(h.onRetry).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['timeout', /did not respond/i],
    ['readError', /could not be read/i],
    ['cdiNotCached', /cdi.*not.*downloaded/i],
    ['notEligible', /cannot be re-read/i],
    ['busy', /another read/i],
    ['noLayout', /open a layout/i],
  ])('maps the %s failure reason to a user message', (reason, pattern) => {
    setup({ rereadSession: { status: 'failed', percentage: 0, readId: 'r1', reason, message: 'x' } });
    expect(screen.getByRole('alert')).toHaveTextContent(pattern as RegExp);
  });
});
