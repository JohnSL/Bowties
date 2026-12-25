import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { NodeRereadSession } from '$lib/stores/nodeReread.svelte';
import NodeOverview from './NodeOverview.svelte';
import { nodeTreeStore } from '$lib/stores/nodeTree.svelte';
import { configFocusStore } from '$lib/stores/configFocus.svelte';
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
    const handlers = { onReread: vi.fn(), onCancel: vi.fn() };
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
    expect(screen.getByText('No changes')).toBeInTheDocument();
    expect(screen.queryByText(/values/)).not.toBeInTheDocument();
  });

  it('summarizes a read with changes', () => {
    setup({ rereadSession: { status: 'succeeded', percentage: 100, readId: 'r1', result: { kind: 'changed', count: 2, valuesRead: 12, changes: [] } } });
    expect(screen.getByText('2 changed on the node')).toBeInTheDocument();
  });

  function changedSession(changes: unknown[], count = changes.length) {
    return {
      status: 'succeeded', percentage: 100, readId: 'r1',
      result: { kind: 'changed', count, valuesRead: 12, changes },
    };
  }

  function seedTree() {
    nodeTreeStore.setTree(NODE_KEY, {
      nodeId: NODE_KEY, identity: null, connectorProfile: null,
      segments: [{
        name: 'Port I/O', description: null, origin: 0, space: 253,
        children: Array.from({ length: 12 }, (_, i) => ({
          kind: 'leaf', name: `Mode ${i}`, description: null, elementType: 'int', address: i,
          size: 1, space: 253, path: ['seg:0', `elem:${i}`], value: null, eventRole: null,
          constraints: { min: null, max: null, defaultValue: null, mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'Steady' }] },
        })),
      }],
    } as any);
  }

  const change = (i: number, extra: Record<string, unknown> = {}) => ({
    path: `seg:0/elem:${i}`, elementPath: ['Port I/O', `Mode ${i}`], oldValue: '0', newValue: '1',
    treePath: ['seg:0', `elem:${i}`], ...extra,
  });

  it('lists changes as a Field / Was / Now table with option labels and a field link', async () => {
    seedTree();
    configFocusStore.clearFocus();
    setup({ rereadSession: changedSession([change(3)]) });

    expect(screen.queryByText(/Read 12 values/)).not.toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: 'Field' })).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: 'Was' })).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: 'Now' })).toBeInTheDocument();
    const cells = within(screen.getAllByRole('row')[1]).getAllByRole('cell');
    expect(cells[1]).toHaveTextContent('Off');
    expect(cells[2]).toHaveTextContent('Steady');
    await fireEvent.click(screen.getByRole('button', { name: 'Go to Port I/O.Mode 3 in configuration' }));
    expect(configFocusStore.leafFocusRequest).toEqual({ nodeId: NODE_KEY, elementPath: ['seg:0', 'elem:3'] });
  });

  it('falls back to the last path segment and raw values, without a link, when the field is gone', () => {
    nodeTreeStore.reset();
    setup({ rereadSession: changedSession([{ path: 'seg:0/elem:4', elementPath: ['Gone'], oldValue: '1', newValue: null, treePath: [] }]) });

    const cells = within(screen.getAllByRole('row')[1]).getAllByRole('cell');
    expect(cells[0]).toHaveTextContent('Gone');
    expect(cells[1]).toHaveTextContent('1');
    expect(cells[2]).toHaveTextContent('—');
    expect(screen.queryByRole('button', { name: /go to/i })).not.toBeInTheDocument();
  });

  it('shows empty text as (empty) and a missing value as a dash', () => {
    nodeTreeStore.reset();
    setup({ rereadSession: changedSession([{ path: 'User Info/User Description', elementPath: ['User Description'], oldValue: '', newValue: null, treePath: [] }]) });

    const cells = within(screen.getAllByRole('row')[1]).getAllByRole('cell');
    expect(cells[1]).toHaveTextContent('(empty)');
    expect(cells[2]).toHaveTextContent('—');
  });

  it('shows the first 10 changes, then Show all N expands the rest', async () => {
    seedTree();
    setup({ rereadSession: changedSession(Array.from({ length: 12 }, (_, i) => change(i))) });

    expect(screen.getAllByRole('row')).toHaveLength(11); // header + 10
    await fireEvent.click(screen.getByRole('button', { name: 'Show all 12' }));
    expect(screen.getAllByRole('row')).toHaveLength(13);
    expect(screen.queryByRole('button', { name: /show all/i })).not.toBeInTheDocument();
  });

  it('shows the failure reason without a Retry button', async () => {
    setup({ rereadSession: { status: 'failed', percentage: 5, readId: 'r1', reason: 'offline', message: 'x' } });
    expect(screen.getByRole('alert')).toHaveTextContent('Node is offline');
    expect(screen.queryByRole('button', { name: 'Retry' })).not.toBeInTheDocument();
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

describe('NodeOverview channel mismatches (Spec 022 / S6)', () => {
  const OWNER = { kind: 'channel', channelId: 'ch-1', name: 'Yard Lamp', style: 'output' } as const;
  const MISMATCH = {
    nodeKey: NODE_KEY, path: 'seg:0/elem:3', space: 253, offset: '0x00000010',
    elementPath: ['seg:0', 'elem:3'], kind: 'valueBreaksRule' as const, effectiveValue: '9',
    rule: { kind: 'fixed' as const, value: '5' }, owner: OWNER, restoreValue: '5',
    resolutions: ['restore' as const], explanations: ['Output lines must stay at 5'],
  };
  const MANAGED = { owners: [{ owner: OWNER, fields: [{ path: 'seg:0/elem:3', label: 'Port I/O.Delay' }] }] };

  beforeEach(() => {
    nodeInfoStore.set(new Map());
    layoutNodeSnapshotsStore.clear();
    nodeTreeStore.reset?.();
    seedNode(liveNode());
  });

  it('lists each mismatch with its field, the node value, the expected value and the explanation', () => {
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [MISMATCH], managedFields: MANAGED });

    const section = within(screen.getByRole('region', { name: 'Doesn\'t match the board' }));
    expect(section.getByText('Port I/O.Delay')).toBeInTheDocument();
    expect(section.getByText('9')).toBeInTheDocument();
    expect(section.getByText('5')).toBeInTheDocument();
    expect(section.getByText('Output lines must stay at 5')).toBeInTheDocument();
    expect(section.getByText('Yard Lamp')).toBeInTheDocument();
  });

  it('Restore emits the mismatch to onRestore', async () => {
    const onRestore = vi.fn();
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [MISMATCH], managedFields: MANAGED, onRestore });
    await fireEvent.click(screen.getByRole('button', { name: 'Restore' }));
    expect(onRestore).toHaveBeenCalledWith(MISMATCH);
  });

  it('disables Restore with a tooltip while a re-read runs', async () => {
    const onRestore = vi.fn();
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [MISMATCH], managedFields: MANAGED, onRestore, anyReading: true });
    const button = screen.getByRole('button', { name: 'Restore' });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute('title', 'Configuration re-read in progress');
    await fireEvent.click(button);
    expect(onRestore).not.toHaveBeenCalled();
  });

  it('shows only the change-the-setup hint, with no Restore, when the mismatch cannot be restored', () => {
    const noRestore = { ...MISMATCH, restoreValue: null, resolutions: ['changeSetup' as const, 'leave' as const] };
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [noRestore], managedFields: MANAGED });
    expect(screen.queryByRole('button', { name: 'Restore' })).not.toBeInTheDocument();
    expect(screen.getByText('To change the setup, select a different daughterboard for this connector.')).toBeInTheDocument();
  });

  it('shows no daughterboard hint for a facility-owned mismatch that offers change-the-setup', () => {
    const facility = {
      ...MISMATCH,
      owner: { kind: 'facility' as const, facilityId: 'f1', name: 'Signal Mast' },
      restoreValue: null,
      resolutions: ['changeSetup' as const, 'leave' as const],
    };
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [facility], managedFields: MANAGED });
    expect(screen.queryByText(/select a different daughterboard/)).not.toBeInTheDocument();
  });

  it('offers an Edit facility action for a facility-owned mismatch that emits the facility id', async () => {
    const facility = {
      ...MISMATCH,
      owner: { kind: 'facility' as const, facilityId: 'f1', name: 'Signal Mast' },
      resolutions: ['restore' as const, 'changeSetup' as const, 'leave' as const],
    };
    const onEditFacility = vi.fn();
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [facility], managedFields: MANAGED, onEditFacility });
    expect(screen.queryByRole('button', { name: /accept/i })).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Edit facility' }));
    expect(onEditFacility).toHaveBeenCalledWith('f1');
  });

  it('offers no Edit facility action for a channel mismatch', () => {
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [MISMATCH], managedFields: MANAGED });
    expect(screen.queryByRole('button', { name: 'Edit facility' })).not.toBeInTheDocument();
  });

  it('lists each facility Bowties cannot check, with the reason detail', () => {
    const unchecked = [
      { facilityId: 'p1', name: 'Yard Panel', nodeKeys: [NODE_KEY], reason: 'occupancyEventsMissing' as const, detail: 'a block has no occupancy event' },
      { facilityId: 'p2', name: 'Main Signals', nodeKeys: [NODE_KEY], reason: 'signalWiringMissing' as const, detail: 'a signal has no wiring' },
    ];
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [], managedFields: { owners: [] }, unchecked });
    expect(screen.getByText("Bowties can't check Yard Panel: a block has no occupancy event")).toBeInTheDocument();
    expect(screen.getByText("Bowties can't check Main Signals: a signal has no wiring")).toBeInTheDocument();
  });

  it('shows no can\'t-check notice when every facility can be checked', () => {
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [], managedFields: { owners: [] }, unchecked: [] });
    expect(screen.queryByText(/can't check/)).not.toBeInTheDocument();
  });

  it('names a facility owner under Managed by Bowties with its kind', () => {
    const managed = { owners: [{ owner: { kind: 'facility' as const, facilityId: 'f1', name: 'Yard Panel' }, fields: [{ path: 'seg:0/elem:3', label: 'Lamp On' }] }] };
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [], managedFields: managed });
    const region = within(screen.getByRole('region', { name: 'Managed by Bowties' }));
    expect(region.getByText('Yard Panel')).toBeInTheDocument();
    expect(region.getByText('Facility')).toBeInTheDocument();
  });

  it('shows no mismatch section when there are none', () => {
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [], managedFields: { owners: [] } });
    expect(screen.queryByRole('region', { name: 'Doesn\'t match the board' })).not.toBeInTheDocument();
  });

  it('lists the owners that manage fields on the node with their field count', () => {
    render(NodeOverview, { nodeId: NODE_KEY, mismatches: [], managedFields: MANAGED });
    expect(screen.getByRole('heading', { name: 'Managed by Bowties' })).toBeInTheDocument();
    expect(screen.getByText('Yard Lamp')).toBeInTheDocument();
    expect(screen.getByText('Channel')).toBeInTheDocument();
    expect(screen.getByText('1 field')).toBeInTheDocument();
  });

  it('says nothing is managed once loaded and empty, and shows nothing while loading', () => {
    const { unmount } = render(NodeOverview, { nodeId: NODE_KEY, managedFields: { owners: [] } });
    expect(screen.getByText('Nothing on this node is managed by Bowties')).toBeInTheDocument();
    unmount();
    render(NodeOverview, { nodeId: NODE_KEY });
    expect(screen.queryByRole('heading', { name: 'Managed by Bowties' })).not.toBeInTheDocument();
  });
});
