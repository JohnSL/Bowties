import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import type { PanelWiringFacts } from '$lib/api/panels';
import { wiringFacts } from './panelEditorTestSupport';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';

const panelWiringFactsMock = vi.fn<(nodeKeys?: string[]) => Promise<PanelWiringFacts>>();
vi.mock('$lib/api/panels', () => ({ panelWiringFacts: panelWiringFactsMock }));
const createPanelFacilityMock = vi.fn();
const runFacilityCheckMock = vi.fn(async () => ({ issues: [], edits: [] }));
vi.mock('$lib/orchestration/facilityOrchestrator', () => ({
  createPanelFacility: createPanelFacilityMock,
  syncDraftsForComposition: vi.fn(async () => undefined),
  runFacilityCheck: runFacilityCheckMock,
}));

const { default: PanelEditor } = await import('./PanelEditor.svelte');
const { panelEditorStore } = await import('$lib/stores/panelEditor.svelte');
const { panelEditorActions } = await import('$lib/orchestration/panelEditorOrchestrator');

const DETECTED = [
  { blockId: 'block:a', name: 'Main 1', facilities: [] },
  { blockId: 'block:b', name: 'Main 2', facilities: [] },
];

function openEditor(name = 'Eagle Creek fascia') {
  panelEditorActions.startPanelEditor(name);
  return render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
}

describe('PanelEditor shell', () => {
  beforeEach(() => {
    panelEditorStore.reset();
    panelWiringFactsMock.mockReset();
    panelWiringFactsMock.mockResolvedValue(wiringFacts());
    createPanelFacilityMock.mockReset();
  });

  it('opens titled with the panel name on an empty Blocks step with guidance', () => {
    openEditor();
    expect(screen.getByRole('dialog', { name: 'Eagle Creek fascia' })).toBeInTheDocument();
    const stepper = screen.getByRole('list', { name: 'Panel steps' });
    expect(within(stepper).getByRole('button', { name: /1\s*Blocks\s*no blocks yet/ })).toHaveAttribute('aria-current', 'step');
    expect(within(stepper).getByRole('button', { name: /2\s*Wiring\s*—/ })).toBeInTheDocument();
    expect(screen.getByText('No blocks on this panel yet')).toBeInTheDocument();
    expect(screen.queryByText('Nothing is created until Done on Wiring.')).not.toBeInTheDocument();
  });

  it('keeps the footer to buttons only and shows the Done failure as an alert in the body', async () => {
    openEditor();
    panelEditorStore.setFinishError('Pin 8 is taken.');
    const footer = document.querySelector('.fluent-dialog-footer') as HTMLElement;
    const body = document.querySelector('.fluent-dialog-body') as HTMLElement;
    expect(footer.textContent?.replace(/\s+/g, ' ').trim()).toBe('Cancel Next: Wiring');
    expect(within(footer).queryByRole('alert')).not.toBeInTheDocument();
    expect(await within(body).findByRole('alert')).toHaveTextContent('Pin 8 is taken.');
  });

  it('notes unwired blocks in the body on Wiring only, never on Blocks or in the footer', async () => {
    panelEditorActions.startPanelEditor('Fascia');
    for (const block of DETECTED) panelEditorActions.addBlock(block);
    render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
    const note = '2 blocks without a lamp. Done saves the panel as Incomplete.';
    expect(screen.queryByText(note)).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
    const body = document.querySelector('.fluent-dialog-body') as HTMLElement;
    const footer = document.querySelector('.fluent-dialog-footer') as HTMLElement;
    expect(within(body).getByText(note)).toBeInTheDocument();
    expect(within(footer).queryByText(note)).not.toBeInTheDocument();
  });

  it('disables Done on Wiring while the live check has issues, and enables it when they clear', async () => {
    panelEditorActions.startPanelEditor('Fascia');
    panelEditorActions.addBlock(DETECTED[0]);
    render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
    runFacilityCheckMock.mockClear();
    await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
    // Let the Wiring step's own check settle before injecting issues, so it cannot clear them.
    await vi.waitFor(() => expect(runFacilityCheckMock).toHaveBeenCalled());
    await runFacilityCheckMock.mock.results[0].value;
    await tick();
    expect(screen.getByRole('button', { name: 'Done' })).toBeEnabled();
    const [entry] = panelEditorStore.entries;
    panelEditorStore.acceptCheck([{ code: 'duplicatePin', entryId: entry.entryId, nodeKey: '050101010101', output: 8, detail: 'x' }], []);
    await vi.waitFor(() => expect(screen.getByRole('button', { name: 'Done' })).toBeDisabled());
    panelEditorStore.clearCheck();
    await vi.waitFor(() => expect(screen.getByRole('button', { name: 'Done' })).toBeEnabled());
  });

  it('says "N blocked" with the attention mark on the Wiring step while a block is blocked, as the ABS stepper does', async () => {
    panelEditorActions.startPanelEditor('Fascia');
    panelEditorActions.addBlock(DETECTED[0]);
    const [entry] = panelEditorStore.entries;
    panelEditorStore.seatLamp(entry.entryId, '050101010101', 8);
    render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
    const step = screen.getByRole('button', { name: /^2Wiring/ });
    expect(step).toHaveTextContent('all wired');
    expect(step.querySelector('[data-testid="attention-mark"]')).toBeNull();
    panelEditorStore.acceptCheck([{ code: 'duplicatePin', entryId: entry.entryId, nodeKey: '050101010101', output: 8, detail: 'x' }], []);
    await vi.waitFor(() => expect(step).toHaveTextContent('1 blocked'));
    expect(step).not.toHaveTextContent('all wired');
    expect(step).toHaveTextContent(', needs attention');
    expect(step.querySelector('[data-testid="attention-mark"]')).not.toBeNull();
  });

  it('shows the facility\'s warnings only when editing a saved panel', async () => {
    const clash = { facilityId: 'p-1', entryId: 'e1', nodeKey: '050101010101', pin: 8, claimant: { kind: 'directLamp' as const, row: 2, facility: { facilityId: 'p-1', name: 'Mine' } } };
    mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [clash] }, 1);
    panelEditorActions.startPanelEditor('Fascia');
    render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
    expect(screen.queryByText(/is also used by/)).not.toBeInTheDocument();
    panelEditorStore.startEdit({ facilityId: 'p-1', name: 'Fascia', litWhen: 'occupied', entries: [] });
    expect(await screen.findByText('Pin #8 is also used by Mine')).toBeInTheDocument();
    mismatchesStore.reset();
  });
  it('Cancel discards the editor and creates nothing', async () => {
    openEditor();
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(panelEditorStore.open).toBe(false);
    expect(createPanelFacilityMock).not.toHaveBeenCalled();
  });

  describe('warning placement (Spec 022 / S8c T10)', () => {
    const NODE = '050101010101';
    const drift = {
      nodeKey: NODE, path: 'seg:0/elem:0', space: 253, offset: '0x00000010', elementPath: null,
      kind: 'valueBreaksRule' as const, effectiveValue: '8', rule: { kind: 'fixed' as const, value: '10' },
      owner: { kind: 'facility' as const, facilityId: 'p-1', name: 'Fascia', partId: 'e1', role: { kind: 'panelLamp' as const, field: 'pin' as const } },
      restoreValue: '10', resolutions: ['restore' as const, 'changeSetup' as const, 'leave' as const], explanations: [],
    };
    const startEdit = () => {
      panelEditorStore.startEdit({
        facilityId: 'p-1', name: 'Fascia', litWhen: 'occupied',
        entries: [{ entryId: 'e1', blockId: 'block:a', blockName: 'Main 1' }],
      });
    };

    it("keeps a block's warning out of the top block; only a warning about no part stays there", async () => {
      mismatchesStore.replace({
        mismatches: [drift], pinClashes: [],
        unchecked: [{ facilityId: 'p-1', name: 'Fascia', nodeKeys: [NODE], reason: 'signalWiringMissing', detail: 'no wiring saved' }],
      }, 1);
      panelEditorActions.startPanelEditor('Fascia');
      render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
      startEdit();
      expect(await screen.findByText(/Bowties couldn't check this facility against the board/)).toBeInTheDocument();
      expect(screen.queryByText(/the saved setting is/)).not.toBeInTheDocument();
      mismatchesStore.reset();
    });

    it('lists the board values Done changes back beside the Done button', async () => {
      mismatchesStore.replace({ mismatches: [drift], unchecked: [], pinClashes: [] }, 1);
      panelWiringFactsMock.mockResolvedValue(wiringFacts());
      panelEditorActions.startPanelEditor('Fascia');
      render(PanelEditor, { props: { view: panelEditorStore, actions: panelEditorActions, detectedBlocks: DETECTED } });
      startEdit();
      panelEditorStore.acceptCheck([], [{ nodeKey: NODE, space: 253, address: 16, path: 'p', value: { type: 'int', value: 10 } }]);
      await fireEvent.click(screen.getByRole('button', { name: 'Next: Wiring' }));
      const actions = screen.getByTestId('dialog-actions-trailing');
      expect(within(actions).getByRole('list', { name: 'Done changes these board values back' })).toBeInTheDocument();
      expect(within(actions).getByRole('button', { name: 'Done' })).toBeInTheDocument();
      mismatchesStore.reset();
    });
  });
});
