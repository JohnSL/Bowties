/**
 * Spec 022 S8c: whatever a facility card warns about also shows in the facility's editor.
 * One warning list (mismatches, pin clashes) feeds the FacilityCard, the PanelCard and both
 * editors; the editors say what Done does with each board value, list what Done changes
 * back, and the Panel wiring step runs the same check Done runs. Real stores, IPC mocked.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import type { BlockSignalsPreviewRequest, ComposeBlockSignalsResponse } from '$lib/api/signaling';
import type { ComposePanelResponse, PanelWiringFacts } from '$lib/api/panels';
import type { DiscoveredNode } from '$lib/api/tauri';
import type { Facility } from '$lib/api/facilities';
import type { MismatchDto, PinClashDto } from '$lib/api/reread';
import { BOARD_NODE, wiringFacts } from '$lib/components/Panel/panelEditorTestSupport';
import { SIGNAL, previewWith } from '$lib/components/BlockSignals/editorTestSupport';

vi.mock('$lib/api/behaviorTemplates', () => ({ listBehaviorTemplates: async () => [] }));
vi.mock('$lib/api/facilities', () => ({ listFacilities: async () => [], composeFacilityRemoval: vi.fn() }));
vi.mock('$lib/api/channels', () => ({ listChannels: async () => [] }));
vi.mock('$lib/api/layout', () => ({
  syncLayoutDrafts: vi.fn(async () => undefined),
  clearLayoutDrafts: vi.fn(async () => undefined),
}));
const getFacilityEditSeedMock = vi.fn();
vi.mock('$lib/api/facilitySeed', () => ({ getFacilityEditSeed: getFacilityEditSeedMock }));
const previewBlockSignalsMock = vi.fn();
const composeBlockSignalsMock = vi.fn<() => Promise<ComposeBlockSignalsResponse>>();
vi.mock('$lib/api/signaling', () => ({
  previewBlockSignals: previewBlockSignalsMock,
  composeBlockSignals: composeBlockSignalsMock,
}));
const panelWiringFactsMock = vi.fn<() => Promise<PanelWiringFacts>>();
const composePanelMock = vi.fn<() => Promise<ComposePanelResponse>>();
vi.mock('$lib/api/panels', () => ({ panelWiringFacts: panelWiringFactsMock, composePanel: composePanelMock }));

const { facilitiesStore } = await import('$lib/stores/facilities.svelte');
const { channelsStore } = await import('$lib/stores/channels.svelte');
const { mismatchesStore } = await import('$lib/stores/mismatches.svelte');
const { nodeTreeStore } = await import('$lib/stores/nodeTree.svelte');
const { nodeInfoStore } = await import('$lib/stores/nodeInfo');
const { blockSignalsEditorStore } = await import('$lib/stores/blockSignalsEditor.svelte');
const { blockSignalsEditorActions, startEditBlockSignalsEditor } = await import('$lib/orchestration/blockSignalsEditorOrchestrator');
const { panelEditorStore } = await import('$lib/stores/panelEditor.svelte');
const { panelEditorActions } = await import('$lib/orchestration/panelEditorOrchestrator');
const { default: FacilityCard } = await import('$lib/components/Facilities/FacilityCard.svelte');
const { default: PanelCard } = await import('$lib/components/Panel/PanelCard.svelte');
const { default: BlockSignalsEditor } = await import('$lib/components/BlockSignals/BlockSignalsEditor.svelte');
const { default: PanelEditor } = await import('$lib/components/Panel/PanelEditor.svelte');

const PIN_MAP = [{ value: 8, label: '#8 H2-L' }, { value: 10, label: '#10 H3-Y' }];
const ABS = {
  facilityId: 'f-1', templateId: 'automatic-block-signals', name: 'Main ABS', slotBindings: {},
  blockSignals: { signals: [{ signalId: 'sig-a', name: 'B3 East' }] },
} as unknown as Facility;
const PANEL = {
  facilityId: 'p-1', templateId: 'panel', name: 'B4 panel', slotBindings: {},
  panel: { litWhen: 'occupied', entries: [{ entryId: 'e1', blockId: 'blk-1' }] },
} as unknown as Facility;

/** The ABS mast lamp is on #8 on the board; the saved setting is #10. */
const DRIFT: MismatchDto = {
  nodeKey: BOARD_NODE, path: 'seg:0/elem:0', space: 253, offset: '0x00000010', elementPath: ['seg:0', 'elem:0'],
  kind: 'valueBreaksRule', effectiveValue: '8', rule: { kind: 'fixed', value: '10' },
  owner: { kind: 'facility', facilityId: 'f-1', name: 'Main ABS', partId: 'sig-a' },
  restoreValue: '10', resolutions: ['restore', 'changeSetup', 'leave'], explanations: ['Required by Main ABS'],
};
/** The Panel's lamp for block 1 is on #8, which Mast 1 of the ABS also selects. */
const CLASH: PinClashDto = {
  facilityId: 'p-1', entryId: 'e1', nodeKey: BOARD_NODE, pin: 8,
  claimant: { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Main ABS' } },
};

const MISMATCH_TEXT = "On the board, B3 East's Mast.Lamp Selection is #8 H2-L; the saved setting is #10 H3-Y.";
const CLASH_TEXT = /Pin .* is also used by Main ABS/;

const snipNode = (userName: string): DiscoveredNode =>
  ({ snip_data: { user_name: userName, model: 'Signal-LCC', manufacturer: 'RR-CirKits, Inc.' } }) as unknown as DiscoveredNode;

beforeEach(() => {
  channelsStore.reset();
  facilitiesStore.reset();
  mismatchesStore.reset();
  nodeTreeStore.reset();
  blockSignalsEditorStore.reset();
  panelEditorStore.reset();
  for (const mock of [getFacilityEditSeedMock, previewBlockSignalsMock, composeBlockSignalsMock, panelWiringFactsMock, composePanelMock]) mock.mockReset();
  nodeInfoStore.set(new Map([[BOARD_NODE, snipNode('Eagle Creek Fascia')]]));
  nodeTreeStore.setTree(BOARD_NODE, {
    nodeId: BOARD_NODE, identity: null, connectorProfile: null,
    segments: [{
      name: 'Mast', description: null, origin: 0, space: 253,
      children: [{
        kind: 'leaf', name: 'Lamp Selection', description: null, elementType: 'int', address: 16, size: 1, space: 253,
        path: ['seg:0', 'elem:0'], value: null, eventRole: null,
        constraints: { min: null, max: null, defaultValue: null, mapEntries: PIN_MAP },
      }],
    }],
  } as never);
  facilitiesStore.hydrateBaseline([ABS, PANEL]);
  mismatchesStore.replace({ mismatches: [DRIFT], unchecked: [], pinClashes: [CLASH] }, 1);
});

describe('the cards show the facility warnings', () => {
  it('the FacilityCard summarises the mismatch and leaves the wording to the editor', () => {
    render(FacilityCard, { props: { facility: ABS } });
    expect(screen.getByTestId('attention-summary')).toHaveTextContent('1 needs attention · Open Edit to review');
    expect(screen.queryByText(MISMATCH_TEXT)).toBeNull();
    expect(screen.queryByText(/Done puts back/)).toBeNull();
  });

  it('the PanelCard marks the clashing tile and keeps the sentence in the mark title', () => {
    render(PanelCard, { props: { facility: PANEL } });
    expect(within(screen.getByTestId('panel-tile')).getByTestId('attention-mark').closest('[title]')?.getAttribute('title')).toMatch(CLASH_TEXT);
  });
});

describe('the ABS editor shows the same warning and what Done changes back', () => {
  const LINE: BlockSignalsPreviewRequest = {
    facilityId: 'f-1', facilityName: 'Main ABS', direction: 'eastward', movements: 'oneDirection',
    blocks: [{ blockId: 'block:cedar', name: 'Cedar Hill', joinedToPrevious: false, turnouts: [] }],
    entranceEnd: { kind: 'noPlant' }, exitEnd: { kind: 'nothingBeyond' },
    settings: { aspects: 3, turnoutNotLined: 'stop', approachLighting: 'alwaysLit', signalType: 'searchlightTwoLed' },
    signalOverrides: [], signalNames: {}, release: [],
  };

  it('says "Done puts back #10 H3-Y" and lists the value before Done', async () => {
    getFacilityEditSeedMock.mockResolvedValue({
      kind: 'blockSignals', line: LINE, wiring: [{ signalId: 'sig-a', nodeKey: BOARD_NODE, pins: { stop: 10, clear: 7 } }],
    });
    previewBlockSignalsMock.mockResolvedValue(previewWith([{ ...SIGNAL, signalId: 'sig-a', name: 'B3 East' }]));
    composeBlockSignalsMock.mockResolvedValue({
      edits: [{ nodeKey: BOARD_NODE, space: 253, address: 16, path: 'seg:0/elem:0', value: { type: 'int', value: 10 } }],
      style: 'two-driver-rg-signal', signalResources: [], logicPlacement: [], issues: [],
    });
    await startEditBlockSignalsEditor('f-1');
    render(BlockSignalsEditor, { props: { view: blockSignalsEditorStore, actions: blockSignalsEditorActions, detectedBlocks: [] } });
    await fireEvent.click(screen.getByRole('button', { name: /Wiring/ }));
    await waitFor(() => expect(blockSignalsEditorStore.canFinish).toBe(true));

    expect(screen.getByText(`${MISMATCH_TEXT} Done puts back #10 H3-Y.`)).toBeInTheDocument();
    const list = screen.getByRole('list', { name: 'Done changes these board values back' });
    expect(within(list).getByText(/B3 East's Mast\.Lamp Selection/)).toBeInTheDocument();
  });
});

describe('the Panel editor shows the same clash and runs the Done check live', () => {
  it('shows the clash, names the lamp\'s own pin as also used by the mast, blocks the lamp and disables Done', async () => {
    const facts = wiringFacts({ 8: { kind: 'directLamp', row: 8, facility: { facilityId: 'p-1', name: 'B4 panel' } } });
    facts.boards[0].pins[7].claimants.push({ kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Main ABS' } });
    panelWiringFactsMock.mockResolvedValue(facts);
    getFacilityEditSeedMock.mockResolvedValue({
      kind: 'panel', entries: [{ entryId: 'e1', blockId: 'blk-1', blockName: 'Main 1', lamp: { nodeKey: BOARD_NODE, output: 8 } }],
    });
    composePanelMock.mockResolvedValue({
      edits: [], assignments: [],
      issues: [{ code: 'pinOwnedElsewhere', entryId: 'e1', nodeKey: BOARD_NODE, output: 8, detail: 'Pin 8 is used by Main ABS.' }],
    });
    await panelEditorActions.startPanelEdit('p-1');
    render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: [] } });
    expect(screen.queryByText(CLASH_TEXT)).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
    await waitFor(() => expect(panelEditorStore.factsLoaded).toBe(true));
    await fireEvent.click(screen.getByRole('option', { name: /Main 1/ }));

    expect(screen.getByRole('button', { name: /^#8 H2-L/ })).toHaveAccessibleName('#8 H2-L: This block, in conflict: also used by Main ABS');
    const lampPane = screen.getByRole('region', { name: 'Lamp' });
    await waitFor(() => expect(within(lampPane).getAllByText(/^#8 H2-L is used by Main ABS\.$/)).toHaveLength(1));
    expect(within(screen.getByRole('option', { name: /Main 1/ })).getByText('blocked')).toBeInTheDocument();
    expect(within(lampPane).queryByText('Pin 8 is used by Main ABS.')).toBeNull();
    expect(screen.getByRole('button', { name: 'Done' })).toBeDisabled();
  });
});