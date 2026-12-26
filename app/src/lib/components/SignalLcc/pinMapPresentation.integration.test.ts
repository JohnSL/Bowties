/**
 * Spec 022 S8d: the ABS and Panel editors present one pin clash the same way. An ABS facility
 * "Test" (signal B3 East, red lamp on #8) and a Panel "Test Panel" (block B4 lamp on #8) clash on
 * one board: both pin maps, both legends, both lamp panes and the Panel card name the other user
 * by one rule, and the blocking message appears once, in the selected part's pane. Real stores,
 * IPC mocked.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import type { ComposeBlockSignalsResponse, PinClaimant, SignalOutputHost } from '$lib/api/signaling';
import type { ComposePanelResponse, PanelWiringFacts } from '$lib/api/panels';
import type { DiscoveredNode } from '$lib/api/tauri';
import type { Facility } from '$lib/api/facilities';
import type { PinClashDto } from '$lib/api/reread';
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

const { composeFacilityRemoval } = await import('$lib/api/facilities');
const { syncLayoutDrafts } = await import('$lib/api/layout');
const { removeFacility } = await import('$lib/orchestration/facilityOrchestrator');
const { facilitiesStore } = await import('$lib/stores/facilities.svelte');
const { channelsStore } = await import('$lib/stores/channels.svelte');
const { mismatchesStore } = await import('$lib/stores/mismatches.svelte');
const { nodeInfoStore } = await import('$lib/stores/nodeInfo');
const { blockSignalsEditorStore } = await import('$lib/stores/blockSignalsEditor.svelte');
const { blockSignalsEditorActions, startEditBlockSignalsEditor } = await import('$lib/orchestration/blockSignalsEditorOrchestrator');
const { panelEditorStore } = await import('$lib/stores/panelEditor.svelte');
const { panelEditorActions } = await import('$lib/orchestration/panelEditorOrchestrator');
const { default: PanelCard } = await import('$lib/components/Panel/PanelCard.svelte');
const { default: BlockSignalsEditor } = await import('$lib/components/BlockSignals/BlockSignalsEditor.svelte');
const { default: PanelEditor } = await import('$lib/components/Panel/PanelEditor.svelte');

const ABS = {
  facilityId: 'f-1', templateId: 'automatic-block-signals', name: 'Test', slotBindings: {},
  blockSignals: { settings: { signalType: 'searchlightTwoLed' }, signals: [{ signalId: 'sig-a', name: 'B3 East' }] },
} as unknown as Facility;
const PANEL = {
  facilityId: 'p-1', templateId: 'panel', name: 'Test Panel', slotBindings: {},
  panel: { litWhen: 'occupied', entries: [{ entryId: 'e1', blockId: 'blk-1' }] },
} as unknown as Facility;

/** The ABS signal's red lamp (mast 1) and the Panel's lamp for block B4, both on #8. */
const MAST: PinClaimant = { kind: 'mast', mast: 1, lamp: 'stop', facility: { facilityId: 'f-1', name: 'Test' }, partId: 'sig-a' };
const LAMP: PinClaimant = { kind: 'directLamp', row: 8, facility: { facilityId: 'p-1', name: 'Test Panel' }, partId: 'e1' };
const CLASH: PinClashDto = { facilityId: 'p-1', entryId: 'e1', nodeKey: BOARD_NODE, pin: 8, claimant: MAST };

const OTHER_OF_PANEL = 'B3 East · Red (Test)';
const OTHER_OF_ABS = 'B4 (Test Panel)';

const HOST: SignalOutputHost = {
  nodeKey: BOARD_NODE,
  nodeName: 'Signal-LCC',
  styles: ['two-driver-rg-signal'],
  evidence: 'complete',
  outputs: [
    { ordinal: 7, label: '#7 H2-G', owner: null },
    { ordinal: 8, label: '#8 H2-L', owner: 'Mast 1', claimants: [MAST, LAMP] },
  ],
};

const snipNode = (userName: string): DiscoveredNode =>
  ({ snip_data: { user_name: userName, model: 'Signal-LCC', manufacturer: 'RR-CirKits, Inc.' } }) as unknown as DiscoveredNode;

beforeEach(() => {
  channelsStore.reset();
  facilitiesStore.reset();
  mismatchesStore.reset();
  blockSignalsEditorStore.reset();
  panelEditorStore.reset();
  for (const mock of [getFacilityEditSeedMock, previewBlockSignalsMock, composeBlockSignalsMock, panelWiringFactsMock, composePanelMock]) mock.mockReset();
  nodeInfoStore.set(new Map([[BOARD_NODE, snipNode('Eagle Creek Fascia')]]));
  channelsStore.setChannels([{ id: 'blk-1', name: 'B4' } as never]);
  facilitiesStore.hydrateBaseline([ABS, PANEL]);
  mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [CLASH] }, 1);
});

async function openPanelLampPane() {
  const facts = wiringFacts({ 8: [LAMP, MAST] });
  panelWiringFactsMock.mockResolvedValue(facts);
  getFacilityEditSeedMock.mockResolvedValue({
    kind: 'panel', entries: [{ entryId: 'e1', blockId: 'blk-1', blockName: 'B4', lamp: { nodeKey: BOARD_NODE, output: 8 } }],
  });
  composePanelMock.mockResolvedValue({
    edits: [], assignments: [],
    issues: [{ code: 'pinOwnedElsewhere', entryId: 'e1', nodeKey: BOARD_NODE, output: 8, detail: 'Pin 8 is used by another facility or mast.' }],
  });
  await panelEditorActions.startPanelEdit('p-1');
  render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: [] } });
  await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
  await waitFor(() => expect(panelEditorStore.factsLoaded).toBe(true));
  await fireEvent.click(screen.getByRole('option', { name: /B4/ }));
  return screen.getByRole('region', { name: 'Lamp' });
}

async function openAbsLampPane() {
  getFacilityEditSeedMock.mockResolvedValue({
    kind: 'blockSignals',
    line: {
      facilityId: 'f-1', facilityName: 'Test', direction: 'eastward', movements: 'oneDirection',
      blocks: [{ blockId: 'block:cedar', name: 'Cedar Hill', joinedToPrevious: false, turnouts: [] }],
      entranceEnd: { kind: 'noPlant' }, exitEnd: { kind: 'nothingBeyond' },
      settings: { aspects: 3, turnoutNotLined: 'stop', approachLighting: 'alwaysLit', signalType: 'searchlightTwoLed' },
      signalOverrides: [], signalNames: {}, release: [],
    },
    wiring: [{ signalId: 'sig-a', nodeKey: BOARD_NODE, pins: { stop: 8, clear: 7 } }],
  });
  previewBlockSignalsMock.mockResolvedValue({
    ...previewWith([{ ...SIGNAL, signalId: 'sig-a', name: 'B3 East' }]),
    outputHosts: [HOST],
  });
  composeBlockSignalsMock.mockResolvedValue({
    edits: [], style: 'two-driver-rg-signal', signalResources: [], logicPlacement: [],
    issues: [{
      code: 'outputInUse', signalId: 'sig-a', nodeKey: BOARD_NODE, detail: 'x',
      bindingIssue: { kind: 'signalOutputConflict', signalId: 'sig-a', nodeKey: BOARD_NODE, output: 8, owner: 'Mast 1' },
    }],
  });
  await startEditBlockSignalsEditor('f-1');
  render(BlockSignalsEditor, { props: { view: blockSignalsEditorStore, actions: blockSignalsEditorActions, detectedBlocks: [] } });
  await fireEvent.click(screen.getByRole('button', { name: /Wiring/ }));
  await waitFor(() => expect(screen.getByRole('region', { name: 'Lamps' })).toBeInTheDocument());
  await waitFor(() => expect(blockSignalsEditorStore.wiringAttentionFor('sig-a').length).toBeGreaterThan(0));
  return screen.getByRole('region', { name: 'Lamps' });
}

describe("a three-LED facility's yellow pin (Spec 024 / S2)", () => {
  const LADDER = {
    facilityId: 'f-y', templateId: 'automatic-block-signals', name: 'Yard Ladder', slotBindings: {},
    blockSignals: {
      settings: { signalType: 'searchlightThreeLed' },
      signals: [{ signalId: 'sig-y', name: 'Yard West', resources: { nodeKey: BOARD_NODE, mast: 2, trackCircuits: [] } }],
    },
  } as unknown as Facility;
  const YELLOW: PinClaimant = {
    kind: 'mast', mast: 2, lamp: 'approach', facility: { facilityId: 'f-y', name: 'Yard Ladder' }, partId: 'sig-y',
  };
  const IN_USE = '#10 H3-Y: Used by Yard West · Yellow (Yard Ladder)';

  /** Stands in for the backend: it holds pin 10 until a draft sync has told it the facility is deleted. */
  const claimantsOfPin10 = (): PinClaimant[] =>
    vi.mocked(syncLayoutDrafts).mock.calls.some(([deltas]) =>
      deltas.some((delta) => delta.type === 'deleteFacility' && delta.facilityId === 'f-y'))
      ? []
      : [YELLOW];

  beforeEach(() => {
    vi.mocked(syncLayoutDrafts).mockClear();
    facilitiesStore.hydrateBaseline([ABS, PANEL, LADDER]);
    mismatchesStore.reset();
    vi.mocked(composeFacilityRemoval).mockResolvedValue({ edits: [], logicPlacement: [], issues: [], claims: [] });
  });

  async function absPin10() {
    getFacilityEditSeedMock.mockResolvedValue({
      kind: 'blockSignals',
      line: {
        facilityId: 'f-1', facilityName: 'Test', direction: 'eastward', movements: 'oneDirection',
        blocks: [{ blockId: 'block:cedar', name: 'Cedar Hill', joinedToPrevious: false, turnouts: [] }],
        entranceEnd: { kind: 'noPlant' }, exitEnd: { kind: 'nothingBeyond' },
        settings: { aspects: 3, turnoutNotLined: 'stop', approachLighting: 'alwaysLit', signalType: 'searchlightTwoLed' },
        signalOverrides: [], signalNames: {}, release: [],
      },
      wiring: [{ signalId: 'sig-a', nodeKey: BOARD_NODE, pins: { stop: null, clear: 7 } }],
    });
    previewBlockSignalsMock.mockImplementation(async () => ({
      ...previewWith([{ ...SIGNAL, signalId: 'sig-a', name: 'B3 East' }]),
      outputHosts: [{
        ...HOST,
        outputs: [
          { ordinal: 7, label: '#7 H2-G', owner: null },
          { ordinal: 10, label: '#10 H3-Y', owner: claimantsOfPin10().length ? 'Mast 2' : null, claimants: claimantsOfPin10() },
        ],
      }],
    }));
    await startEditBlockSignalsEditor('f-1');
    const view = render(BlockSignalsEditor, {
      props: { view: blockSignalsEditorStore, actions: blockSignalsEditorActions, detectedBlocks: [] },
    });
    await fireEvent.click(screen.getByRole('button', { name: /Wiring/ }));
    return { pin: await screen.findByRole('button', { name: /^#10 H3-Y/ }), view };
  }

  async function panelPin10() {
    panelWiringFactsMock.mockImplementation(async () => wiringFacts({ 10: claimantsOfPin10() }));
    getFacilityEditSeedMock.mockResolvedValue({
      kind: 'panel', entries: [{ entryId: 'e1', blockId: 'blk-1', blockName: 'B4' }],
    });
    composePanelMock.mockResolvedValue({ edits: [], assignments: [], issues: [] });
    await panelEditorActions.startPanelEdit('p-1');
    const view = render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: [] } });
    await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
    await waitFor(() => expect(panelEditorStore.factsLoaded).toBe(true));
    await fireEvent.click(screen.getByRole('option', { name: /B4/ }));
    return { pin: screen.getByRole('button', { name: /^#10 H3-Y/ }), view };
  }

  async function reopenedAfterRemoval(open: () => Promise<{ pin: HTMLElement; view: { unmount: () => void } }>) {
    const before = await open();
    expect(before.pin).toHaveAccessibleName(IN_USE);
    expect(before.pin).toBeDisabled();
    before.view.unmount();
    blockSignalsEditorStore.reset();
    panelEditorStore.reset();

    expect(await removeFacility({ facilityId: 'f-y' })).toEqual({ ok: true });
    return (await open()).pin;
  }

  it("is in use in another facility's signal pin map, and free once the facility is removed", async () => {
    const pin = await reopenedAfterRemoval(absPin10);
    expect(pin).toHaveAccessibleName('#10 H3-Y: Free');
    expect(pin).toBeEnabled();
  });

  it("is in use in the Panel's pin map, and free once the facility is removed", async () => {
    const pin = await reopenedAfterRemoval(panelPin10);
    expect(pin).toHaveAccessibleName('#10 H3-Y: Free');
    expect(pin).toBeEnabled();
  });
});

describe('one pin clash, presented the same way in both editors', () => {
  it('the Panel pin map names the ABS lamp by signal, lamp and facility, and its legend has no other-lamp state', async () => {
    await openPanelLampPane();
    expect(screen.getByRole('button', { name: /^#8 H2-L/ })).toHaveAccessibleName(
      `#8 H2-L: This block, in conflict: also used by ${OTHER_OF_PANEL}`,
    );
    expect(screen.getByText('Selected · in conflict')).toBeInTheDocument();
    expect(screen.getByText('Used by another block in this facility')).toBeInTheDocument();
    expect(screen.queryByText("Another lamp of this signal")).toBeNull();
  });

  it('the ABS pin map names the Panel block by block and facility, and its legend has the other-lamp state', async () => {
    await openAbsLampPane();
    expect(screen.getByRole('button', { name: /^#8 H2-L/ })).toHaveAccessibleName(
      `#8 H2-L: Red, in conflict: also used by ${OTHER_OF_ABS}`,
    );
    expect(screen.getByText('Selected · in conflict')).toBeInTheDocument();
    expect(screen.getByText('Used by another signal in this facility')).toBeInTheDocument();
    expect(screen.getByText("Another lamp of this signal")).toBeInTheDocument();
  });

  it('the PanelCard warning names the other user like the Panel pin map', () => {
    render(PanelCard, { props: { facility: PANEL } });
    expect(screen.getByText(new RegExp(`is also used by ${OTHER_OF_PANEL.replace(/[()·]/g, '.')}$`))).toBeInTheDocument();
  });

  it('the Panel lamp pane shows the blocking message once, naming the other user, and the clash warning does not repeat it', async () => {
    const lampPane = await openPanelLampPane();
    await waitFor(() => expect(within(lampPane).getAllByText(`#8 H2-L is used by ${OTHER_OF_PANEL}.`)).toHaveLength(1));
    expect(within(lampPane).getByRole('alert')).toHaveTextContent(OTHER_OF_PANEL);
    expect(within(lampPane).queryByText(/is also used by/)).toBeNull();
    expect(screen.getAllByText(/is used by|is also used by/)).toHaveLength(1);
  });

  it('the ABS lamp pane shows the blocking message once, naming the other user, under the lamps', async () => {
    const lampPane = await openAbsLampPane();
    await waitFor(() => expect(within(lampPane).getByRole('alert')).toHaveTextContent(OTHER_OF_ABS));
    expect(within(lampPane).getAllByRole('alert')).toHaveLength(1);
    expect(screen.getAllByText(/#8 H2-L is used by/)).toHaveLength(1);
  });
});
