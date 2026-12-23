/**
 * Spec 022 S8e: an Automatic Block Signals lamp follows the board. The editor starts each lamp from
 * the pin the board shows (not the pin last saved); a board-moved pin that nothing else holds is not
 * a mismatch, one that another user holds is a conflict that names the saved pin, and a lamp the
 * board shows on several pins is mixed: it starts unpicked until the user picks one pin. Real
 * stores, IPC mocked.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import type {
  BlockSignalsPreviewRequest, ComposeBlockSignalsResponse, PinClaimant, SignalLampPreview, SignalOutputHost,
} from '$lib/api/signaling';
import type { ComposePanelResponse, PanelWiringFacts } from '$lib/api/panels';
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

const { facilitiesStore } = await import('$lib/stores/facilities.svelte');
const { channelsStore } = await import('$lib/stores/channels.svelte');
const { mismatchesStore } = await import('$lib/stores/mismatches.svelte');
const { nodeInfoStore } = await import('$lib/stores/nodeInfo');
const { blockSignalsEditorStore } = await import('$lib/stores/blockSignalsEditor.svelte');
const { blockSignalsEditorActions, startEditBlockSignalsEditor } = await import('$lib/orchestration/blockSignalsEditorOrchestrator');
const { panelEditorStore } = await import('$lib/stores/panelEditor.svelte');
const { panelEditorActions } = await import('$lib/orchestration/panelEditorOrchestrator');
const { default: BlockSignalsEditor } = await import('$lib/components/BlockSignals/BlockSignalsEditor.svelte');
const { default: PanelEditor } = await import('$lib/components/Panel/PanelEditor.svelte');

const ABS = {
  facilityId: 'f-1', templateId: 'automatic-block-signals', name: 'Test', slotBindings: {},
  blockSignals: { signals: [{ signalId: 'sig-a', name: 'B3 East' }] },
} as unknown as Facility;
const PANEL = {
  facilityId: 'p-1', templateId: 'panel', name: 'Test Panel', slotBindings: {},
  panel: { litWhen: 'occupied', entries: [{ entryId: 'e1', blockId: 'blk-1' }] },
} as unknown as Facility;

/** B3 East's red lamp, which the board now has on #8 (saved on #10), and a Panel lamp for B4 also on #8. */
const MAST: PinClaimant = { kind: 'mast', mast: 1, lamp: 'red', facility: { facilityId: 'f-1', name: 'Test' }, partId: 'sig-a' };
const LAMP: PinClaimant = { kind: 'directLamp', row: 8, facility: { facilityId: 'p-1', name: 'Test Panel' }, partId: 'e1' };
const CLASH: PinClashDto = { facilityId: 'p-1', entryId: 'e1', nodeKey: BOARD_NODE, pin: 8, claimant: MAST };

const hostWith = (eight: PinClaimant[]): SignalOutputHost => ({
  nodeKey: BOARD_NODE,
  nodeName: 'Signal-LCC',
  style: {
    styleId: 'two-driver-rg-signal',
    bindingKind: 'signalLccRgOutputs',
    appearances: { stop: ['red'], approach: ['red', 'green'], clear: ['green'] },
  },
  evidence: 'complete',
  outputs: [
    { ordinal: 7, label: '#7 H2-G', owner: null },
    { ordinal: 8, label: '#8 H2-L', owner: 'Mast 1', claimants: eight },
    { ordinal: 10, label: '#10 H3-Y', owner: null },
  ],
});

const MOVED_RED: SignalLampPreview = { lamp: 'red', pins: [{ pin: 8, aspects: ['stop', 'approach', 'clear'] }], savedPin: 10 };
const MIXED_RED: SignalLampPreview = {
  lamp: 'red', pins: [{ pin: 8, aspects: ['stop'] }, { pin: 10, aspects: ['approach', 'clear'] }],
};
const GREEN: SignalLampPreview = { lamp: 'green', pins: [{ pin: 7, aspects: ['clear'] }], savedPin: 7 };
const MIXED_TEXT = 'Red is set to two different pins on the board: #8 H2-L for Stop and #10 H3-Y for Approach and Clear. Choose one pin for Red.';

beforeEach(() => {
  channelsStore.reset();
  facilitiesStore.reset();
  mismatchesStore.reset();
  blockSignalsEditorStore.reset();
  panelEditorStore.reset();
  for (const mock of [getFacilityEditSeedMock, previewBlockSignalsMock, composeBlockSignalsMock, panelWiringFactsMock, composePanelMock]) mock.mockReset();
  nodeInfoStore.set(new Map([[BOARD_NODE, { snip_data: { user_name: 'Eagle Creek Fascia', model: 'Signal-LCC', manufacturer: 'RR-CirKits, Inc.' } } as never]]));
  channelsStore.setChannels([{ id: 'blk-1', name: 'B4' } as never]);
  facilitiesStore.hydrateBaseline([ABS, PANEL]);
});

interface Scenario {
  redPin: number | null;
  redLamp: SignalLampPreview;
  eight: PinClaimant[];
  clash?: boolean;
  /** The facility check could not run because the lamp is mixed. */
  uncheckedMixed?: boolean;
}

const UNCHECKED_MIXED = {
  facilityId: 'f-1', name: 'Test', nodeKeys: [BOARD_NODE], reason: 'signalLampMixed' as const, detail: 'mixed',
  partId: 'sig-a', lamp: 'red' as const,
};

async function openAbs({ redPin, redLamp, eight, clash, uncheckedMixed }: Scenario) {
  mismatchesStore.replace({ mismatches: [], unchecked: uncheckedMixed ? [UNCHECKED_MIXED] : [], pinClashes: clash ? [CLASH] : [] }, 1);
  getFacilityEditSeedMock.mockResolvedValue({
    kind: 'blockSignals',
    line: {
      facilityId: 'f-1', facilityName: 'Test', direction: 'eastward', movements: 'oneDirection',
      blocks: [{ blockId: 'block:cedar', name: 'Cedar Hill', joinedToPrevious: false, turnouts: [] }],
      entranceEnd: { kind: 'noPlant' }, exitEnd: { kind: 'nothingBeyond' },
      settings: { aspects: 3, turnoutNotLined: 'stop', approachLighting: 'alwaysLit' },
      signalOverrides: [], signalNames: {}, release: [],
    },
    wiring: [{ signalId: 'sig-a', nodeKey: BOARD_NODE, redOutput: redPin, greenOutput: 7 }],
  });
  // The core reports a mixed lamp only while the user has not picked its pin.
  previewBlockSignalsMock.mockImplementation(async (request: BlockSignalsPreviewRequest) => {
    const picked = request.bindings?.find((b) => b.signalId === 'sig-a')?.redOutput;
    return {
      ...previewWith([{ ...SIGNAL, signalId: 'sig-a', name: 'B3 East', lamps: [redLamp, GREEN] }]),
      outputHosts: [hostWith(eight)],
      issues: redLamp.pins.length > 1 && picked === undefined
        ? [{ kind: 'signalLampMixed', signalId: 'sig-a', lamp: 'red', pins: redLamp.pins }]
        : [],
    };
  });
  composeBlockSignalsMock.mockImplementation(async () => ({
    edits: [], signalResources: [], logicPlacement: [],
    issues: clash
      ? [{
        code: 'outputInUse', signalId: 'sig-a', nodeKey: BOARD_NODE, detail: 'x',
        bindingIssue: { kind: 'signalOutputConflict', signalId: 'sig-a', nodeKey: BOARD_NODE, output: 8, owner: 'Mast 1' },
      }]
      : [],
  }));
  await startEditBlockSignalsEditor('f-1');
  render(BlockSignalsEditor, { props: { view: blockSignalsEditorStore, actions: blockSignalsEditorActions, detectedBlocks: [] } });
  await fireEvent.click(screen.getByRole('button', { name: /Wiring/ }));
  await waitFor(() => expect(screen.getByRole('region', { name: 'Lamps' })).toBeInTheDocument());
  await waitFor(() => expect(blockSignalsEditorStore.step).toBe('wiring'));
  return screen.getByRole('region', { name: 'Lamps' });
}

const pin = (re: RegExp) => screen.getByRole('button', { name: re });
const done = () => screen.getByRole('button', { name: 'Done' });

describe('a lamp the board moved to a pin another facility also uses', () => {
  const CLASHED: Scenario = { redPin: 8, redLamp: MOVED_RED, eight: [MAST, LAMP], clash: true };

  it('selects the board pin in conflict, names the saved pin in the lamp pane, and disables Done', async () => {
    const lamps = await openAbs(CLASHED);
    await waitFor(() => expect(pin(/^#8 H2-L/)).toHaveClass('conflict'));
    expect(pin(/^#8 H2-L/)).toHaveAccessibleName('#8 H2-L: Red, in conflict: also used by B4 (Test Panel)');
    expect(pin(/^#10 H3-Y/)).not.toHaveClass('selected');
    expect(screen.getByText('Selected · in conflict')).toBeInTheDocument();
    expect(within(lamps).getByText(/saved setting was #10 H3-Y/)).toBeInTheDocument();
    expect(within(lamps).getByRole('button', { name: /^Red lamp: #8 H2-L/ }).querySelector('[data-testid="attention-mark"]')).not.toBeNull();
    expect(done()).toBeDisabled();
  });

  it('is named by the Panel editor as B3 East · Red (Test)', async () => {
    mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [CLASH] }, 1);
    panelWiringFactsMock.mockResolvedValue(wiringFacts({ 8: [LAMP, MAST] }));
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
    expect(screen.getByRole('button', { name: /^#8 H2-L/ })).toHaveAccessibleName(
      '#8 H2-L: This block, in conflict: also used by B3 East · Red (Test)',
    );
  });
});

describe('a lamp the board moved to a pin nothing else uses', () => {
  it('shows no mismatch or "Done puts back" warning, and Done is enabled', async () => {
    const lamps = await openAbs({ redPin: 8, redLamp: MOVED_RED, eight: [MAST] });
    await waitFor(() => expect(done()).toBeEnabled());
    expect(pin(/^#8 H2-L/)).toHaveClass('selected');
    expect(screen.queryByText(/Done puts back/)).toBeNull();
    expect(within(lamps).queryByRole('alert')).toBeNull();
    expect(within(lamps).getByRole('button', { name: /^Red lamp: #8 H2-L/ }).querySelector('[data-testid="attention-mark"]')).toBeNull();
  });
});

describe('a lamp the board shows on two pins', () => {
  const MIXED: Scenario = { redPin: null, redLamp: MIXED_RED, eight: [MAST] };

  it('highlights both pins as the lamp\'s, marks the lamp, says what each pin does, and disables Done', async () => {
    const lamps = await openAbs(MIXED);
    await waitFor(() => expect(within(lamps).getByRole('alert')).toHaveTextContent(MIXED_TEXT));
    expect(pin(/^#8 H2-L/)).toHaveClass('onBoardSelected');
    expect(pin(/^#10 H3-Y/)).toHaveClass('onBoardSelected');
    expect(pin(/^#8 H2-L/)).not.toHaveClass('selected');
    expect(pin(/^#10 H3-Y/)).not.toHaveClass('selected');
    expect(within(lamps).getByRole('button', { name: /^Red lamp: No pin/ }).querySelector('[data-testid="attention-mark"]')).not.toBeNull();
    expect(done()).toBeDisabled();
  });

  it('does not show the mixed lamp\'s pin as selected when the other lamp is selected, and keeps a clash visible', async () => {
    const lamps = await openAbs({ ...MIXED, eight: [MAST, LAMP], clash: true });
    await waitFor(() => expect(within(lamps).getByText(MIXED_TEXT)).toBeInTheDocument());
    await fireEvent.click(within(lamps).getByRole('button', { name: /^Green lamp/ }));
    expect(pin(/^#8 H2-L/)).toHaveClass('onBoard');
    expect(pin(/^#8 H2-L/)).not.toHaveClass('selected');
    expect(pin(/^#8 H2-L/)).not.toHaveClass('conflict');
    expect(pin(/^#8 H2-L/)).toHaveAccessibleName('#8 H2-L: Red on board in Stop, in conflict: also used by B4 (Test Panel)');
  });

  it('selecting the mixed lamp says what to do and names the other user of its pin, with no "can\'t check" banner', async () => {
    const lamps = await openAbs({ ...MIXED, eight: [MAST, LAMP], clash: true, uncheckedMixed: true });
    await waitFor(() => expect(within(lamps).getByText(MIXED_TEXT)).toBeInTheDocument());
    expect(within(lamps).getByText('#8 H2-L is also used by B4 (Test Panel).')).toBeInTheDocument();
    expect(screen.queryByText(/couldn't check this facility/)).toBeNull();
    expect(screen.queryByText(/can't compare/)).toBeNull();
    await fireEvent.click(within(lamps).getByRole('button', { name: /^Green lamp/ }));
    expect(within(lamps).queryByText(/#8 H2-L is also used by/)).toBeNull();
  });

  it('clears the mixed state once a pin is picked', async () => {
    const lamps = await openAbs(MIXED);
    await waitFor(() => expect(within(lamps).getByRole('alert')).toHaveTextContent(MIXED_TEXT));
    await fireEvent.click(pin(/^#10 H3-Y/));
    await waitFor(() => expect(within(lamps).queryByText(MIXED_TEXT)).toBeNull());
    expect(pin(/^#10 H3-Y/)).toHaveClass('selected');
    expect(pin(/^#8 H2-L/)).not.toHaveClass('selected');
    await waitFor(() => expect(done()).toBeEnabled());
  });

  it('clears the signal\'s warning mark on the diagram and the title once a pin is picked for the saved check\'s mixed lamp', async () => {
    const lamps = await openAbs({ ...MIXED, uncheckedMixed: true });
    await waitFor(() => expect(within(lamps).getByRole('alert')).toHaveTextContent(MIXED_TEXT));
    expect(screen.getByRole('heading', { name: /B3 East/ })).toHaveTextContent('has a warning');
    expect(screen.getByRole('button', { name: /^Configure B3 East.*has a warning/ })).toBeInTheDocument();
    await fireEvent.click(pin(/^#10 H3-Y/));
    await waitFor(() => expect(within(lamps).queryByText(MIXED_TEXT)).toBeNull());
    expect(screen.getByRole('heading', { name: /B3 East/ })).not.toHaveTextContent('has a warning');
    expect(screen.getByRole('button', { name: /^Configure B3 East/ })).not.toHaveAccessibleName(/has a warning/);
  });

  it('names the lamp\'s old board pin "B3 East · Red, until Done" beside the other user once another pin is picked', async () => {
    const lamps = await openAbs({ ...MIXED, eight: [MAST, LAMP], clash: true });
    await waitFor(() => expect(within(lamps).getByText(MIXED_TEXT)).toBeInTheDocument());
    await fireEvent.click(pin(/^#10 H3-Y/));
    await waitFor(() => expect(within(lamps).queryByText(MIXED_TEXT)).toBeNull());
    expect(pin(/^#8 H2-L/)).toHaveAccessibleName('#8 H2-L: Used by B4 (Test Panel) and B3 East · Red, until Done');
    expect(pin(/^#8 H2-L/)).toHaveClass('facility');
  });
});
