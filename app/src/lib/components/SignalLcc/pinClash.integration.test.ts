/**
 * Spec 022 S8b: a board with a pin clash (two owners on one pin) stays usable
 * in both editors. The Panel and ABS wiring steps show its pin map, the
 * clashing pin names every claimant, and boards use their display names.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import type { PanelWiringFacts } from '$lib/api/panels';
import type { SignalOutputHost } from '$lib/api/signaling';
import type { DiscoveredNode } from '$lib/api/tauri';
import { nodeInfoStore } from '$lib/stores/nodeInfo';
import { BOARD_NODE, wiringFacts } from '$lib/components/Panel/panelEditorTestSupport';
import { fakeView, spyActions } from '$lib/components/BlockSignals/editorTestSupport';
import WiringStep from '$lib/components/BlockSignals/WiringStep.svelte';

const panelWiringFactsMock = vi.fn<(nodeKeys?: string[], release?: unknown[]) => Promise<PanelWiringFacts>>();
vi.mock('$lib/api/panels', () => ({ panelWiringFacts: panelWiringFactsMock }));
vi.mock('$lib/orchestration/facilityOrchestrator', () => ({
  createPanelFacility: vi.fn(),
  syncDraftsForComposition: vi.fn(async () => undefined),
  runFacilityCheck: vi.fn(async () => ({ issues: [], edits: [] })),
}));

const { default: PanelEditor } = await import('$lib/components/Panel/PanelEditor.svelte');
const { panelEditorStore } = await import('$lib/stores/panelEditor.svelte');
const { panelEditorActions } = await import('$lib/orchestration/panelEditorOrchestrator');

const ABS_NODE = '020157100997';
const snipNode = (userName: string): DiscoveredNode =>
  ({ snip_data: { user_name: userName, model: 'Signal-LCC', manufacturer: 'RR-CirKits, Inc.' } }) as unknown as DiscoveredNode;

beforeEach(() => {
  nodeInfoStore.set(new Map([[BOARD_NODE, snipNode('Eagle Creek Fascia')], [ABS_NODE, snipNode('Yard Signals')]]));
  panelEditorStore.reset();
  panelWiringFactsMock.mockReset();
});

describe('Panel wiring step with a pin clash', () => {
  it('shows the board by its display name with its pin map, and pin 8 names both claimants', async () => {
    const facts = wiringFacts({
      8: { kind: 'mast', mast: 1, facility: { facilityId: 'abs-1', name: 'East Siding' } },
    });
    facts.boards[0].pins[7].claimants.push({ kind: 'directLamp', row: 8, facility: { facilityId: 'pnl-1', name: 'B4 panel' } });
    panelWiringFactsMock.mockResolvedValue(facts);
    panelEditorActions.startPanelEditor('B4');
    panelEditorActions.addBlock({ blockId: 'block:a', name: 'Main 1' });
    render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: [{ blockId: 'block:a', name: 'Main 1' }] } });
    await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
    await waitFor(() => expect(panelEditorStore.factsLoaded).toBe(true));
    await fireEvent.click(screen.getByRole('option', { name: /Main 1/ }));

    expect(screen.getByRole('group', { name: 'Pins on Eagle Creek Fascia' })).toBeInTheDocument();
    const pin8 = screen.getByRole('button', { name: /^#8 H2-L/ });
    expect(pin8).toHaveAccessibleName('#8 H2-L: Used by East Siding and B4 panel');
    expect(pin8).toBeDisabled();
  });
});

describe('ABS wiring step with a pin clash', () => {
  const HOST: SignalOutputHost = {
    nodeKey: ABS_NODE,
    nodeName: 'Signal-LCC · 02.01.57.10.09.97',
    style: {
      styleId: 'two-driver-rg-signal',
      bindingKind: 'signalLccRgOutputs',
      appearances: { stop: ['red'], approach: ['red', 'green'], clear: ['green'] },
    },
    evidence: 'complete',
    outputs: [
      { ordinal: 7, label: '#7 H2-G', owner: null },
      {
        ordinal: 8, label: '#8 H2-L', owner: 'Mast 1',
        claimants: [
          { kind: 'mast', mast: 1, facility: { facilityId: 'abs-1', name: 'East Siding' } },
          { kind: 'directLamp', row: 8, facility: { facilityId: 'pnl-1', name: 'B4 panel' } },
        ],
      },
    ],
  };

  it('shows the pin map, an in-use attention item for pin 8, and no offline text', () => {
    render(WiringStep, {
      props: {
        view: fakeView({
          step: 'wiring',
          outputHosts: [HOST],
          wiringFor: () => ({ nodeKey: ABS_NODE, redOutput: 7, greenOutput: null }),
          wiringAttentionFor: () => [{
            kind: 'issue',
            issue: {
              code: 'outputInUse', signalId: 'sig-1', nodeKey: ABS_NODE, detail: 'x',
              bindingIssue: { kind: 'signalOutputConflict', signalId: 'sig-1', nodeKey: ABS_NODE, output: 8, owner: 'Mast 1' },
            },
          }],
        }),
        actions: spyActions(),
      },
    });
    expect(screen.getByRole('group', { name: 'Pins on Yard Signals' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '#8 H2-L: Used by East Siding and B4 panel' })).toBeDisabled();
    expect(within(screen.getByRole('region', { name: 'Lamps' })).getByRole('alert')).toHaveTextContent(
      '#8 H2-L is used by East Siding and B4 panel.',
    );
    expect(screen.queryByText(/online/i)).not.toBeInTheDocument();
  });
});
