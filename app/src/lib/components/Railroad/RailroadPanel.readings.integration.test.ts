/**
 * Spec 025 / S1 (ADR-0021): a published snapshot fills the Channels panel and the Panel card, and
 * they stay filled across a layout reset. Real stores and orchestrators; IPC mocked only.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { screen, waitFor, within } from '@testing-library/svelte';
import { channelsStore } from '$lib/stores/channels.svelte';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { behaviorTemplatesStore } from '$lib/stores/behaviorTemplates.svelte';
import { nodeRoster } from '$lib/stores/nodeRoster.svelte';
import { layoutLifecycleOrchestrator } from '$lib/orchestration/layoutLifecycleOrchestrator';
import { startReadingsListening } from '$lib/orchestration/readingsOrchestrator';
import type { ReadingsSnapshot } from '$lib/api/readings';
import { wiringFacts } from '../Panel/panelEditorTestSupport';
import {
  blocks, lampBoardEntry, mockIpc, panelIpc, renderRailroadPanel, seedSavedPanel,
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
  expect(within(rowState('River bridge')).getByText('No config')).toBeInTheDocument();
  expect(within(rowState('Mill curve')).getByText('Unknown')).toBeInTheDocument();
  const tile = within(screen.getByTestId('panel-card')).getByTestId('panel-tile');
  expect(within(tile).getByLabelText('Block occupied')).toHaveClass('occupied');
}

describe('Readings on the Railroad panel', () => {
  beforeEach(() => {
    channelsStore.reset();
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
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
    await waitFor(expectFilled);
    teardown();
  });
});
