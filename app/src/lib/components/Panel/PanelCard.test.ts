/** Panel card on the Railroad tab (Spec 021 / S1, S2): head, sub line, lamp tiles with live state, honest status. */
import { describe, it, expect, beforeEach, vi } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import type { Facility } from '$lib/api/facilities';
import type { InformationChannel } from '$lib/api/channels';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { channelsStore } from '$lib/stores/channels.svelte';
import { readingsStore } from '$lib/stores/readings.svelte';
import { layoutStore } from '$lib/stores/layout.svelte';
import { pendingChangesStore } from '$lib/stores/pendingChanges.svelte';
import { nodeRoster, type NodeRosterEntry } from '$lib/stores/nodeRoster.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import type { MismatchDto, PinClashDto } from '$lib/api/reread';
import PanelCard from './PanelCard.svelte';

/** Stubs the node roster the way the Lamp-row tests do; the getter is read-only on the store. */
const rosterSpy = () => vi.spyOn(nodeRoster, 'allEntries' as unknown as never, 'get') as unknown as { mockReturnValue(entries: unknown[]): void };

const BOARD = '05010101FF10';

const block = (id: string, name: string): InformationChannel => ({
  id, name, role: 'block-occupancy', style: 'bod-block-detector-input', ownership: 'hardware-owned',
  binding: { kind: 'connectorInput', nodeKey: 'N1', connector: 'connector-a', input: 1 },
});
const lamp = (id: string, row: number): InformationChannel => ({
  id, name: `Lamp ${row}`, role: 'lamp-indicator', style: 'single-led-direct-lamp', ownership: 'user-owned',
  binding: { kind: 'lampRow', nodeKey: BOARD, rowOrdinal: row },
});

/** A Signal LCC whose Lamp rows 1 and 2 have Lamp Selection 9 and 3. */
function boardEntry(): NodeRosterEntry {
  const row = (n: number, pin: number) => ({
    kind: 'group', name: 'Lamp', description: null, instance: n, instanceLabel: `Lamp ${n}`, replicationOf: 'Lamp',
    replicationCount: 2, path: ['seg:0', 'elem:0', `elem:0#${n}`], displayName: null,
    children: [{
      kind: 'leaf', name: 'Lamp Selection', description: null, elementType: 'int', address: 10 + n, size: 1, space: 253,
      path: ['seg:0', 'elem:0', `elem:0#${n}`, 'elem:0'], value: { type: 'int', value: pin }, eventRole: null,
      constraints: { mapEntries: [{ value: 3, label: '#3 H1-R' }, { value: 9, label: '#9 H3-G' }] },
    }],
  });
  return {
    nodeKey: BOARD, kind: 'live',
    info: { snip_data: { manufacturer: 'RR-CirKits', model: 'Signal-LCC', user_name: 'Tower Signals', user_description: '' } },
    tree: {
      nodeId: '05.01.01.01.FF.10', identity: null,
      segments: [{
        name: 'Direct Lamp Control', description: null, origin: 0, space: 253,
        children: [{
          kind: 'group', name: 'Lamp', description: null, instance: 0, instanceLabel: 'Lamp', replicationOf: 'Lamp',
          replicationCount: 2, path: ['seg:0', 'elem:0'], displayName: null, children: [row(1, 9), row(2, 3)],
        }],
      }],
    },
    readStatus: 'read',
  } as unknown as NodeRosterEntry;
}

function panel(entries: Array<{ entryId: string; blockId: string; lampChannelId?: string }>): Facility {
  return { facilityId: 'p-1', templateId: 'panel', name: 'Eagle Creek fascia', slotBindings: { lamps: [] }, panel: { litWhen: 'occupied', entries } };
}

function show(facility: Facility, handlers: { onEdit?: (id: string) => void; onRemove?: (id: string) => void } = {}) {
  facilitiesStore.hydrateBaseline([facility]);
  render(PanelCard, { props: { facility, ...handlers } });
}

function seedWired() {
  channelsStore.hydrateBaseline([block('b1', 'Cedar Hill'), block('b2', 'Mill curve'), lamp('l1', 1), lamp('l2', 2)]);
}

beforeEach(() => {
  facilitiesStore.reset();
  channelsStore.reset();
  readingsStore.reset();
  pendingChangesStore.clear();
  mismatchesStore.reset();
  layoutStore.setConnected(true);
  rosterSpy().mockReturnValue([boardEntry()]);
});

describe('PanelCard', () => {
  it('emits the facility id for Edit and for Remove', async () => {
    const onEdit = vi.fn();
    const onRemove = vi.fn();
    show(panel([]), { onEdit, onRemove });
    await fireEvent.click(screen.getByRole('button', { name: 'Edit facility' }));
    expect(onEdit).toHaveBeenCalledWith('p-1');
    expect(onRemove).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Remove facility' }));
    expect(onRemove).toHaveBeenCalledWith('p-1');
  });

  it('shows an empty panel as Empty with "No blocks yet." and no Edit hint', () => {
    show(panel([]));
    expect(screen.getByText('Eagle Creek fascia')).toBeTruthy();
    expect(screen.getByText('Panel')).toBeTruthy();
    expect(screen.getByText('Empty')).toBeTruthy();
    expect(screen.getByText('No blocks yet.')).toBeTruthy();
    expect(screen.queryByText(/Edit to add/)).toBeNull();
  });

  it('shows Incomplete with how many blocks need a lamp, and "needs a lamp" on the tile', () => {
    seedWired();
    show(panel([
      { entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' },
      { entryId: 'e2', blockId: 'b2' },
    ]));
    expect(screen.getByText('Incomplete · 1 needs a lamp')).toBeTruthy();
    expect(screen.getByText('2 blocks · lamps on Tower Signals')).toBeTruthy();
    const tiles = screen.getAllByTestId('panel-tile');
    expect(within(tiles[1]).getByText(/^needs a lamp/)).toBeTruthy();
    expect(within(tiles[1]).getByLabelText('Unknown')).toBeTruthy();
  });

  it('lists tiles in panel order with the pin label from Lamp Selection and the block reading, then Edit and Remove', () => {
    seedWired();
    show(panel([
      { entryId: 'e2', blockId: 'b2', lampChannelId: 'l2' },
      { entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' },
    ]));
    expect(screen.getByText('Wired')).toBeTruthy();
    expect(screen.getByText('2 blocks · lamps on Tower Signals')).toBeTruthy();
    const tiles = screen.getAllByTestId('panel-tile');
    expect(tiles).toHaveLength(2);
    expect(tiles[0]).toHaveTextContent('Mill curve');
    expect(tiles[0]).toHaveTextContent('#3 H1-R · Unknown');
    expect(tiles[1]).toHaveTextContent('Cedar Hill');
    expect(tiles[1]).toHaveTextContent('#9 H3-G · Unknown');
    expect(screen.getAllByRole('button').map((b) => b.textContent?.trim())).toEqual(['Edit', 'Remove']);
  });

  it('colours the tile dot from the block occupancy, the same indicator as the Channels panel, with no second dot', () => {
    seedWired();
    readingsStore.apply({ sequence: 1, readings: [
      { channelId: 'l1', state: 'lit', appearanceCurrent: true },
      { channelId: 'b1', state: 'occupied', appearanceCurrent: true },
    ] });
    show(panel([{ entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' }]));
    const tile = screen.getByTestId('panel-tile');
    expect(tile).toHaveTextContent('#9 H3-G · occupied');
    const dots = within(tile).getAllByTestId('occupancy-indicator');
    expect(dots).toHaveLength(1);
    expect(dots[0]).toHaveAttribute('aria-label', 'Block occupied');
    expect(dots[0]).toHaveClass('occupied');
  });

  it('shows the block reading as unknown until it has a reading', () => {
    seedWired();
    show(panel([{ entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' }]));
    expect(within(screen.getByTestId('panel-tile')).getByLabelText('Unknown')).toHaveClass('unknown');
  });

  it.each([
    [true, 'Board offline'],
    [false, 'Not connected'],
  ])('names why the block has no reading on the tile text and its dot (connected: %s)', (connected, wording) => {
    seedWired();
    layoutStore.setConnected(connected);
    readingsStore.apply({ sequence: 1, readings: [{ channelId: 'b1', reason: 'boardOffline', appearanceCurrent: true }] });
    show(panel([{ entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' }]));
    const tile = screen.getByTestId('panel-tile');
    expect(tile).toHaveTextContent(`#9 H3-G · ${wording}`);
    const dot = within(tile).getByRole('img', { name: wording });
    expect(dot).toHaveAttribute('title', wording);
    expect(dot).toHaveClass('unavailable');
  });

  it('labels a block that is no longer detected and counts the panel Incomplete', () => {
    channelsStore.hydrateBaseline([lamp('l1', 1)]);
    show(panel([{ entryId: 'e1', blockId: 'gone', lampChannelId: 'l1' }]));
    expect(screen.getByText('Incomplete')).toBeTruthy();
    expect(screen.getByTestId('panel-tile')).toHaveTextContent('Block no longer detected');
  });

  it('says a lamp row with no Lamp Selection needs a pin and counts the panel Incomplete', () => {
    seedWired();
    const entry = boardEntry();
    const lampRows = (entry.tree as unknown as { segments: Array<{ children: Array<{ children: Array<{ children: Array<{ value: unknown }> }> }> }> }).segments[0].children[0].children;
    lampRows[0].children[0].value = { type: 'int', value: 0 };
    rosterSpy().mockReturnValue([entry]);
    show(panel([{ entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' }]));
    expect(screen.getByText('Incomplete')).toBeTruthy();
    expect(screen.getByTestId('panel-tile')).toHaveTextContent('needs a pin');
  });

  it('labels a lamp whose board is missing and counts the panel Incomplete', () => {
    seedWired();
    rosterSpy().mockReturnValue([]);
    show(panel([{ entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' }]));
    expect(screen.getByText('Incomplete')).toBeTruthy();
    expect(screen.getByTestId('panel-tile')).toHaveTextContent('Board missing');
  });

  it('shows Waiting and each board with unwritten changes, never Wired', () => {
    seedWired();
    const row = (changeId: string, nodeId: string, status: 'failed' | 'pending', error?: string) => ({
      changeId, kind: 'config' as const, nodeId, space: 253, offset: `0x${changeId}`,
      baselineValue: '0', plannedValue: '1', status, ...(error ? { error } : {}),
      origin: { facilityId: 'p-1' },
    });
    pendingChangesStore.setRows([row('1', '05.01.01.01.FF.10', 'failed', 'Timed out'), row('2', '05.01.01.01.FF.10', 'pending')]);
    show(panel([{ entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' }]));
    expect(screen.queryByText('Wired')).toBeNull();
    expect(screen.getByText('Waiting')).toBeTruthy();
    expect(screen.getByText(/1 change waiting on Tower Signals: Timed out/)).toBeTruthy();
    expect(screen.getByText(/1 change not yet written to Tower Signals/)).toBeTruthy();
  });
});

describe('PanelCard board check (Spec 022 / S8)', () => {
  const mismatchOf = (path: string, explanation: string): MismatchDto => ({
    nodeKey: BOARD, path, space: 253, offset: '0x00000010', elementPath: ['seg:0', 'elem:0'],
    kind: 'valueBreaksRule', effectiveValue: '9', rule: { kind: 'fixed', value: '3' },
    owner: { kind: 'facility', facilityId: 'p-1', name: 'Eagle Creek fascia' },
    restoreValue: '3', resolutions: ['restore', 'changeSetup', 'leave'], explanations: [explanation],
  });

  it('warns about each differing field in the card wording, leaving the status alone', () => {
    seedWired();
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [
      mismatchOf('seg:0/elem:0', 'Lamp 1 needs pin 3'), mismatchOf('seg:0/elem:1', 'Lamp 2 needs pin 9'),
    ] }, 1);
    show(panel([{ entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' }]));
    expect(screen.getByTestId('attention-summary')).toHaveTextContent('2 need attention · Open Edit to review');
    expect(screen.queryByText(/^On the board, /)).toBeNull();
    expect(screen.getByText('Wired · 2 to fix')).toBeTruthy();
  });

  const clashOf = (entryId: string, claimant: PinClashDto['claimant']): PinClashDto => ({
    facilityId: 'p-1', entryId, nodeKey: BOARD, pin: 9, claimant,
  });

  it.each([
    [{ kind: 'mast', mast: 2 } as const, 'Pin #9 H3-G is also used by Outside Bowties · Mast 2'],
    [{ kind: 'mast', mast: 1, facility: { facilityId: 'f-9', name: 'Yard throat' } } as const, 'Pin #9 H3-G is also used by Yard throat'],
    [{ kind: 'directLamp', row: 2, facility: { facilityId: 'p-1', name: 'Eagle Creek fascia' } } as const, 'Pin #9 H3-G is also used by Eagle Creek fascia'],
    [{ kind: 'directLamp', row: 5, description: 'Yard lamp' } as const, 'Pin #9 H3-G is also used by Outside Bowties · “Yard lamp”'],
  ])('warns on the clashing lamp tile for claimant %j, without counting it as a mismatch or changing the status', (claimant, text) => {
    seedWired();
    mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [clashOf('e1', claimant)] }, 1);
    show(panel([
      { entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' },
      { entryId: 'e2', blockId: 'b2', lampChannelId: 'l2' },
    ]));
    const tiles = screen.getAllByTestId('panel-tile');
    const mark = within(tiles[0]).getByTestId('attention-mark');
    expect(mark.closest('[title]')).toHaveAttribute('title', text);
    // The mark follows the block name on its line, not on a line of its own (S8e F15).
    expect(mark.closest('.t-name')).not.toBeNull();
    expect(within(tiles[1]).queryByTestId('attention-mark')).toBeNull();
    expect(screen.getByTestId('attention-summary')).toHaveTextContent('1 needs attention · Open Edit to review');
    expect(screen.queryByText(/On the board/)).toBeNull();
    expect(screen.getByText('Wired · 1 to fix')).toBeTruthy();
  });

  it('shows only the new pin from the effective tree when it drifted and nothing clashes', () => {
    seedWired();
    const entry = boardEntry();
    // The board now has Lamp Selection 3 on row 1 (was 9 when the lamp was wired).
    const tree = entry.tree as unknown as { segments: { children: { children: { children: { value: { value: number } }[] }[] }[] }[] };
    tree.segments[0].children[0].children[0].children[0].value.value = 3;
    rosterSpy().mockReturnValue([entry]);
    show(panel([{ entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' }]));
    const tile = screen.getByTestId('panel-tile');
    expect(tile).toHaveTextContent('#3 H1-R');
    expect(tile).not.toHaveTextContent('#9 H3-G');
    expect(screen.queryByText(/is also used by/)).toBeNull();
  });

  it("says why the panel could not be checked and leaves the status alone", () => {
    seedWired();
    mismatchesStore.replace({ mismatches: [], pinClashes: [], unchecked: [
      { facilityId: 'p-1', name: 'Eagle Creek fascia', nodeKeys: [BOARD], reason: 'nodeTreeMissing', detail: 'Tower Signals has not been read yet' },
    ] }, 1);
    show(panel([{ entryId: 'e1', blockId: 'b1', lampChannelId: 'l1' }]));
    expect(screen.getByTestId('attention-summary')).toHaveTextContent('1 needs attention · Open Edit to review');
    expect(screen.queryByText(/Can't check/)).toBeNull();
    expect(screen.getByText('Wired · 1 to fix')).toBeTruthy();
  });
});
