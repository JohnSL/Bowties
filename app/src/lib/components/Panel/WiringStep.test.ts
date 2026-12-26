import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import type { PanelWiringFacts } from '$lib/api/panels';
import type { PinClaimant } from '$lib/api/signaling';
import { nodeInfoStore } from '$lib/stores/nodeInfo';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import type { MismatchDto, PinClashDto } from '$lib/api/reread';
import type { DiscoveredNode } from '$lib/api/tauri';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { BOARD_NODE, OTHER_BOARD_NODE, wiringFacts } from './panelEditorTestSupport';

const panelWiringFactsMock = vi.fn<(nodeKeys?: string[], release?: unknown[]) => Promise<PanelWiringFacts>>();
vi.mock('$lib/api/panels', () => ({ panelWiringFacts: panelWiringFactsMock }));
const createPanelFacilityMock = vi.fn();
vi.mock('$lib/orchestration/facilityOrchestrator', () => ({
  createPanelFacility: createPanelFacilityMock,
  syncDraftsForComposition: vi.fn(async () => undefined),
  runFacilityCheck: vi.fn(async () => ({ issues: [], edits: [] })),
}));

const { default: PanelEditor } = await import('./PanelEditor.svelte');
const { panelEditorStore } = await import('$lib/stores/panelEditor.svelte');
const { panelEditorActions } = await import('$lib/orchestration/panelEditorOrchestrator');

const DETECTED = [
  { blockId: 'block:a', name: 'Main 1', facilities: [] },
  { blockId: 'block:b', name: 'Main 2', facilities: [] },
];

async function openOnWiring(owners: Record<number, PinClaimant> = {}, blocks = DETECTED) {
  panelWiringFactsMock.mockResolvedValue(wiringFacts(owners));
  panelEditorActions.startPanelEditor('Fascia');
  for (const block of blocks) panelEditorActions.addBlock(block);
  render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
  await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
  await waitFor(() => expect(panelEditorStore.factsLoaded).toBe(true));
}

const snipNode = (userName: string): DiscoveredNode =>
  ({ snip_data: { user_name: userName, model: 'Signal-LCC', manufacturer: 'RR-CirKits, Inc.' } }) as unknown as DiscoveredNode;

const row = (name: string) => screen.getByRole('option', { name: new RegExp(name) });
const pin = (label: RegExp) => screen.getByRole('button', { name: label });

describe('Panel editor Wiring step', () => {
  beforeEach(() => {
    nodeInfoStore.set(new Map([[BOARD_NODE, snipNode('Eagle Creek Fascia')], [OTHER_BOARD_NODE, snipNode('West Signals')]]));
    panelEditorStore.reset();
    panelWiringFactsMock.mockReset();
    createPanelFacilityMock.mockReset();
  });

  it('shows no-blocks guidance and still allows Done with zero blocks', async () => {
    createPanelFacilityMock.mockResolvedValue({ ok: true });
    await openOnWiring({}, []);
    expect(screen.getByText('No blocks to wire')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(createPanelFacilityMock).toHaveBeenCalledTimes(1);
  });

  it('rows show their status and selecting a block shows its board and the labelled pin grid', async () => {
    await openOnWiring();
    expect(within(row('Main 1')).getByText('needs a lamp')).toBeInTheDocument();
    expect(within(row('Main 1')).getByText('No lamp yet')).toBeInTheDocument();
    expect(screen.getByText('0 of 2 wired')).toBeInTheDocument();
    expect(screen.getByText('2 blocks without a lamp. Done saves the panel as Incomplete.')).toBeInTheDocument();

    await fireEvent.click(row('Main 1'));
    expect(screen.getByText('Lamp for Main 1')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Board/ }).textContent?.replace(/\s+/g, ' ')).toContain(
      'Eagle Creek Fascia Signal-LCC · 05.01.01.01.01.01',
    );
    const grid = screen.getByRole('group', { name: 'Pins on Eagle Creek Fascia' });
    for (const head of ['H1', 'H2', 'H3', 'H4']) expect(grid).toHaveTextContent(head);
    expect(pin(/^#1 H1-G: Free/)).toBeInTheDocument();
    expect(pin(/^#16 H4-L: Free/)).toBeInTheDocument();
  });

  it('labels boards with the shared display name', async () => {
    const facts = wiringFacts();
    panelWiringFactsMock.mockResolvedValue(facts);
    panelEditorActions.startPanelEditor('Fascia');
    panelEditorActions.addBlock(DETECTED[0]);
    render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
    await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
    await waitFor(() => expect(panelEditorStore.factsLoaded).toBe(true));
    await fireEvent.click(row('Main 1'));
    await fireEvent.click(pin(/^#9 H3-G/));
    expect(within(row('Main 1')).getByText('Eagle Creek Fascia · #9 H3-G')).toBeInTheDocument();
    expect(screen.getByRole('group', { name: 'Pins on Eagle Creek Fascia' })).toBeInTheDocument();
  });

  it('chooses another board through the picker dialog and shows its pins', async () => {
    await openOnWiring();
    await fireEvent.click(row('Main 1'));
    await fireEvent.click(screen.getByRole('button', { name: /Board/ }));
    const dialog = screen.getByRole('dialog', { name: 'Choose a Signal LCC' });
    await fireEvent.click(within(dialog).getByRole('radio', { name: /West Signals/ }));
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Confirm' }));
    expect(panelEditorStore.boardNodeKey).toBe(OTHER_BOARD_NODE);
    expect(screen.getByRole('button', { name: /Board/ })).toHaveTextContent('West Signals');
  });

  it('click and keyboard selection follow each wired block to its board without changing assignments', async () => {
    await openOnWiring();
    await fireEvent.click(row('Main 1'));
    await fireEvent.click(pin(/^#9 H3-G: Free/));
    await fireEvent.click(row('Main 2'));
    await fireEvent.click(screen.getByRole('button', { name: /Board/ }));
    const dialog = screen.getByRole('dialog', { name: 'Choose a Signal LCC' });
    await fireEvent.click(within(dialog).getByRole('radio', { name: /West Signals/ }));
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Confirm' }));
    await fireEvent.click(pin(/^#16 H4-L: Free/));
    const assignments = JSON.parse(JSON.stringify(panelEditorStore.entries));

    await fireEvent.click(row('Main 1'));
    expect(screen.getByRole('button', { name: /Board/ })).toHaveTextContent('Eagle Creek Fascia');
    expect(screen.getByRole('group', { name: 'Pins on Eagle Creek Fascia' })).toBeInTheDocument();
    expect(pin(/^#9 H3-G: This block/)).toBeInTheDocument();

    await fireEvent.keyDown(row('Main 2'), { key: 'Enter' });
    expect(screen.getByRole('button', { name: /Board/ })).toHaveTextContent('West Signals');
    expect(screen.getByRole('group', { name: 'Pins on West Signals' })).toBeInTheDocument();
    expect(pin(/^#16 H4-L: This block/)).toBeInTheDocument();

    await fireEvent.keyDown(row('Main 1'), { key: ' ' });
    expect(screen.getByRole('button', { name: /Board/ })).toHaveTextContent('Eagle Creek Fascia');
    expect(screen.getByRole('group', { name: 'Pins on Eagle Creek Fascia' })).toBeInTheDocument();
    expect(pin(/^#9 H3-G: This block/)).toBeInTheDocument();
    expect(panelEditorStore.entries).toEqual(assignments);
    expect(panelEditorStore.releases).toEqual([]);
    expect(panelWiringFactsMock).toHaveBeenCalledTimes(1);
    expect(createPanelFacilityMock).not.toHaveBeenCalled();
  });

  it('a free pin wires the block and clicking it again clears it', async () => {
    await openOnWiring();
    await fireEvent.click(row('Main 1'));
    await fireEvent.click(pin(/^#9 H3-G/));
    expect(within(row('Main 1')).getByText('wired')).toBeInTheDocument();
    expect(within(row('Main 1')).getByText('Eagle Creek Fascia · #9 H3-G')).toBeInTheDocument();
    expect(pin(/^#9 H3-G: This block/)).toBeInTheDocument();
    expect(screen.getByText('1 of 2 wired')).toBeInTheDocument();

    await fireEvent.click(pin(/^#9 H3-G/));
    expect(within(row('Main 1')).getByText('needs a lamp')).toBeInTheDocument();
    expect(pin(/^#9 H3-G: Free/)).toBeInTheDocument();
  });

  it('shows the selected block\'s own pin as also used by the other claimant, and a click still clears it', async () => {
    const facts = wiringFacts({ 9: { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Main ABS' } } });
    facts.boards[0].pins[8].claimants.push({ kind: 'directLamp', row: 5, description: 'Yard lamp' });
    panelWiringFactsMock.mockResolvedValue(facts);
    panelEditorActions.startPanelEditor('Fascia');
    panelEditorActions.addBlock(DETECTED[0]);
    render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
    await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
    await waitFor(() => expect(panelEditorStore.factsLoaded).toBe(true));
    await fireEvent.click(row('Main 1'));
    panelEditorStore.seatLamp(panelEditorStore.entries[0].entryId, BOARD_NODE, 9);

    const own = await screen.findByRole('button', { name: '#9 H3-G: This block, in conflict: also used by Main ABS and Outside Bowties · “Yard lamp”' });
    expect(own).toBeEnabled();
    expect(own).toHaveTextContent('Also used by Main ABS and Outside Bowties · “Yard lamp”');
    expect(own.querySelector('[data-testid="attention-mark"]')).not.toBeNull();
    expect(own).toHaveClass('conflict');
    expect(screen.getByText('Selected · in conflict')).toBeInTheDocument();
    await fireEvent.click(own);
    expect(panelEditorStore.lampFor(panelEditorStore.entries[0].entryId)).toBeNull();
  });

  it('shows what blocks a lamp, on the block and in the lamp pane', async () => {
    await openOnWiring();
    const [entry] = panelEditorStore.entries;
    panelEditorStore.acceptCheck([{ code: 'pinOwnedElsewhere', entryId: entry.entryId, nodeKey: BOARD_NODE, output: 8, detail: 'Pin 8 is used by Main ABS.' }], []);
    await fireEvent.click(row('Main 1'));
    expect(within(row('Main 1')).getByText('blocked')).toBeInTheDocument();
    expect(screen.getByRole('alert')).toHaveTextContent('Pin 8 is used by Main ABS.');
    expect(within(row('Main 2')).queryByText('blocked')).toBeNull();
  });
  it("shows another block's pin as used by that block and not choosable", async () => {
    await openOnWiring();
    await fireEvent.click(row('Main 1'));
    await fireEvent.click(pin(/^#9 H3-G/));
    await fireEvent.click(row('Main 2'));
    expect(pin(/^#9 H3-G: Used by Main 1/)).toBeDisabled();
  });

  it('disables pins used by another facility and shows outside pins by their Lamp Description', async () => {
    await openOnWiring({
      1: { kind: 'mast', mast: 1, facility: { facilityId: 'abs-1', name: 'Mainline Eastbound' } },
      16: { kind: 'directLamp', row: 3, description: 'Aisle light' },
    });
    await fireEvent.click(row('Main 1'));
    expect(pin(/^#1 H1-G: Used by Mainline Eastbound/)).toBeDisabled();
    expect(pin(/^#16 H4-L: Outside Bowties/)).toBeEnabled();
    expect(screen.getByText('Outside Bowties · “Aisle light”')).toBeInTheDocument();
  });

  it('opens the shared release card for an outside pin, and confirming releases it and seats the lamp', async () => {
    await openOnWiring({ 16: { kind: 'directLamp', row: 3, description: 'Aisle light' } });
    await fireEvent.click(row('Main 1'));
    await fireEvent.click(pin(/^#16 H4-L: Outside Bowties/));
    expect(screen.queryByText(/cannot be used here/)).not.toBeInTheDocument();
    const card = screen.getByRole('region', { name: 'Direct lamp 3, not managed by Bowties' });
    expect(card).toHaveTextContent('Description: "Aisle light"');
    expect(within(row('Main 1')).getByText('needs a lamp')).toBeInTheDocument();

    panelWiringFactsMock.mockResolvedValue(wiringFacts({}));
    await fireEvent.click(within(card).getByRole('button', { name: 'Release and use…' }));
    expect(card).toHaveTextContent('Release Direct lamp 3? Its pin (#16 H4-L) becomes free, and Direct lamp 3 is reset when you save.');
    await fireEvent.click(within(card).getByRole('button', { name: /^Release Direct lamp 3 and use #16 H4-L/ }));

    await waitFor(() => expect(pin(/^#16 H4-L: This block/)).toBeInTheDocument());
    expect(within(row('Main 1')).getByText('Eagle Creek Fascia · #16 H4-L')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: /not managed by Bowties/ })).not.toBeInTheDocument();
    expect(panelWiringFactsMock).toHaveBeenLastCalledWith(undefined, [{ nodeKey: BOARD_NODE, owner: 'Direct lamp 3' }]);
  });

  it('shows what the backend could not release as an error note', async () => {
    await openOnWiring({ 16: { kind: 'directLamp', row: 3, description: 'Aisle light' } });
    await fireEvent.click(row('Main 1'));
    await fireEvent.click(pin(/^#16 H4-L: Outside Bowties/));
    panelWiringFactsMock.mockResolvedValue({ ...wiringFacts({}), releaseIssues: [{ nodeKey: BOARD_NODE, detail: 'Board has no row 3' }] });
    await fireEvent.click(screen.getByRole('button', { name: 'Release and use…' }));
    await fireEvent.click(screen.getByRole('button', { name: /^Release Direct lamp 3 and use/ }));
    expect(await screen.findByText('Board has no row 3')).toBeInTheDocument();
  });

  it('changes the panel default and per-entry overrides, then restores Panel default', async () => {
    await openOnWiring();
    const panelSetting = screen.getByRole('radiogroup', { name: 'Lamps are lit when the block is' });
    expect(within(panelSetting).getByRole('radio', { name: 'Occupied' })).toBeChecked();
    await fireEvent.click(within(panelSetting).getByRole('radio', { name: 'Clear' }));
    expect(panelEditorStore.litWhen).toBe('clear');
    await fireEvent.click(row('Main 1'));
    const entrySetting = screen.getByRole('radiogroup', { name: 'Lit when' });
    expect(within(entrySetting).getByRole('radio', { name: 'Panel default (clear)' })).toBeChecked();
    await fireEvent.click(within(entrySetting).getByRole('radio', { name: 'Occupied' }));
    expect(within(row('Main 1')).getByText('No lamp yet · lit when occupied')).toBeInTheDocument();
    expect(within(row('Main 2')).getByText('No lamp yet')).toBeInTheDocument();
    await fireEvent.click(within(panelSetting).getByRole('radio', { name: 'Occupied' }));
    expect(within(entrySetting).getByRole('radio', { name: 'Panel default (occupied)' })).toBeInTheDocument();
    expect(within(entrySetting).getByRole('radio', { name: 'Occupied' })).toBeChecked();
    await fireEvent.click(within(entrySetting).getByRole('radio', { name: 'Panel default (occupied)' }));
    expect(within(entrySetting).getByRole('radio', { name: 'Panel default (occupied)' })).toBeChecked();
    expect(within(row('Main 1')).getByText('No lamp yet')).toBeInTheDocument();
    expect(panelEditorStore.entries[0]).not.toHaveProperty('litWhen');
  });

  it('defaults Lit-when to Occupied, allows Clear, and Done calls finish', async () => {
    createPanelFacilityMock.mockResolvedValue({ ok: false, error: new Error('Could not save') });
    await openOnWiring();
    expect(screen.getByRole('radio', { name: 'Occupied' })).toBeChecked();
    expect(screen.getByRole('radio', { name: 'Clear' })).toBeEnabled();

    await fireEvent.click(screen.getByRole('button', { name: 'Done' }));
    expect(createPanelFacilityMock).toHaveBeenCalledTimes(1);
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not save');
    expect(screen.getByRole('button', { name: 'Back' })).toBeInTheDocument();
  });
});

describe("Panel editor Wiring step: a block's facility warnings at the block (Spec 022 / S8c T10)", () => {
  const ENTRY = 'e1';
  const MISMATCH: MismatchDto = {
    nodeKey: BOARD_NODE, path: 'seg:0/elem:0', space: 253, offset: '0x00000010', elementPath: null,
    kind: 'valueBreaksRule', effectiveValue: '8', rule: { kind: 'fixed', value: '10' },
    owner: { kind: 'facility', facilityId: 'p-1', name: 'Fascia', partId: ENTRY, role: { kind: 'panelLamp', field: 'pin' } },
    restoreValue: '10', resolutions: ['restore', 'changeSetup', 'leave'], explanations: [],
  };
  const CLASH: PinClashDto = {
    facilityId: 'p-1', entryId: ENTRY, nodeKey: BOARD_NODE, pin: 8,
    claimant: { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Main ABS' } },
  };

  async function openSavedOnWiring(facts = wiringFacts()) {
    panelWiringFactsMock.mockResolvedValue(facts);
    panelEditorActions.startPanelEditor('Fascia');
    panelEditorStore.startEdit({
      facilityId: 'p-1', name: 'Fascia', litWhen: 'occupied',
      entries: [
        { entryId: ENTRY, blockId: 'block:a', blockName: 'Main 1', lamp: { nodeKey: BOARD_NODE, output: 8 } },
        { entryId: 'e2', blockId: 'block:b', blockName: 'Main 2' },
      ],
    });
    render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
    await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
    await waitFor(() => expect(panelEditorStore.factsLoaded).toBe(true));
  }

  beforeEach(() => {
    nodeInfoStore.set(new Map([[BOARD_NODE, snipNode('Eagle Creek Fascia')]]));
    panelEditorStore.reset();
    panelWiringFactsMock.mockReset();
  });
  afterEach(() => mismatchesStore.reset());

  it('marks a block that has only a mismatch with a warning chip, beside its wired chip', async () => {
    mismatchesStore.replace({ mismatches: [MISMATCH], unchecked: [], pinClashes: [] }, 1);
    await openSavedOnWiring();
    expect(within(row('Main 1')).getByText('warning')).toBeInTheDocument();
    expect(within(row('Main 1')).getByText('wired')).toBeInTheDocument();
    expect(within(row('Main 2')).queryByText('warning')).toBeNull();
  });

  it("shows the selected block's mismatch in its lamp pane, not another block's", async () => {
    mismatchesStore.replace({ mismatches: [MISMATCH], unchecked: [], pinClashes: [] }, 1);
    await openSavedOnWiring();
    await fireEvent.click(row('Main 2'));
    expect(screen.queryByText(/the saved setting is 10/)).toBeNull();
    await fireEvent.click(row('Main 1'));
    const lampPane = screen.getByRole('region', { name: 'Lamp' });
    expect(within(lampPane).getByText(/Lamp pin is 8; the saved setting is 10\./)).toBeInTheDocument();
  });

  it('shows a pin clash once, in the lamp pane, and names the other user the same way in the pin sub-label', async () => {
    mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [CLASH] }, 1);
    const facts = wiringFacts({ 8: { kind: 'directLamp', row: 8, facility: { facilityId: 'p-1', name: 'Fascia' } } });
    facts.boards[0].pins[7].claimants.push({ kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Main ABS' } });
    await openSavedOnWiring(facts);
    await fireEvent.click(row('Main 1'));
    const lampPane = screen.getByRole('region', { name: 'Lamp' });
    expect(within(lampPane).getAllByText(/is also used by Main ABS/)).toHaveLength(1);
    const own = within(lampPane).getByRole('button', { name: /^#8 H2-L/ });
    expect(own).toHaveTextContent('Also used by Main ABS');
    expect(own).toHaveAccessibleName('#8 H2-L: This block, in conflict: also used by Main ABS');
    expect(within(row('Main 1')).getByText('warning')).toBeInTheDocument();
  });

  it("names another facility's lamp by that facility's signal type, in the warning and the pin map", async () => {
    facilitiesStore.hydrateBaseline([{
      facilityId: 'f-1', templateId: 'automatic-block-signals', name: 'East Signals', slotBindings: {},
      blockSignals: { settings: { signalType: 'positionLight' }, signals: [{ signalId: 'sig-p', name: 'B1 East' }] },
    } as never]);
    const claimant: PinClaimant = { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'East Signals' }, partId: 'sig-p', lamp: 'stop' };
    mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [{ ...CLASH, claimant }] }, 1);
    const facts = wiringFacts({ 8: { kind: 'directLamp', row: 8, facility: { facilityId: 'p-1', name: 'Fascia' } } });
    facts.boards[0].pins[7].claimants.push(claimant);
    await openSavedOnWiring(facts);
    await fireEvent.click(row('Main 1'));
    const lampPane = screen.getByRole('region', { name: 'Lamp' });
    const named = 'B1 East · Horizontal row (East Signals)';
    expect(within(lampPane).getByText(`Pin #8 is also used by ${named}`)).toBeInTheDocument();
    expect(within(lampPane).getByRole('button', { name: /^#8 H2-L/ })).toHaveAccessibleName(`#8 H2-L: This block, in conflict: also used by ${named}`);
    facilitiesStore.reset();
  });

  it('drops the pin-clash warning, in the lamp pane and on the row, when the block moves to a free pin', async () => {
    mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [CLASH] }, 1);
    await openSavedOnWiring();
    await fireEvent.click(row('Main 1'));
    const lampPane = screen.getByRole('region', { name: 'Lamp' });
    expect(within(lampPane).getByText(/is also used by Main ABS/)).toBeInTheDocument();
    expect(within(row('Main 1')).getByText('warning')).toBeInTheDocument();

    await fireEvent.click(within(lampPane).getByRole('button', { name: /^#7 /, hidden: true }));

    expect(within(lampPane).queryByText(/is also used by/)).toBeNull();
    expect(within(row('Main 1')).queryByText('warning')).toBeNull();
  });

  it('brings the pin-clash warning back when the block returns to the clashing pin', async () => {
    mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [CLASH] }, 1);
    await openSavedOnWiring();
    await fireEvent.click(row('Main 1'));
    const lampPane = screen.getByRole('region', { name: 'Lamp' });
    await fireEvent.click(within(lampPane).getByRole('button', { name: /^#7 /, hidden: true }));
    await fireEvent.click(within(lampPane).getByRole('button', { name: /^#8 /, hidden: true }));
    expect(within(lampPane).getByText(/is also used by Main ABS/)).toBeInTheDocument();
  });
});
