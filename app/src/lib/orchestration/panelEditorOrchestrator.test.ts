import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ComposePanelRequest, ComposePanelResponse, PanelWiringFacts } from '$lib/api/panels';
import type { PinClaimant } from '$lib/api/signaling';

const panelWiringFactsMock = vi.fn<(nodeKeys?: string[], release?: unknown[]) => Promise<PanelWiringFacts>>();
const composePanelMock = vi.fn<(request: ComposePanelRequest) => Promise<ComposePanelResponse>>(async () => ({ edits: [], assignments: [], issues: [] }));
vi.mock('$lib/api/panels', () => ({ panelWiringFacts: panelWiringFactsMock, composePanel: composePanelMock }));

const createPanelFacilityMock = vi.fn();
const updatePanelFacilityMock = vi.fn();
const getFacilityEditSeedMock = vi.fn();
vi.mock('$lib/api/facilitySeed', () => ({ getFacilityEditSeed: getFacilityEditSeedMock }));
const syncDraftsMock = vi.fn(async () => undefined);
vi.mock('$lib/orchestration/facilityOrchestrator', () => ({
  createPanelFacility: createPanelFacilityMock,
  updatePanelFacility: updatePanelFacilityMock,
  syncDraftsForComposition: syncDraftsMock,
  runFacilityCheck: async (compose: () => Promise<{ issues: unknown[]; edits: unknown[] }>, isCurrent: () => boolean) => {
    await syncDraftsMock();
    const response = await compose();
    return isCurrent() ? response : null;
  },
}));

const { facilitiesStore } = await import('$lib/stores/facilities.svelte');
const { panelEditorStore: store } = await import('$lib/stores/panelEditor.svelte');
const { panelEditorActions: actions, panelEditorOrchestrator } = await import('$lib/orchestration/panelEditorOrchestrator');
const panelEditorOrchestratorStartEdit = (id: string) => panelEditorOrchestrator.startEdit(id);

const NODE = '050101010101';

function facts(owners: Record<number, PinClaimant> = {}): PanelWiringFacts {
  return {
    boards: [{
      nodeKey: NODE,
      pins: [8, 9, 10].map((output) => ({
        output,
        label: `#${output} H3-G`,
        group: 'H3',
        claimants: owners[output] ? [owners[output]] : [],
      })),
    }],
    issues: [],
    releaseIssues: [],
  };
}

async function openOnWiring(owners: Record<number, PinClaimant> = {}) {
  panelWiringFactsMock.mockResolvedValue(facts(owners));
  actions.startPanelEditor('Panel');
  await actions.addBlock({ blockId: 'block:a', name: 'Block A' });
  await actions.addBlock({ blockId: 'block:b', name: 'Block B' });
  await actions.goTo('wiring');
  const [a, b] = store.entries;
  return { a, b };
}

describe('panelEditorOrchestrator direct editing intents', () => {
  beforeEach(() => store.reset());

  it('exposes arbitrary entry reorder through orchestrator and action intents', () => {
    actions.startPanelEditor('Panel');
    actions.addBlocks([
      { blockId: 'block:a', name: 'Block A' },
      { blockId: 'block:b', name: 'Block B' },
      { blockId: 'block:c', name: 'Block C' },
    ]);
    const [a, b, c] = store.entries;
    actions.moveEntryTo(a.entryId, 2);
    expect(store.entries.map((entry) => entry.entryId)).toEqual([b.entryId, c.entryId, a.entryId]);
    panelEditorOrchestrator.moveEntryTo(a.entryId, 0);
    expect(store.entries.map((entry) => entry.entryId)).toEqual([a.entryId, b.entryId, c.entryId]);
  });

  it('adds unique blocks, moves them within bounds, and sets or clears lit-when overrides', () => {
    actions.startPanelEditor('Panel');
    const a = { blockId: 'block:a', name: 'Block A' };
    const b = { blockId: 'block:b', name: 'Block B' };
    actions.addBlock(a);
    actions.addBlocks([a, b, b]);
    const [first, second] = store.entries;
    expect(store.entries.map((entry) => entry.blockId)).toEqual(['block:a', 'block:b']);
    actions.moveEntry(first.entryId, -1);
    actions.moveEntry(second.entryId, 1);
    expect(store.entries.map((entry) => entry.entryId)).toEqual([first.entryId, second.entryId]);
    actions.moveEntry(second.entryId, -1);
    expect(store.entries.map((entry) => entry.entryId)).toEqual([second.entryId, first.entryId]);
    actions.setLitWhen('clear');
    actions.setEntryLitWhen(first.entryId, 'occupied');
    expect(store.litWhen).toBe('clear');
    expect(store.entries.find((entry) => entry.entryId === first.entryId)?.litWhen).toBe('occupied');
    actions.setEntryLitWhen(first.entryId, undefined);
    expect(store.entries.find((entry) => entry.entryId === first.entryId)).not.toHaveProperty('litWhen');
  });
});

describe('panelEditorOrchestrator wiring step', () => {
  beforeEach(() => {
    store.reset();
    panelWiringFactsMock.mockReset();
    createPanelFacilityMock.mockReset();
    syncDraftsMock.mockClear();
  });

  it('loads wiring facts once after syncing drafts and defaults to the first board', async () => {
    await openOnWiring();
    await actions.goTo('blocks');
    await actions.goTo('wiring');
    expect(panelWiringFactsMock).toHaveBeenCalledTimes(1);
    expect(syncDraftsMock).toHaveBeenCalled();
    expect(store.boardNodeKey).toBe(NODE);
  });

  it('a free pin seats the selected entry; its own pin clears it', async () => {
    const { a } = await openOnWiring();
    actions.selectEntry(a.entryId);
    actions.pinClick(NODE, 8);
    expect(store.lampFor(a.entryId)).toEqual({ nodeKey: NODE, output: 8 });
    actions.pinClick(NODE, 8);
    expect(store.lampFor(a.entryId)).toBeNull();
  });

  it('a pin another entry holds is refused: nothing moves and there is no message', async () => {
    const { a, b } = await openOnWiring();
    actions.selectEntry(a.entryId);
    actions.pinClick(NODE, 9);
    actions.selectEntry(b.entryId);
    actions.pinClick(NODE, 9);
    expect(store.lampFor(b.entryId)).toBeNull();
    expect(store.lampFor(a.entryId)).toEqual({ nodeKey: NODE, output: 9 });
    expect(store.message).toBeUndefined();
  });

  it('a pin owned by another facility or panel is not choosable', async () => {
    const { a } = await openOnWiring({
      8: { kind: 'mast', mast: 1, facility: { facilityId: 'f1', name: 'Signals' } },
      9: { kind: 'directLamp', row: 2, facility: { facilityId: 'other', name: 'Other panel' } },
    });
    actions.selectEntry(a.entryId);
    actions.pinClick(NODE, 8);
    actions.pinClick(NODE, 9);
    expect(store.lampFor(a.entryId)).toBeNull();
  });

  it('an outside-owned pin does not seat; it offers the release with the Lamp Description', async () => {
    const { a } = await openOnWiring({ 10: { kind: 'directLamp', row: 4, description: 'Yard lamp' } });
    actions.selectEntry(a.entryId);
    actions.pinClick(NODE, 10);
    expect(store.lampFor(a.entryId)).toBeNull();
    expect(store.pendingRelease).toEqual({
      owner: { nodeKey: NODE, owner: 'Direct lamp 4' },
      nodeKey: NODE,
      output: 10,
      description: 'Yard lamp',
    });
    actions.pinClick(NODE, 8);
    expect(store.pendingRelease).toBeNull();
  });

  it('confirming a release seats the lamp, re-reads facts with the release, and Done passes it on', async () => {
    const { a } = await openOnWiring({ 10: { kind: 'directLamp', row: 4, description: 'Yard lamp' } });
    actions.selectEntry(a.entryId);
    actions.pinClick(NODE, 10);
    panelWiringFactsMock.mockResolvedValue({ ...facts(), releaseIssues: [{ nodeKey: NODE, detail: 'gone' }] });
    await panelEditorOrchestrator.confirmRelease();
    const released = [{ nodeKey: NODE, owner: 'Direct lamp 4' }];
    expect(store.lampFor(a.entryId)).toEqual({ nodeKey: NODE, output: 10 });
    expect(store.pendingRelease).toBeNull();
    expect(panelWiringFactsMock).toHaveBeenLastCalledWith(undefined, released);
    expect(store.boards[0].pins.find((p) => p.output === 10)?.claimants).toEqual([]);
    expect(store.releaseIssues).toEqual([{ nodeKey: NODE, detail: 'gone' }]);
    createPanelFacilityMock.mockResolvedValue({ ok: true });
    await actions.finish();
    expect(createPanelFacilityMock.mock.calls[0][0].release).toEqual(released);
  });

  it('changing board leaves the existing lamp until a pin is clicked', async () => {
    const { a } = await openOnWiring();
    actions.selectEntry(a.entryId);
    actions.pinClick(NODE, 8);
    actions.chooseBoard('050101010102');
    expect(store.boardNodeKey).toBe('050101010102');
    expect(store.lampFor(a.entryId)).toEqual({ nodeKey: NODE, output: 8 });
  });

  it('pinClick without a selected entry does nothing', async () => {
    await openOnWiring();
    actions.pinClick(NODE, 8);
    expect(store.entries.every((e) => !e.lamp)).toBe(true);
  });
});

describe('panelEditorOrchestrator finish and cancel', () => {
  beforeEach(() => {
    store.reset();
    panelWiringFactsMock.mockReset();
    createPanelFacilityMock.mockReset();
  });

  it('Done creates the facility with entries in order and lamps only for wired entries, then closes', async () => {
    const { a } = await openOnWiring();
    actions.selectEntry(a.entryId);
    actions.pinClick(NODE, 8);
    const facilityId = store.facilityId;
    createPanelFacilityMock.mockResolvedValue({ ok: true });
    await actions.finish();
    const args = createPanelFacilityMock.mock.calls[0][0];
    expect(args.facilityId).toBe(facilityId);
    expect(args.name).toBe('Panel');
    expect(args.record).toEqual({
      litWhen: 'occupied',
      entries: [
        { entryId: store.entries[0]?.entryId ?? a.entryId, blockId: 'block:a' },
        { entryId: expect.any(String), blockId: 'block:b' },
      ],
    });
    expect(args.lamps).toEqual([{ entryId: a.entryId, nodeKey: NODE, output: 8, name: 'Block A' }]);
    expect(store.open).toBe(false);
  });

  it('Done on create sends the panel setting and only explicit entry overrides', async () => {
    const { a, b } = await openOnWiring();
    actions.setLitWhen('clear');
    actions.setEntryLitWhen(a.entryId, 'occupied');
    createPanelFacilityMock.mockResolvedValue({ ok: true });
    await actions.finish();
    expect(createPanelFacilityMock.mock.calls[0][0].record).toEqual({
      litWhen: 'clear',
      entries: [
        { entryId: a.entryId, blockId: 'block:a', litWhen: 'occupied' },
        { entryId: b.entryId, blockId: 'block:b' },
      ],
    });
  });

  it('compose issues keep the editor open with the error text', async () => {
    await openOnWiring();
    createPanelFacilityMock.mockResolvedValue({
      ok: false,
      issues: [{ code: 'pinOwnedElsewhere', entryId: 'x', nodeKey: NODE, output: 8, detail: 'Pin 8 is taken.' }],
    });
    await actions.finish();
    expect(store.open).toBe(true);
    expect(store.finishError).toBe('Pin 8 is taken.');
  });

  it('Cancel stages nothing and a late Done result is discarded', async () => {
    await openOnWiring();
    let resolve!: (v: unknown) => void;
    createPanelFacilityMock.mockReturnValue(new Promise((r) => { resolve = r; }));
    const pending = actions.finish();
    actions.cancel();
    resolve({ ok: false, issues: [{ code: 'pinOwnedElsewhere', entryId: 'x', nodeKey: NODE, output: 8, detail: 'late' }] });
    await pending;
    expect(store.open).toBe(false);
    expect(store.finishError).toBeNull();
    expect(createPanelFacilityMock).toHaveBeenCalledTimes(1);
  });
});

describe('panelEditorOrchestrator empty panel', () => {
  beforeEach(() => {
    store.reset();
    panelWiringFactsMock.mockReset();
    createPanelFacilityMock.mockReset();
  });

  it('Done with no blocks creates an empty panel with no lamps', async () => {
    actions.startPanelEditor('Empty');
    createPanelFacilityMock.mockResolvedValue({ ok: true });
    await actions.finish();
    const args = createPanelFacilityMock.mock.calls[0][0];
    expect(args.record).toEqual({ litWhen: 'occupied', entries: [] });
    expect(args.lamps).toEqual([]);
    expect(store.open).toBe(false);
  });

  it('Wiring is reachable with no blocks and loads its facts', async () => {
    panelWiringFactsMock.mockResolvedValue(facts());
    actions.startPanelEditor('Empty');
    await actions.goTo('wiring');
    expect(store.step).toBe('wiring');
    expect(store.boards).toHaveLength(1);
  });
});

describe('panelEditorOrchestrator edit', () => {
  const SAVED = 'fac-saved';

  beforeEach(() => {
    store.reset();
    panelWiringFactsMock.mockReset();
    createPanelFacilityMock.mockReset();
    updatePanelFacilityMock.mockReset();
    facilitiesStore.hydrateBaseline([
      {
        facilityId: SAVED,
        templateId: 'panel',
        name: 'Saved panel',
        slotBindings: {},
        panel: {
          litWhen: 'occupied',
          entries: [
            { entryId: 'e1', blockId: 'block:a', lampChannelId: 'l1' },
            { entryId: 'e2', blockId: 'block:b', lampChannelId: 'l2' },
          ],
        },
      },
    ]);
    getFacilityEditSeedMock.mockReset();
    getFacilityEditSeedMock.mockResolvedValue({
      kind: 'panel',
      entries: [
        { entryId: 'e1', blockId: 'block:a', blockName: 'Block A', lamp: { nodeKey: NODE, output: 9 } },
        { entryId: 'e2', blockId: 'block:b', blockName: 'Block B' },
      ],
    });
  });

  it('Edit opens with both steps filled from the backend seed; a row with no pin opens with no lamp', async () => {
    await panelEditorOrchestratorStartEdit(SAVED);
    expect(syncDraftsMock).toHaveBeenCalled();
    expect(getFacilityEditSeedMock).toHaveBeenCalledWith(SAVED);
    expect(store.mode).toBe('edit');
    expect(store.facilityId).toBe(SAVED);
    expect(store.name).toBe('Saved panel');
    expect(store.step).toBe('blocks');
    expect(store.entries.map((e) => [e.entryId, e.blockName])).toEqual([['e1', 'Block A'], ['e2', 'Block B']]);
    expect(store.lampFor('e1')).toEqual({ nodeKey: NODE, output: 9 });
    expect(store.lampFor('e2')).toBeNull();
  });

  it('Edit runs the Done check on open, so the Wiring step shows a clash before it is opened (S8e F14)', async () => {
    panelWiringFactsMock.mockResolvedValue(facts());
    const issue = { code: 'pinOwnedElsewhere' as const, entryId: 'e1', nodeKey: NODE, output: 9, detail: 'Pin 9 is used by Main ABS.' };
    composePanelMock.mockReset();
    composePanelMock.mockResolvedValue({ edits: [], assignments: [], issues: [issue] });
    await panelEditorOrchestratorStartEdit(SAVED);
    expect(store.step).toBe('blocks');
    expect(composePanelMock).toHaveBeenCalledTimes(1);
    expect(store.issues).toEqual([issue]);
    expect(store.stepBar.blocked).toBe(1);
    await actions.goTo('wiring');
    expect(panelWiringFactsMock).toHaveBeenCalledTimes(1);
  });

  it('follows saved entries to their boards before and after wiring facts arrive without staging changes', async () => {
    const otherNode = '050101010102';
    getFacilityEditSeedMock.mockResolvedValue({
      kind: 'panel',
      entries: [
        { entryId: 'e1', blockId: 'block:a', blockName: 'Block A', lamp: { nodeKey: NODE, output: 9 } },
        { entryId: 'e2', blockId: 'block:b', blockName: 'Block B', lamp: { nodeKey: otherNode, output: 10 } },
      ],
    });
    let resolveFacts!: (value: PanelWiringFacts) => void;
    panelWiringFactsMock.mockReturnValue(new Promise((resolve) => { resolveFacts = resolve; }));
    // Facts load when the editor opens (S8e F14); Next: Wiring waits on that same load.
    const opening = actions.startPanelEdit(SAVED);
    await vi.waitFor(() => expect(panelWiringFactsMock).toHaveBeenCalledTimes(1));
    const entries = JSON.parse(JSON.stringify(store.entries));
    const deltas = JSON.parse(JSON.stringify(facilitiesStore.collectDeltas()));
    const loading = actions.goTo('wiring');

    actions.selectEntry('e2');
    expect(store.boardNodeKey).toBe(otherNode);
    expect(store.factsLoaded).toBe(false);
    resolveFacts({
      ...facts(),
      boards: [...facts().boards, { ...facts().boards[0], nodeKey: otherNode }],
    });
    await opening;
    await loading;
    expect(store.boardNodeKey).toBe(otherNode);
    actions.selectEntry('e1');
    expect(store.boardNodeKey).toBe(NODE);
    actions.selectEntry('e2');
    expect(store.boardNodeKey).toBe(otherNode);
    await actions.goTo('blocks');
    await actions.goTo('wiring');
    expect(panelWiringFactsMock).toHaveBeenCalledTimes(1);
    expect(store.entries).toEqual(entries);
    expect(facilitiesStore.collectDeltas()).toEqual(deltas);
    expect(store.releases).toEqual([]);
    expect(createPanelFacilityMock).not.toHaveBeenCalled();
    expect(updatePanelFacilityMock).not.toHaveBeenCalled();
  });

  it('matches saved entry overrides by entryId even when effective entries are reordered', async () => {
    facilitiesStore.hydrateBaseline([{
      facilityId: SAVED, templateId: 'panel', name: 'Saved panel', slotBindings: {},
      panel: { litWhen: 'clear', entries: [
        { entryId: 'e1', blockId: 'block:a', litWhen: 'occupied' },
        { entryId: 'e2', blockId: 'block:b' },
      ] },
    }]);
    getFacilityEditSeedMock.mockResolvedValue({
      kind: 'panel',
      entries: [
        { entryId: 'e2', blockId: 'block:b', blockName: 'Block B' },
        { entryId: 'e1', blockId: 'block:a', blockName: 'Block A', litWhen: 'occupied' },
      ],
    });
    await actions.startPanelEdit(SAVED);
    expect(store.entries.map((entry) => entry.entryId)).toEqual(['e2', 'e1']);
    expect(store.entries[0]).not.toHaveProperty('litWhen');
    expect(store.entries[1].litWhen).toBe('occupied');
    updatePanelFacilityMock.mockResolvedValue({ ok: true });
    await actions.finish();
    expect(updatePanelFacilityMock.mock.calls[0][0].record).toEqual({
      litWhen: 'clear', entries: [
        { entryId: 'e2', blockId: 'block:b' },
        { entryId: 'e1', blockId: 'block:a', litWhen: 'occupied' },
      ],
    });
    expect(createPanelFacilityMock).not.toHaveBeenCalled();
  });

  it('Done in edit mode updates the facility with the same id and never creates', async () => {
    await panelEditorOrchestratorStartEdit(SAVED);
    updatePanelFacilityMock.mockResolvedValue({ ok: true });
    await actions.finish();
    expect(createPanelFacilityMock).not.toHaveBeenCalled();
    const args = updatePanelFacilityMock.mock.calls[0][0];
    expect(args.facilityId).toBe(SAVED);
    expect(args.name).toBe('Saved panel');
    expect(args.record).toEqual({
      litWhen: 'occupied',
      entries: [{ entryId: 'e1', blockId: 'block:a' }, { entryId: 'e2', blockId: 'block:b' }],
    });
    expect(args.lamps).toEqual([{ entryId: 'e1', nodeKey: NODE, output: 9, name: 'Block A' }]);
    expect(store.open).toBe(false);
  });

  it('Cancel while the seed is in flight leaves the editor closed', async () => {
    let resolveSeed!: (value: unknown) => void;
    getFacilityEditSeedMock.mockReturnValue(new Promise((resolve) => { resolveSeed = resolve; }));
    const opening = panelEditorOrchestratorStartEdit(SAVED);
    await vi.waitFor(() => expect(getFacilityEditSeedMock).toHaveBeenCalled());
    actions.cancel();
    resolveSeed({ kind: 'panel', entries: [{ entryId: 'e1', blockId: 'block:a', blockName: 'Block A' }] });
    await opening;
    expect(store.open).toBe(false);
    expect(store.entries).toEqual([]);
  });

  it('Cancel in edit mode calls no facility function and leaves the saved panel unchanged', async () => {
    await panelEditorOrchestratorStartEdit(SAVED);
    actions.cancel();
    expect(store.open).toBe(false);
    expect(createPanelFacilityMock).not.toHaveBeenCalled();
    expect(updatePanelFacilityMock).not.toHaveBeenCalled();
    expect(facilitiesStore.facilities.find((f) => f.facilityId === SAVED)?.panel?.entries).toHaveLength(2);
  });
});

describe('panelEditorOrchestrator live check (Spec 022 / S8c)', () => {
  const issue = { code: 'pinOwnedElsewhere' as const, entryId: 'e', nodeKey: NODE, output: 8, detail: 'Pin 8 is used by Main ABS.' };
  const edit = { nodeKey: NODE, space: 253, address: 16, path: 'p', value: { type: 'int' as const, value: 3 } };

  beforeEach(() => {
    store.reset();
    panelWiringFactsMock.mockReset();
    composePanelMock.mockReset();
    composePanelMock.mockResolvedValue({ edits: [], assignments: [], issues: [] });
  });

  it('runs the Done check when the wiring step opens, and keeps its issues and edits', async () => {
    composePanelMock.mockResolvedValue({ edits: [edit], assignments: [], issues: [issue] });
    const { a } = await openOnWiring();
    expect(composePanelMock).toHaveBeenCalledTimes(1);
    expect(composePanelMock.mock.calls[0][0]).toMatchObject({
      facilityId: store.facilityId,
      record: { litWhen: 'occupied', entries: [{ entryId: a.entryId, blockId: 'block:a' }, { blockId: 'block:b' }] },
      lamps: [],
    });
    expect(store.issues).toEqual([issue]);
    expect(store.checkEdits).toEqual([edit]);
    expect(store.canFinish).toBe(false);
  });

  it('re-runs the check with the lamp after a pin click, and the newest answer wins', async () => {
    const { a } = await openOnWiring();
    actions.selectEntry(a.entryId);
    composePanelMock.mockResolvedValueOnce({ edits: [], assignments: [], issues: [issue] });
    actions.pinClick(NODE, 8);
    await vi.waitFor(() => expect(composePanelMock).toHaveBeenCalledTimes(2));
    expect(composePanelMock.mock.lastCall![0].lamps).toEqual([{ entryId: a.entryId, nodeKey: NODE, output: 8, name: 'Block A' }]);
    await vi.waitFor(() => expect(store.issues).toEqual([issue]));

    actions.pinClick(NODE, 8);
    await vi.waitFor(() => expect(store.issues).toEqual([]));
    expect(composePanelMock.mock.lastCall![0].lamps).toEqual([]);
  });

  it('re-runs the check after a release, an entry removal, and a lit-when change', async () => {
    const { a, b } = await openOnWiring({ 10: { kind: 'directLamp', row: 4, description: 'Yard lamp' } });
    actions.selectEntry(a.entryId);
    actions.pinClick(NODE, 10);
    composePanelMock.mockClear();
    panelWiringFactsMock.mockResolvedValue(facts());
    await panelEditorOrchestrator.confirmRelease();
    await vi.waitFor(() => expect(composePanelMock).toHaveBeenCalledTimes(1));
    expect(composePanelMock.mock.lastCall![0].release).toEqual([{ nodeKey: NODE, owner: 'Direct lamp 4' }]);

    actions.setLitWhen('clear');
    await vi.waitFor(() => expect(composePanelMock).toHaveBeenCalledTimes(2));
    actions.removeEntry(b.entryId);
    await vi.waitFor(() => expect(composePanelMock).toHaveBeenCalledTimes(3));
    expect(composePanelMock.mock.lastCall![0].record.entries).toHaveLength(1);
  });

  it('keeps no check before the wiring facts are loaded', async () => {
    actions.startPanelEditor('Panel');
    actions.addBlock({ blockId: 'block:a', name: 'Block A' });
    actions.setLitWhen('clear');
    await Promise.resolve();
    expect(composePanelMock).not.toHaveBeenCalled();
  });

  it('a pin the selected entry holds clears even when the board also names another owner first', async () => {
    const { a } = await openOnWiring({ 8: { kind: 'mast', mast: 1, facility: { facilityId: 'f1', name: 'Main ABS' } } });
    actions.selectEntry(a.entryId);
    store.seatLamp(a.entryId, NODE, 8);
    actions.pinClick(NODE, 8);
    expect(store.lampFor(a.entryId)).toBeNull();
  });
});