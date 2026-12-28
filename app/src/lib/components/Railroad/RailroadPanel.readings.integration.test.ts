/**
 * Spec 025 / S1 (ADR-0021): a published snapshot fills the Channels panel and the Panel card, and
 * they stay filled across a layout reset. Real stores and orchestrators; IPC mocked only.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { fireEvent, screen, waitFor, within } from '@testing-library/svelte';
import { channelsStore } from '$lib/stores/channels.svelte';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { behaviorTemplatesStore } from '$lib/stores/behaviorTemplates.svelte';
import { nodeRoster } from '$lib/stores/nodeRoster.svelte';
import { layoutStore } from '$lib/stores/layout.svelte';
import { readingsStore } from '$lib/stores/readings.svelte';
import { layoutLifecycleOrchestrator } from '$lib/orchestration/layoutLifecycleOrchestrator';
import { startReadingsListening } from '$lib/orchestration/readingsOrchestrator';
import type { ReadingsSnapshot } from '$lib/api/readings';
import { wiringFacts } from '../Panel/panelEditorTestSupport';
import {
  blocks, lampBoardEntry, mockIpc, panelIpc, publishReadings, publishReasons, renderRailroadPanel,
  SAVED_AGAINST_CHANNEL_ID, SAVED_SIGNAL_CHANNEL_ID, seedSavedBlockSignals, seedSavedPanel,
} from './railroadPanelTestSupport';

const { invoke, listen } = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen, emit: vi.fn() }));

const BOARD = '050101010201';
const rosterSpy = () => vi.spyOn(nodeRoster, 'allEntries' as unknown as never, 'get') as unknown as { mockReturnValue(entries: unknown[]): void };

const empty: ReadingsSnapshot = { sequence: 1, readings: [] };
const heard: ReadingsSnapshot = {
  sequence: 2,
  readings: [
    { channelId: 'block:cedar', state: 'occupied', appearanceCurrent: true },
    { channelId: 'block:river', reason: 'configNotRead', appearanceCurrent: true },
    { channelId: 'lamp:p-1:1', state: 'lit', appearanceCurrent: true },
  ],
};

function loadLayout() {
  channelsStore.hydrateBaseline(blocks);
  facilitiesStore.hydrateBaseline([seedSavedPanel({
    facilityId: 'p-1', name: 'Eagle Creek fascia', nodeKey: BOARD, entries: [{ blockId: 'block:cedar', row: 1 }],
  })]);
}

/** State cell of the Channels panel row for `name`. */
const rowState = (name: string) =>
  within(screen.getByRole('table')).getByText(name).closest('tr')!;

function expectFilled() {
  expect(within(rowState('Cedar Hill')).getByText('Occupied')).toBeInTheDocument();
  expect(within(rowState('Lamp 1')).getByText('Lit')).toBeInTheDocument();
  expect(within(rowState('River bridge')).getByText('Configuration not read')).toBeInTheDocument();
  expect(within(rowState('Mill curve')).getByText('Unknown')).toBeInTheDocument();
  const tile = within(screen.getByTestId('panel-card')).getByTestId('panel-tile');
  expect(within(tile).getByLabelText('Block occupied')).toHaveClass('occupied');
}

describe('Readings on the Railroad panel', () => {
  beforeEach(() => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
    readingsStore.reset();
    layoutStore.setConnected(true);
    rosterSpy().mockReturnValue([lampBoardEntry(BOARD, { 1: 9 })]);
  });

  it('shows a published snapshot and stays filled across a layout reset', async () => {
    let publish!: (snapshot: ReadingsSnapshot) => void;
    listen.mockImplementation(async (_event: string, handler: (e: { payload: ReadingsSnapshot }) => void) => {
      publish = (payload) => handler({ payload });
      return () => {};
    });
    let current = empty;
    loadLayout();
    mockIpc(invoke, { ...panelIpc(wiringFacts()), get_readings: () => current });
    const teardown = await startReadingsListening();
    await renderRailroadPanel();
    await screen.findByTestId('panel-card');

    current = heard;
    publish(heard);
    await waitFor(expectFilled);

    await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });
    loadLayout();
    layoutStore.setConnected(true);
    await waitFor(expectFilled);
    teardown();
  });

  it.each([
    ['boardNotFound', 'Board not found'],
    ['boardOffline', 'Board offline'],
    ['configNotRead', 'Configuration not read'],
    ['eventsNotConfigured', 'Events not configured'],
    ['changesNotWritten', 'Changes not yet written'],
    ['noAnswer', 'No answer'],
    ['boardDoesNotKnow', "Board doesn't know"],
  ] as const)('shows %s on the Channels row as text and on its dot, and Not connected without a connection', async (reason, wording) => {
    loadLayout();
    mockIpc(invoke, panelIpc(wiringFacts()));
    readingsStore.apply({ sequence: 1, readings: [{ channelId: 'block:cedar', reason, appearanceCurrent: true }] });
    await renderRailroadPanel();

    const expectShown = (text: string) => {
      const row = within(rowState('Cedar Hill'));
      expect(row.getByText(text)).toBeInTheDocument();
      const dot = row.getByRole('img', { name: text });
      expect(dot).toHaveAttribute('title', text);
      expect(dot).toHaveClass('unavailable');
    };
    expectShown(wording);

    layoutStore.setConnected(false);
    await waitFor(() => expectShown('Not connected'));
    expect(within(rowState('Mill curve')).getByText('Not connected')).toBeInTheDocument();
  });

  it('names the aspect or reason on each signal row, without lamp or occupancy colors', async () => {
    seedSavedBlockSignals('searchlightTwoLed', 'bothDirections');
    mockIpc(invoke);
    await renderRailroadPanel();

    const expectRow = (name: string, text: string, dotClass: string) => {
      const row = within(rowState(name));
      expect(row.getByText(text)).toBeInTheDocument();
      const dot = row.getByRole('img', { name: text });
      expect(dot).toHaveClass(dotClass);
      for (const other of ['occupied', 'clear', 'lit', 'unlit']) expect(dot).not.toHaveClass(other);
      expect(row.getByTitle(/aspect the Signal LCC has selected/)).toHaveAttribute(
        'title', expect.stringMatching(/does not show that lamps are lit or wired correctly/),
      );
    };

    publishReadings({ [SAVED_SIGNAL_CHANNEL_ID]: 'clear', [SAVED_AGAINST_CHANNEL_ID]: 'stop' });
    await waitFor(() => expectRow('Cedar Hill East', 'Clear', 'aspect'));
    expectRow('Cedar Hill West', 'Stop', 'aspect');

    publishReadings({ [SAVED_SIGNAL_CHANNEL_ID]: 'approach' });
    await waitFor(() => expectRow('Cedar Hill East', 'Approach', 'aspect'));

    publishReasons({ [SAVED_SIGNAL_CHANNEL_ID]: 'noAnswer' });
    await waitFor(() => expectRow('Cedar Hill East', 'No answer', 'unavailable'));

    layoutStore.setConnected(false);
    await waitFor(() => expectRow('Cedar Hill East', 'Not connected', 'unavailable'));
  });

  it('draws each signal on the Block Signals card with its lit lamps and aspect, not in the editor', async () => {
    seedSavedBlockSignals('searchlightTwoLed', 'bothDirections');
    mockIpc(invoke);
    await renderRailroadPanel();
    const card = () => within(screen.getByTestId('facility-card'));
    const [off, red, green] = ['#39414a', '#ef5350', '#54c985'];
    /** The card's signal `name`: its accessible description, its lens, and the words beside it. */
    const expectSignal = (name: string, spoken: string, lens: string, label: string) => {
      const mark = card().getByRole('img', { name: `${name}: ${spoken}` });
      expect(mark.querySelector('circle[data-lamp="lens"]')).toHaveAttribute('fill', lens);
      expect([...mark.querySelectorAll('text')].map((t) => t.textContent)).toEqual([name, label]);
      return mark;
    };

    publishReadings({ [SAVED_SIGNAL_CHANNEL_ID]: 'clear', [SAVED_AGAINST_CHANNEL_ID]: 'stop' });
    await waitFor(() => expectSignal('Cedar Hill East', 'Clear selected', green, 'Clear'));
    expectSignal('Cedar Hill West', 'Stop selected', red, 'Stop');
    expect(card().queryByRole('list')).not.toBeInTheDocument();
    expect(card().queryByText(/Cedar Hill East: /)).not.toBeInTheDocument();

    publishReasons({ [SAVED_SIGNAL_CHANNEL_ID]: 'boardOffline' });
    await waitFor(() => expectSignal('Cedar Hill East', 'Unknown. Board offline', off, 'Unknown'));
    expectSignal('Cedar Hill West', 'Unknown. No reading yet', off, 'Unknown');
    await fireEvent.focus(expectSignal('Cedar Hill East', 'Unknown. Board offline', off, 'Unknown'));
    expect(document.querySelector('.diagram-tooltip')).toHaveTextContent('Board offline');

    readingsStore.apply({
      sequence: 1_000_000,
      readings: [{ channelId: SAVED_SIGNAL_CHANNEL_ID, state: 'clear', appearanceCurrent: false }],
    });
    await waitFor(() => expectSignal('Cedar Hill East', 'Clear selected. Lamps not shown: changes not yet written', off, 'Clear'));

    layoutStore.setConnected(false);
    await waitFor(() => expectSignal('Cedar Hill East', 'Unknown. Not connected', off, 'Unknown'));

    await fireEvent.click(screen.getByRole('button', { name: 'Edit facility' }));
    const editor = await screen.findByRole('dialog');
    expect(within(editor).queryByRole('img', { name: /^Cedar Hill (East|West): / })).not.toBeInTheDocument();
    expect(editor.querySelector('.signal-head')).toBeNull();
  });
});
