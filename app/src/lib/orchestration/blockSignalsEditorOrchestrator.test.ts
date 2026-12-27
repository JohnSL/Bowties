import { beforeEach, describe, expect, it, vi } from 'vitest';
import type {
  BlockSignalsPreview,
  BlockSignalsPreviewRequest,
  ComposeBlockSignalsRequest,
  ComposeBlockSignalsResponse,
  SignalOutputHost,
} from '$lib/api/signaling';
import { LAMP_SETS } from '$lib/components/BlockSignals/editorTestSupport';

const previewBlockSignalsMock = vi.fn<(request: BlockSignalsPreviewRequest) => Promise<BlockSignalsPreview>>();

vi.mock('$lib/api/behaviorTemplates', () => ({
  listBehaviorTemplates: async () => [
    {
      templateId: 'automatic-block-signals',
      displayName: 'Automatic Block Signals',
      slots: [{ label: 'signals', displayLabel: 'signals', kind: 'consumer', requiredRole: 'signal-indication', minChannels: 0, maxChannels: null }],
      mapping: [],
    },
  ],
}));
vi.mock('$lib/api/facilities', () => ({ listFacilities: async () => [] }));
vi.mock('$lib/api/channels', () => ({ listChannels: async () => [] }));
vi.mock('$lib/api/layout', () => ({
  syncLayoutDrafts: vi.fn(async () => undefined),
  clearLayoutDrafts: vi.fn(async () => undefined),
}));

const getFacilityEditSeedMock = vi.fn();
vi.mock('$lib/api/facilitySeed', () => ({ getFacilityEditSeed: getFacilityEditSeedMock }));

const composeBlockSignalsMock = vi.fn<(request: ComposeBlockSignalsRequest) => Promise<ComposeBlockSignalsResponse>>();

vi.mock('$lib/api/signaling', () => ({
  previewBlockSignals: previewBlockSignalsMock,
  composeBlockSignals: composeBlockSignalsMock,
}));

const { blockSignalsEditorStore: store } = await import('$lib/stores/blockSignalsEditor.svelte');
const { syncLayoutDrafts } = await import('$lib/api/layout');
const {
  addSignaledBlock,
  addTurnout,
  blockSignalsEditorActions,
  cancelBlockSignalsEditor,
  placeLamp,
  chooseWiringNode,
  releaseAndPlaceOutput,
  finishBlockSignalsEditor,
  moveTurnout,
  navigateBlockSignalsEditor,
  removeSignaledBlock,
  removeTurnout,
  renameTurnout,
  resetBlockSignalsEditorForNewLayout,
  setBlockSignalsDirection,
  setEntranceEnd,
  setExitEnd,
  setBlockSignalsMovements,
  setFacilityName,
  setFacilitySignalSettings,
  setJoinedToPrevious,
  setSignalName,
  setSignalOverride,
  setTurnoutShape,
  startBlockSignalsEditor,
  startEditBlockSignalsEditor,
} = await import('./blockSignalsEditorOrchestrator');

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((resolvePromise) => {
    resolve = resolvePromise;
  });
  return { promise, resolve };
}

function preview(facilityName = 'Canonical'): BlockSignalsPreview {
  return {
    facilityName,
    direction: 'eastward',
    movements: 'oneDirection',
    blocks: [],
    entranceEnd: { kind: 'noPlant' },
    exitEnd: { kind: 'nothingBeyond' },
    signals: [],
    lampSets: LAMP_SETS,
    capability: { kind: 'incompletePreview', stage: 'unavailable', save: 'unavailable', apply: 'unavailable' },
    issues: [],
  };
}

const CEDAR = { blockId: 'block:cedar', name: 'Cedar Hill' };
const MILL = { blockId: 'block:mill', name: 'Mill curve' };

describe('blockSignalsEditorOrchestrator', () => {
  beforeEach(() => {
    previewBlockSignalsMock.mockReset();
    previewBlockSignalsMock.mockImplementation(async () => preview());
    resetBlockSignalsEditorForNewLayout();
  });

  it('accepts only the newest preview and discards responses after cancel', async () => {
    const obsolete = deferred<BlockSignalsPreview>();
    const current = deferred<BlockSignalsPreview>();
    const cancelled = deferred<BlockSignalsPreview>();
    previewBlockSignalsMock
      .mockReturnValueOnce(obsolete.promise)
      .mockReturnValueOnce(current.promise)
      .mockReturnValueOnce(cancelled.promise);

    startBlockSignalsEditor('Main');
    const first = addSignaledBlock(CEDAR);
    const second = addSignaledBlock(MILL);
    current.resolve(preview('current'));
    await second;
    obsolete.resolve(preview('obsolete'));
    await first;
    expect(store.preview?.facilityName).toBe('current');

    const late = setFacilitySignalSettings({ aspects: 4 });
    cancelBlockSignalsEditor();
    cancelled.resolve(preview('late'));
    await late;
    expect(store.open).toBe(false);
    expect(store.preview).toBeNull();
  });

  it('syncs unsaved config edits to the backend before requesting a preview', async () => {
    vi.mocked(syncLayoutDrafts).mockClear();
    configEditor.applyEdit(editKeyForLeaf('050101010700', 253, 99), { type: 'int', value: 7 });
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    const calls = vi.mocked(syncLayoutDrafts).mock.calls as unknown as [unknown, unknown][];
    expect(calls.at(-1)![1]).toEqual([
      { nodeKey: '050101010700', space: 253, address: 99, value: { type: 'int', value: 7 } },
    ]);
    expect(vi.mocked(syncLayoutDrafts).mock.invocationCallOrder.at(-1))
      .toBeLessThan(previewBlockSignalsMock.mock.invocationCallOrder.at(-1)!);
    configChangesStore.clearAllDrafts();
  });

  it('sends the travel-order list with joins, turnouts, ends, settings, overrides and names', async () => {
    startBlockSignalsEditor('Cedar Hill — Eastward');
    await addSignaledBlock(CEDAR);
    await addSignaledBlock(MILL);
    await setJoinedToPrevious(MILL.blockId, true);
    const turnoutId = await addTurnout(MILL.blockId);
    await setExitEnd({ kind: 'treatAsStop' });
    await setFacilitySignalSettings({ turnoutNotLined: 'restricting' });
    await setSignalOverride('signal:x', { aspects: 2, approachLighting: 'whenApproached' });
    await setSignalName('signal:x', 'Cedar home');

    const request = previewBlockSignalsMock.mock.lastCall![0];
    expect(request).toMatchObject({
      facilityName: 'Cedar Hill — Eastward',
      direction: 'eastward',
      movements: 'oneDirection',
      blocks: [
        { blockId: 'block:cedar', joinedToPrevious: false, turnouts: [] },
        { blockId: 'block:mill', joinedToPrevious: true, turnouts: [{ turnoutId, name: 'Turnout 1' }] },
      ],
      entranceEnd: { kind: 'noPlant' },
      exitEnd: { kind: 'treatAsStop' },
      settings: { aspects: 3, turnoutNotLined: 'restricting', approachLighting: 'alwaysLit', signalType: 'searchlightTwoLed' },
      signalOverrides: [{ signalId: 'signal:x', aspects: 2, approachLighting: 'whenApproached' }],
      signalNames: { 'signal:x': 'Cedar home' },
    });
    expect(request.facilityId).toMatch(/^[0-9a-f-]{36}$/i);
  });

  it('keeps the user input when a preview arrives', async () => {
    previewBlockSignalsMock.mockImplementation(async () => ({ ...preview(), blocks: [{ ...CEDAR, name: 'Canonical', joinedToPrevious: false, turnouts: [] }] }));
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);

    expect(store.blocks[0].name).toBe('Cedar Hill');
  });

  it('previews an arbitrary block reorder with its turnouts through editor actions', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    await addSignaledBlock(MILL);
    await addSignaledBlock({ blockId: 'block:pine', name: 'Pine' });
    const turnoutId = await addTurnout(CEDAR.blockId);

    await blockSignalsEditorActions.moveBlockTo(CEDAR.blockId, 2);

    expect(store.blocks.map((block) => block.blockId)).toEqual(['block:mill', 'block:pine', 'block:cedar']);
    expect(previewBlockSignalsMock.mock.lastCall![0].blocks).toEqual([
      expect.objectContaining({ blockId: 'block:mill', joinedToPrevious: false, turnouts: [] }),
      expect.objectContaining({ blockId: 'block:pine', joinedToPrevious: false, turnouts: [] }),
      expect.objectContaining({ blockId: 'block:cedar', joinedToPrevious: false, turnouts: [{ turnoutId, name: 'Turnout 1' }] }),
    ]);
  });
  it('moves a turnout within its block and on into the neighbouring block', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    await addSignaledBlock(MILL);
    const first = await addTurnout(CEDAR.blockId);
    const second = await addTurnout(CEDAR.blockId, first);

    expect(store.canMoveTurnout(first, -1)).toBe(false);
    await moveTurnout(first, 1);
    expect(store.blocks[0].turnouts.map((t) => t.turnoutId)).toEqual([second, first]);
    await moveTurnout(first, 1);
    expect(store.blocks[0].turnouts.map((t) => t.turnoutId)).toEqual([second]);
    expect(store.blocks[1].turnouts.map((t) => t.turnoutId)).toEqual([first]);
    expect(store.canMoveTurnout(first, 1)).toBe(false);
  });

  it('clears the preview when the last block is removed, without a request', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    expect(store.preview).not.toBeNull();
    const calls = previewBlockSignalsMock.mock.calls.length;

    await removeSignaledBlock(CEDAR.blockId);
    expect(store.preview).toBeNull();
    expect(previewBlockSignalsMock.mock.calls.length).toBe(calls);
  });

  it('renames a turnout and sends the new name with the next preview request', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    const turnoutId = await addTurnout(CEDAR.blockId);

    await renameTurnout(turnoutId, 'Yard lead');

    expect(store.blocks[0].turnouts).toEqual([{ turnoutId, name: 'Yard lead' }]);
    expect(previewBlockSignalsMock.mock.lastCall![0].blocks[0].turnouts).toEqual([{ turnoutId, name: 'Yard lead' }]);
  });

  it('removes a turnout, drops its drawing shape and re-previews without it', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    const turnoutId = await addTurnout(CEDAR.blockId);
    setTurnoutShape(turnoutId, { face: 'east', side: 'above' });
    expect(store.turnoutShapes[turnoutId]).toBeDefined();
    const calls = previewBlockSignalsMock.mock.calls.length;

    await removeTurnout(turnoutId);

    expect(store.blocks[0].turnouts).toEqual([]);
    expect(store.turnoutShapes[turnoutId]).toBeUndefined();
    expect(previewBlockSignalsMock.mock.calls.length).toBe(calls + 1);
    expect(previewBlockSignalsMock.mock.lastCall![0].blocks[0].turnouts).toEqual([]);
  });

  it('sets the entrance end and sends it with the next preview request', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    const plant = { kind: 'plant', plantId: 'plant:1' } as never;

    await setEntranceEnd(plant);

    expect(store.entranceEnd).toEqual(plant);
    expect(previewBlockSignalsMock.mock.lastCall![0].entranceEnd).toEqual(plant);
  });

  it('changes the direction and refreshes the preview request with it', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    expect(previewBlockSignalsMock.mock.lastCall![0].direction).toBe('eastward');

    await setBlockSignalsDirection('westward');

    expect(store.direction).toBe('westward');
    expect(previewBlockSignalsMock.mock.lastCall![0].direction).toBe('westward');
  });

  it('changes steps and drawing shapes without asking for a new preview', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    const turnoutId = await addTurnout(CEDAR.blockId);
    const calls = previewBlockSignalsMock.mock.calls.length;

    navigateBlockSignalsEditor('aspects');
    setTurnoutShape(turnoutId, { face: 'east', side: 'above' });
    expect(store.step).toBe('aspects');
    expect(store.turnoutShapes[turnoutId]).toEqual({ face: 'east', side: 'above' });
    expect(previewBlockSignalsMock.mock.calls.length).toBe(calls);
  });
});

// ── Spec 020 / E1a B11a — steps and wiring state ─────────────────────────

const HOST: SignalOutputHost = {
  nodeKey: '050101018800',
  nodeName: 'Signal LCC',
  styles: ['two-driver-rg-signal'],
  evidence: 'complete',
  outputs: [
    { ordinal: 1, label: 'Output 1', owner: null },
    { ordinal: 2, label: 'Output 2', owner: 'Other signal' },
    { ordinal: 3, label: 'Output 3', owner: null },
  ],
};

function signalPreview(): BlockSignalsPreview {
  return {
    ...preview(),
    outputHosts: [HOST],
    signals: [{ signalId: 's1', name: 'Signal 1', run: 'withList', protectedBlockIds: ['block:cedar'] } as never],
  };
}

describe('blockSignalsEditor steps and wiring (E1a B11a)', () => {
  beforeEach(() => {
    previewBlockSignalsMock.mockReset();
    previewBlockSignalsMock.mockImplementation(async () => signalPreview());
    composeBlockSignalsMock.mockReset();
    composeBlockSignalsMock.mockResolvedValue({ edits: [], style: 'two-driver-rg-signal', signalResources: [], logicPlacement: [], issues: [] });
    resetBlockSignalsEditorForNewLayout();
  });

  it('orders steps blocks, aspects, appearance, wiring, with no review step', () => {
    startBlockSignalsEditor('Main');
    expect(store.steps.map((s) => s.id)).toEqual(['blocks', 'aspects', 'appearance', 'wiring']);
    store.addBlock({ blockId: 'block:a', name: 'A' });
    navigateBlockSignalsEditor('wiring');
    expect(store.step).toBe('wiring');
  });

  it('exposes preview hosts and outputs, and keeps node, red and green choices consistent', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    expect(store.outputHosts).toEqual([HOST]);

    await chooseWiringNode('s1', HOST.nodeKey);
    await placeLamp('s1', 'stop', 1);
    await placeLamp('s1', 'clear', 1);
    expect(store.wiringFor('s1')).toEqual({ nodeKey: HOST.nodeKey, pins: { stop: null, approach: null, clear: 1 } });
    await placeLamp('s1', 'stop', 3);
    await placeLamp('s1', 'stop', 1);
    expect(store.wiringFor('s1')).toEqual({ nodeKey: HOST.nodeKey, pins: { stop: 1, approach: null, clear: 3 } });
    expect(store.wiringComplete).toBe(true);

    await chooseWiringNode('s1', '050101018899');
    expect(store.wiringFor('s1')).toEqual({ nodeKey: '050101018899', pins: { stop: null, approach: null, clear: null } });
    expect(store.wiringComplete).toBe(false);
  });

  it('flags out-of-scope settings and clears wiring with the layout', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);
    await chooseWiringNode('s1', HOST.nodeKey);
    await placeLamp('s1', 'stop', 1);
    await placeLamp('s1', 'clear', 3);
    expect(store.outOfScopeSettings).toEqual([]);

    await setFacilitySignalSettings({ aspects: 4 });
    await setBlockSignalsMovements('bothDirections');
    expect(store.outOfScopeSettings).toEqual(['aspects', 'movements']);
    resetBlockSignalsEditorForNewLayout();
    expect(store.wiringFor('s1')).toBeNull();
  });
});

// ── Spec 020 / E1a B11b — compose check and Done ─────────────────────────

const { facilitiesStore } = await import('$lib/stores/facilities.svelte');
const { channelsStore } = await import('$lib/stores/channels.svelte');
const { behaviorTemplatesStore } = await import('$lib/stores/behaviorTemplates.svelte');
const { configChangesStore } = await import('$lib/stores/configChanges.svelte');
const { configEditor } = await import('$lib/stores/configEditor.svelte');
const { effectiveNodeStore } = await import('$lib/layout/effectiveNodeStore.svelte');
const { editKeyForLeaf } = await import('$lib/utils/editKey');

const OTHER_NODE = '050101018899';

async function wireSignal(): Promise<void> {
  startBlockSignalsEditor('Main line');
  await addSignaledBlock(CEDAR);
  navigateBlockSignalsEditor('wiring');
  await chooseWiringNode('s1', HOST.nodeKey);
  await placeLamp('s1', 'stop', 1);
  await placeLamp('s1', 'clear', 3);
}

describe('blockSignalsEditor compose check and Done (E1a B11b)', () => {
  beforeEach(async () => {
    previewBlockSignalsMock.mockReset();
    previewBlockSignalsMock.mockImplementation(async () => signalPreview());
    composeBlockSignalsMock.mockReset();
    composeBlockSignalsMock.mockResolvedValue({
      edits: [],
      style: 'two-driver-rg-signal', signalResources: [{ signalId: 's1', resources: { nodeKey: HOST.nodeKey, mast: 1, trackCircuits: [] } }],
      logicPlacement: [],
      issues: [],
    });
    resetBlockSignalsEditorForNewLayout();
    configChangesStore.clearAllDrafts();
    facilitiesStore.hydrateBaseline([]);
    channelsStore.hydrateBaseline([]);
    behaviorTemplatesStore.reset();
    await behaviorTemplatesStore.loadBehaviorTemplates();
  });

  it('checks complete wiring with the wiring node\'s unsaved edits, and edits make the check stale', async () => {
    configEditor.applyEdit(editKeyForLeaf(HOST.nodeKey, 253, 99), { type: 'int', value: 7 });
    configEditor.applyEdit(editKeyForLeaf(OTHER_NODE, 253, 98), { type: 'int', value: 8 });
    expect(store.canFinish).toBe(false);

    await wireSignal();

    const request = composeBlockSignalsMock.mock.lastCall![0];
    expect(request.facilityId).toBe(store.facilityId);
    expect(request.wiring).toEqual([{ signalId: 's1', nodeKey: HOST.nodeKey, pins: { stop: 1, clear: 3 } }]);
    expect(request).not.toHaveProperty('pendingEdits');
    const syncCalls = vi.mocked(syncLayoutDrafts).mock.calls as unknown as [unknown, unknown][];
    expect(syncCalls.at(-1)![1]).toEqual([
      { nodeKey: HOST.nodeKey, space: 253, address: 99, value: { type: 'int', value: 7 } },
      { nodeKey: OTHER_NODE, space: 253, address: 98, value: { type: 'int', value: 8 } },
    ]);
    expect(vi.mocked(syncLayoutDrafts).mock.invocationCallOrder.at(-1))
      .toBeLessThan(composeBlockSignalsMock.mock.invocationCallOrder.at(-1)!);
    expect(store.canFinish).toBe(true);

    const slow = deferred<BlockSignalsPreview>();
    previewBlockSignalsMock.mockReturnValueOnce(slow.promise);
    const pending = setSignalName('s1', 'Renamed');
    expect(store.canFinish).toBe(false);
    slow.resolve(signalPreview());
    await pending;
    expect(store.canFinish).toBe(true);
  });

  it('runs one check for a header pick, with all its pins placed', async () => {
    startBlockSignalsEditor('Main line');
    await addSignaledBlock(CEDAR);
    navigateBlockSignalsEditor('wiring');
    await chooseWiringNode('s1', HOST.nodeKey);
    composeBlockSignalsMock.mockClear();

    await blockSignalsEditorActions.placeHeader('s1', { stop: 1, clear: 3 });

    expect(composeBlockSignalsMock).toHaveBeenCalledTimes(1);
    expect(composeBlockSignalsMock.mock.lastCall![0].wiring).toEqual([{ signalId: 's1', nodeKey: HOST.nodeKey, pins: { stop: 1, clear: 3 } }]);
    expect(store.canFinish).toBe(true);
  });

  it('keeps the check\'s edits (not fresh-event-ID ones) for the Done outcome, and drops them with the check', async () => {
    const edit = { nodeKey: HOST.nodeKey, space: 253, address: 16, path: 'seg:0/elem:0', value: { type: 'int' as const, value: 10 } };
    composeBlockSignalsMock.mockResolvedValue({
      edits: [edit, { ...edit, address: 17, value: { type: 'freshEventId' as const } }],
      style: 'two-driver-rg-signal', signalResources: [{ signalId: 's1', resources: { nodeKey: HOST.nodeKey, mast: 1, trackCircuits: [] } }],
      logicPlacement: [],
      issues: [],
    });
    await wireSignal();
    expect(store.checkEdits).toEqual([edit]);

    await placeLamp('s1', 'stop', 1);
    expect(store.checkEdits).toEqual([]);
  });

  it('drops the check and blocks Done when a lamp pin is cleared', async () => {
    await wireSignal();
    expect(store.canFinish).toBe(true);

    await placeLamp('s1', 'stop', 1);
    expect(store.wiringFor('s1')).toMatchObject({ pins: { stop: null, clear: 3 } });
    expect(store.wiringComplete).toBe(false);
    expect(store.canFinish).toBe(false);
  });

  it('ignores a stale compose response and shows issues by signal and node', async () => {
    const stale = deferred<ComposeBlockSignalsResponse>();
    composeBlockSignalsMock.mockReturnValueOnce(stale.promise);
    startBlockSignalsEditor('Main line');
    await addSignaledBlock(CEDAR);
    navigateBlockSignalsEditor('wiring');
    await chooseWiringNode('s1', HOST.nodeKey);
    await placeLamp('s1', 'stop', 1);
    const first = placeLamp('s1', 'clear', 3);
    const issue = { code: 'outputInUse' as const, signalId: 's1', nodeKey: HOST.nodeKey, detail: 'busy' };
    composeBlockSignalsMock.mockResolvedValueOnce({ edits: [], style: 'two-driver-rg-signal', signalResources: [], logicPlacement: [], issues: [issue] });
    await placeLamp('s1', 'clear', 2);
    stale.resolve({ edits: [], style: 'two-driver-rg-signal', signalResources: [], logicPlacement: [], issues: [] });
    await first;

    expect(store.wiringAttentionFor('s1')).toEqual([{ kind: 'issue', issue }]);
    expect(store.canFinish).toBe(false);
  });

  it('on Done creates the facility, closes the editor and dirties the Save toolbar', async () => {
    composeBlockSignalsMock.mockResolvedValue({
      edits: [{ nodeKey: HOST.nodeKey, space: 253, address: 10, path: 'a', value: { type: 'int', value: 1 } }],
      style: 'two-driver-rg-signal', signalResources: [{ signalId: 's1', resources: { nodeKey: HOST.nodeKey, mast: 1, trackCircuits: [] } }],
      logicPlacement: [],
      issues: [],
    });
    await wireSignal();
    const facilityId = store.facilityId;
    expect(effectiveNodeStore.isDirty).toBe(false);

    await finishBlockSignalsEditor();

    expect(store.open).toBe(false);
    const facility = facilitiesStore.facilities.find((f) => f.facilityId === facilityId)!;
    expect(facility.name).toBe('Main line');
    expect(facility.blockSignals?.signals).toMatchObject([{ signalId: 's1', name: 'Signal 1', run: 'withList', protectedBlock: 'block:cedar' }]);
    expect(effectiveNodeStore.isDirty).toBe(true);
  });

  it('on Done saves which way along the list each signal runs', async () => {
    previewBlockSignalsMock.mockImplementation(async () => {
      const preview = signalPreview();
      return { ...preview, signals: preview.signals.map((signal) => ({ ...signal, run: 'againstList' as const })) };
    });
    await wireSignal();
    const facilityId = store.facilityId;

    await finishBlockSignalsEditor();

    const facility = facilitiesStore.facilities.find((f) => f.facilityId === facilityId)!;
    expect(facility.blockSignals?.signals.map((signal) => signal.run)).toEqual(['againstList']);
  });

  it('on Done with issues keeps the editor open and shows them', async () => {
    await wireSignal();
    const issue = { code: 'outputInUse' as const, signalId: 's1', nodeKey: HOST.nodeKey, detail: 'taken meanwhile' };
    composeBlockSignalsMock.mockResolvedValueOnce({ edits: [], style: 'two-driver-rg-signal', signalResources: [], logicPlacement: [], issues: [issue] });

    await finishBlockSignalsEditor();

    expect(store.open).toBe(true);
    expect(store.wiringAttentionFor('s1')).toEqual([{ kind: 'issue', issue }]);
    expect(store.canFinish).toBe(false);
    expect(facilitiesStore.pendingCreations).toHaveLength(0);
  });

  it('on Done with an error keeps the editor open with a message', async () => {
    await wireSignal();
    composeBlockSignalsMock.mockRejectedValueOnce(new Error('ipc down'));

    await finishBlockSignalsEditor();

    expect(store.open).toBe(true);
    expect(store.finishError).toBe('ipc down');
    expect(facilitiesStore.pendingCreations).toHaveLength(0);
  });

  it('never carries an out-of-scope setting into Done', async () => {
    await wireSignal();
    await setFacilitySignalSettings({ aspects: 4 });
    await placeLamp('s1', 'clear', 3);
    expect(store.canFinish).toBe(false);

    await finishBlockSignalsEditor();

    expect(store.open).toBe(true);
    expect(facilitiesStore.pendingCreations).toHaveLength(0);
  });
});

describe('blockSignalsEditor edit mode (E2a B5b)', () => {
  const SAVED = {
    facilityId: 'abs-1',
    templateId: 'automatic-block-signals',
    name: 'Saved line',
    slotBindings: { signals: ['ch-sig-1'] },
    blockSignals: {
      direction: 'westward',
      movements: 'oneDirection',
      entranceEnd: { kind: 'noPlant' },
      exitEnd: { kind: 'treatAsStop' },
      blocks: [{ blockId: 'block:cedar', name: 'Cedar Hill', joinedToPrevious: false, turnouts: [] }],
      settings: { aspects: 3, turnoutNotLined: 'restricting', approachLighting: 'alwaysLit', signalType: 'searchlightTwoLed' },
      signals: [{
        signalId: 's1', name: 'Saved signal', run: 'withList', protectedBlock: 'block:cedar', channelId: 'ch-sig-1',
        resources: { nodeKey: HOST.nodeKey, mast: 9, trackCircuits: [] },
      }],
    },
  };

  beforeEach(async () => {
    previewBlockSignalsMock.mockReset();
    previewBlockSignalsMock.mockImplementation(async () => signalPreview());
    composeBlockSignalsMock.mockReset();
    composeBlockSignalsMock.mockResolvedValue({
      edits: [],
      style: 'two-driver-rg-signal', signalResources: [{ signalId: 's1', resources: SAVED.blockSignals.signals[0].resources }],
      logicPlacement: [],
      issues: [],
    });
    resetBlockSignalsEditorForNewLayout();
    configChangesStore.clearAllDrafts();
    behaviorTemplatesStore.reset();
    await behaviorTemplatesStore.loadBehaviorTemplates();
    channelsStore.hydrateBaseline([{
      id: 'ch-sig-1',
      name: 'Saved signal',
      role: 'signal-indication',
      style: 'two-driver-rg-signal',
      ownership: 'user-owned',
      binding: { kind: 'signalLccOutputs', nodeKey: HOST.nodeKey },
    } as never]);
    facilitiesStore.hydrateBaseline([SAVED as never]);
    getFacilityEditSeedMock.mockReset();
    getFacilityEditSeedMock.mockResolvedValue(savedSeed([{ signalId: 's1', nodeKey: HOST.nodeKey, pins: { stop: 1, clear: 3 } }]));
  });

  const savedSeed = (wiring: unknown[]) => ({
    kind: 'blockSignals',
    line: {
      facilityId: 'abs-1', facilityName: 'Saved line', direction: 'westward', movements: 'oneDirection',
      blocks: SAVED.blockSignals.blocks, entranceEnd: SAVED.blockSignals.entranceEnd, exitEnd: SAVED.blockSignals.exitEnd,
      settings: SAVED.blockSignals.settings, signalOverrides: [], signalNames: { s1: 'Saved signal' }, release: [],
    },
    wiring,
  });

  it('takes its wiring from the backend seed, not the channels store', async () => {
    channelsStore.hydrateBaseline([]);
    getFacilityEditSeedMock.mockResolvedValue(savedSeed([{ signalId: 's1', nodeKey: HOST.nodeKey, pins: { stop: 7, clear: 8 } }]));

    await startEditBlockSignalsEditor('abs-1');

    expect(syncLayoutDrafts).toHaveBeenCalled();
    expect(getFacilityEditSeedMock).toHaveBeenCalledWith('abs-1');
    expect(store.wiringFor('s1')).toEqual({ nodeKey: HOST.nodeKey, pins: { stop: 7, approach: null, clear: 8 } });
  });

  it('seeds a lamp the board does not show on one pin as unpicked and sends no pin for it', async () => {
    getFacilityEditSeedMock.mockResolvedValue(savedSeed([{ signalId: 's1', nodeKey: HOST.nodeKey, pins: { clear: 3 } }]));

    await startEditBlockSignalsEditor('abs-1');

    expect(store.wiringFor('s1')).toEqual({ nodeKey: HOST.nodeKey, pins: { stop: null, approach: null, clear: 3 } });
    const request = previewBlockSignalsMock.mock.calls.at(-1)![0];
    expect(request.bindings).toEqual([{
      signalId: 's1',
      role: 'signal-indication',
      binding: { kind: 'signalLccOutputs', nodeKey: HOST.nodeKey },
      pins: { clear: 3 },
    }]);
    expect(request.bindings![0]).not.toHaveProperty('pins.stop');
  });

  it('opens nothing when cancelled while the seed is in flight', async () => {
    let resolveSeed!: (value: unknown) => void;
    getFacilityEditSeedMock.mockReturnValue(new Promise((resolve) => { resolveSeed = resolve; }));
    const opening = startEditBlockSignalsEditor('abs-1');
    await vi.waitFor(() => expect(getFacilityEditSeedMock).toHaveBeenCalled());
    cancelBlockSignalsEditor();
    resolveSeed(savedSeed([]));
    await opening;
    expect(store.open).toBe(false);
  });

  it('starts in create mode for a new facility', () => {
    startBlockSignalsEditor('Main');
    expect(store.mode).toBe('create');
  });

  it('seeds every input from the saved facility and its channel wiring', async () => {
    await startEditBlockSignalsEditor('abs-1');

    expect(store.open).toBe(true);
    expect(store.mode).toBe('edit');
    expect(store.facilityId).toBe('abs-1');
    expect(store.facilityName).toBe('Saved line');
    expect(store.direction).toBe('westward');
    expect(store.exitEnd).toEqual({ kind: 'treatAsStop' });
    expect(store.blocks.map((b) => b.blockId)).toEqual(['block:cedar']);
    expect(store.settings.turnoutNotLined).toBe('restricting');
    expect(store.signalNames).toEqual({ s1: 'Saved signal' });
    expect(store.wiringFor('s1')).toEqual({ nodeKey: HOST.nodeKey, pins: { stop: 1, approach: null, clear: 3 } });
    const request = previewBlockSignalsMock.mock.lastCall![0];
    expect(request).toMatchObject({ facilityId: 'abs-1', facilityName: 'Saved line', signalNames: { s1: 'Saved signal' } });
    expect(store.preview).not.toBeNull();
  });

  it('on Done updates the saved facility and its channel instead of creating', async () => {
    await startEditBlockSignalsEditor('abs-1');
    await navigateBlockSignalsEditor('wiring');
    await setFacilityName('Renamed line');
    await placeLamp('s1', 'clear', 2);
    expect(store.canFinish).toBe(true);

    await finishBlockSignalsEditor();

    expect(store.open).toBe(false);
    expect(facilitiesStore.pendingCreations).toHaveLength(0);
    expect(facilitiesStore.facilities).toHaveLength(1);
    expect(facilitiesStore.facilities[0].name).toBe('Renamed line');
    expect(channelsStore.channels).toHaveLength(1);
    expect(channelsStore.channels[0].binding).toEqual({ kind: 'signalLccOutputs', nodeKey: HOST.nodeKey });
    expect(facilitiesStore.facilities[0].blockSignals?.signals[0].channelId).toBe('ch-sig-1');
    expect(effectiveNodeStore.isDirty).toBe(true);
  });

  it('leaves nothing to save on Done when a saved three-LED facility is reopened unchanged', async () => {
    const settings = { ...SAVED.blockSignals.settings, signalType: 'searchlightThreeLed' };
    // A saved three-LED facility's channels carry the three-lamp style.
    channelsStore.hydrateBaseline(channelsStore.channels.map((channel) => ({ ...channel, style: 'three-lamp-signal' })));
    facilitiesStore.hydrateBaseline([{ ...SAVED, blockSignals: { ...SAVED.blockSignals, settings } } as never]);
    const seed = savedSeed([{ signalId: 's1', nodeKey: HOST.nodeKey, pins: { stop: 1, approach: 2, clear: 3 } }]);
    getFacilityEditSeedMock.mockResolvedValue({ ...seed, line: { ...seed.line, settings } });
    previewBlockSignalsMock.mockImplementation(async () => ({
      ...signalPreview(),
      signals: [{ signalId: 's1', name: 'Saved signal', run: 'withList', protectedBlockIds: ['block:cedar'] } as never],
    }));
    composeBlockSignalsMock.mockResolvedValue({
      edits: [], logicPlacement: [], issues: [], style: 'three-lamp-signal',
      signalResources: [{ signalId: 's1', resources: SAVED.blockSignals.signals[0].resources }],
    });

    await startEditBlockSignalsEditor('abs-1');
    await navigateBlockSignalsEditor('wiring');
    await finishBlockSignalsEditor();

    expect(store.open).toBe(false);
    expect(effectiveNodeStore.isDirty).toBe(false);
  });

  it('cancel in edit mode stages nothing', async () => {
    await startEditBlockSignalsEditor('abs-1');
    await setFacilityName('Renamed line');

    cancelBlockSignalsEditor();

    expect(store.open).toBe(false);
    expect(effectiveNodeStore.isDirty).toBe(false);
    expect(facilitiesStore.facilities[0].name).toBe('Saved line');
  });
});

describe('blockSignalsEditor released owners (E2c B2)', () => {
  const OWNER = { nodeKey: HOST.nodeKey, owner: 'Mast 2' };

  beforeEach(async () => {
    previewBlockSignalsMock.mockReset();
    previewBlockSignalsMock.mockImplementation(async () => signalPreview());
    composeBlockSignalsMock.mockReset();
    composeBlockSignalsMock.mockResolvedValue({
      edits: [],
      style: 'two-driver-rg-signal', signalResources: [{ signalId: 's1', resources: { nodeKey: HOST.nodeKey, mast: 1, trackCircuits: [] } }],
      logicPlacement: [],
      issues: [],
    });
    resetBlockSignalsEditorForNewLayout();
    configChangesStore.clearAllDrafts();
    facilitiesStore.hydrateBaseline([]);
    channelsStore.hydrateBaseline([]);
    behaviorTemplatesStore.reset();
    await behaviorTemplatesStore.loadBehaviorTemplates();
  });

  it('sends the released owners with preview and check, and Done stages them; Cancel stages nothing', async () => {
    startBlockSignalsEditor('Main line');
    await addSignaledBlock(CEDAR);
    navigateBlockSignalsEditor('wiring');
    await chooseWiringNode('s1', HOST.nodeKey);
    await placeLamp('s1', 'clear', 3);
    await releaseAndPlaceOutput('s1', 'stop', OWNER, 1);

    expect(previewBlockSignalsMock.mock.lastCall![0].release).toEqual([OWNER]);
    await setSignalName('s1', 'Renamed');
    expect(previewBlockSignalsMock.mock.lastCall![0].release).toEqual([OWNER]);
    expect(composeBlockSignalsMock.mock.lastCall![0].release).toEqual([OWNER]);
    expect(store.canFinish).toBe(true);

    composeBlockSignalsMock.mockClear();
    await finishBlockSignalsEditor();
    expect(composeBlockSignalsMock.mock.lastCall![0].release).toEqual([OWNER]);
    expect(store.open).toBe(false);
    expect(store.released).toEqual([]);

    startBlockSignalsEditor('Second');
    await addSignaledBlock(CEDAR);
    navigateBlockSignalsEditor('wiring');
    await chooseWiringNode('s1', HOST.nodeKey);
    await releaseAndPlaceOutput('s1', 'stop', OWNER, 1);
    configChangesStore.clearAllDrafts();
    cancelBlockSignalsEditor();
    expect(store.released).toEqual([]);
    expect(configChangesStore.draftEntries()).toEqual([]);
  });
});

describe('blockSignalsEditor signal type (Spec 024 / S2)', () => {
  beforeEach(() => {
    previewBlockSignalsMock.mockReset();
    previewBlockSignalsMock.mockImplementation(async () => signalPreview());
    composeBlockSignalsMock.mockReset();
    composeBlockSignalsMock.mockResolvedValue({ edits: [], signalResources: [], logicPlacement: [], issues: [], style: 'three-lamp-signal' });
    resetBlockSignalsEditorForNewLayout();
  });

  it('lets a new facility choose its type, previews it again, and sends only the picks of its lamps', async () => {
    startBlockSignalsEditor('Main');
    await addSignaledBlock(CEDAR);

    await blockSignalsEditorActions.setSignalType('searchlightThreeLed');
    expect(previewBlockSignalsMock.mock.lastCall![0].settings.signalType).toBe('searchlightThreeLed');
    expect(store.lamps).toEqual(['stop', 'approach', 'clear']);
    await chooseWiringNode('s1', HOST.nodeKey);
    await placeLamp('s1', 'stop', 1);
    await placeLamp('s1', 'approach', 2);
    await placeLamp('s1', 'clear', 3);

    await blockSignalsEditorActions.setSignalType('searchlightTwoLed');
    expect(store.wiringFor('s1')!.pins).toEqual({ stop: 1, approach: 2, clear: 3 });
    expect(previewBlockSignalsMock.mock.lastCall![0].bindings![0].pins).toStrictEqual({ stop: 1, clear: 3 });
  });

  it('changes the type of an existing facility and previews it again', async () => {
    facilitiesStore.hydrateBaseline([{ facilityId: 'abs-1', blockSignals: {} } as never]);
    getFacilityEditSeedMock.mockResolvedValue({
      kind: 'blockSignals',
      line: {
        facilityId: 'abs-1', facilityName: 'Saved line', direction: 'eastward', movements: 'oneDirection',
        blocks: [{ ...CEDAR, joinedToPrevious: false, turnouts: [] }], entranceEnd: { kind: 'noPlant' }, exitEnd: { kind: 'nothingBeyond' },
        settings: { aspects: 3, turnoutNotLined: 'stop', approachLighting: 'alwaysLit', signalType: 'searchlightTwoLed' },
        signalOverrides: [], signalNames: {}, release: [],
      },
      wiring: [],
    });

    await startEditBlockSignalsEditor('abs-1');
    expect(store.mode).toBe('edit');
    await blockSignalsEditorActions.setSignalType('searchlightThreeLed');

    expect(store.settings.signalType).toBe('searchlightThreeLed');
    expect(previewBlockSignalsMock.mock.lastCall![0].settings.signalType).toBe('searchlightThreeLed');
  });
});

describe('blockSignalsEditor previews and checks started out of order (Spec 024 / F1)', () => {
  const RESOURCES = { nodeKey: HOST.nodeKey, mast: 1, trackCircuits: [] };
  const response = (issues: ComposeBlockSignalsResponse['issues'] = []): ComposeBlockSignalsResponse => ({
    edits: [], style: 'two-driver-rg-signal', signalResources: [{ signalId: 's1', resources: RESOURCES }], logicPlacement: [], issues,
  });
  const twoSignalPreview = (): BlockSignalsPreview => ({
    ...signalPreview(),
    signals: [
      ...signalPreview().signals,
      { signalId: 's2', name: 'Signal 2', run: 'withList', protectedBlockIds: ['block:mill'] } as never,
    ],
  });

  beforeEach(async () => {
    previewBlockSignalsMock.mockReset();
    previewBlockSignalsMock.mockImplementation(async () => signalPreview());
    composeBlockSignalsMock.mockReset();
    composeBlockSignalsMock.mockImplementation(async () => response());
    resetBlockSignalsEditorForNewLayout();
    configChangesStore.clearAllDrafts();
    facilitiesStore.hydrateBaseline([]);
    channelsStore.hydrateBaseline([]);
    behaviorTemplatesStore.reset();
    await behaviorTemplatesStore.loadBehaviorTemplates();
  });

  it('keeps a pending preview when Wiring opens before it arrives', async () => {
    await wireSignal();
    await navigateBlockSignalsEditor('appearance');
    composeBlockSignalsMock.mockClear();
    const slow = deferred<BlockSignalsPreview>();
    previewBlockSignalsMock.mockReturnValueOnce(slow.promise);

    const adding = addSignaledBlock(MILL);
    await navigateBlockSignalsEditor('wiring');
    expect(composeBlockSignalsMock).not.toHaveBeenCalled();
    slow.resolve(twoSignalPreview());
    await adding;

    expect(store.signalCount).toBe(2);
    expect(store.wiredCount).toBe(1);
    expect(store.steps.find((step) => step.id === 'wiring')!.status).toBe('needsWork');

    await chooseWiringNode('s2', OTHER_NODE);
    await placeLamp('s2', 'stop', 1);
    await placeLamp('s2', 'clear', 3);
    expect(composeBlockSignalsMock.mock.lastCall![0].wiring.map((w) => w.signalId)).toEqual(['s1', 's2']);
    expect(store.canFinish).toBe(true);
  });

  it('keeps a pending preview when a lamp is placed before it arrives', async () => {
    await wireSignal();
    composeBlockSignalsMock.mockClear();
    const slow = deferred<BlockSignalsPreview>();
    previewBlockSignalsMock.mockReturnValueOnce(slow.promise);

    const adding = addSignaledBlock(MILL);
    await placeLamp('s1', 'clear', 2);
    expect(composeBlockSignalsMock).not.toHaveBeenCalled();
    slow.resolve(twoSignalPreview());
    await adding;

    expect(store.signalCount).toBe(2);
    expect(store.wiredCount).toBe(1);
  });

  const BUSY = { code: 'outputInUse' as const, signalId: 's1', nodeKey: HOST.nodeKey, detail: 'busy' };

  /** Starts a check on complete wiring whose reply is held until the test releases it. */
  async function startHeldCheck() {
    const held = deferred<ComposeBlockSignalsResponse>();
    composeBlockSignalsMock.mockClear();
    composeBlockSignalsMock.mockReturnValueOnce(held.promise);
    const checking = navigateBlockSignalsEditor('wiring');
    await vi.waitFor(() => expect(composeBlockSignalsMock).toHaveBeenCalled());
    return { reply: async (value: ComposeBlockSignalsResponse) => { held.resolve(value); await checking; } };
  }

  it.each(['before', 'after'])('ignores a check in flight when an edit starts, replying %s the new preview', async (when) => {
    await wireSignal();
    const check = await startHeldCheck();
    const slow = deferred<BlockSignalsPreview>();
    previewBlockSignalsMock.mockReturnValueOnce(slow.promise);
    const adding = addSignaledBlock(MILL);

    if (when === 'before') {
      await check.reply(response([BUSY]));
      expect(store.issues).toEqual([]);
      expect(store.canFinish).toBe(false);
    }
    slow.resolve(twoSignalPreview());
    await adding;
    if (when === 'after') await check.reply(response([BUSY]));

    expect(store.issues).toEqual([]);
    expect(store.canFinish).toBe(false);
  });

  it('ignores a check in flight when a pin is cleared', async () => {
    await wireSignal();
    const check = await startHeldCheck();

    await placeLamp('s1', 'stop', 1);
    await check.reply(response([BUSY]));

    expect(store.issues).toEqual([]);
    expect(store.canFinish).toBe(false);
  });

  it('leaves Done disabled after a rename until the preview arrives, then checks and saves the new name', async () => {
    await wireSignal();
    await navigateBlockSignalsEditor('appearance');
    composeBlockSignalsMock.mockClear();
    const slow = deferred<BlockSignalsPreview>();
    previewBlockSignalsMock.mockReturnValueOnce(slow.promise);

    const renaming = setSignalName('s1', 'Renamed');
    await navigateBlockSignalsEditor('wiring');
    expect(composeBlockSignalsMock).not.toHaveBeenCalled();
    expect(store.canFinish).toBe(false);
    slow.resolve({ ...signalPreview(), signals: [{ signalId: 's1', name: 'Renamed', run: 'withList', protectedBlockIds: ['block:cedar'] } as never] });
    await renaming;
    expect(composeBlockSignalsMock).toHaveBeenCalledTimes(1);

    const facilityId = store.facilityId;
    await finishBlockSignalsEditor();
    const facility = facilitiesStore.facilities.find((f) => f.facilityId === facilityId)!;
    expect(facility.blockSignals?.signals).toMatchObject([{ signalId: 's1', name: 'Renamed' }]);
  });

  it.each([
    ['Cancel', () => cancelBlockSignalsEditor()],
    ['opening another facility', () => startBlockSignalsEditor('Other')],
  ])('ignores late preview and check replies after %s', async (_label, leave) => {
    await wireSignal();
    const check = await startHeldCheck();
    const slow = deferred<BlockSignalsPreview>();
    previewBlockSignalsMock.mockReturnValueOnce(slow.promise);
    const adding = addSignaledBlock(MILL);

    leave();
    slow.resolve(twoSignalPreview());
    await adding;
    await check.reply(response([BUSY]));

    expect(store.preview).toBeNull();
    expect(store.issues).toEqual([]);
  });

  it('ignores a late check reply after Done', async () => {
    await wireSignal();
    const check = await startHeldCheck();

    await finishBlockSignalsEditor();
    await check.reply(response([BUSY]));

    expect(store.open).toBe(false);
    expect(store.issues).toEqual([]);
  });

  it('still checks after a preview fails, once a later edit gets a preview', async () => {
    await wireSignal();
    previewBlockSignalsMock.mockRejectedValueOnce(new Error('ipc down'));
    await setSignalName('s1', 'Lost');
    expect(store.error).toBe('ipc down');
    composeBlockSignalsMock.mockClear();

    await setSignalName('s1', 'Found');

    expect(composeBlockSignalsMock).toHaveBeenCalledTimes(1);
    expect(store.canFinish).toBe(true);
  });

  it('still checks a wiring change after Done returns issues', async () => {
    await wireSignal();
    composeBlockSignalsMock.mockResolvedValueOnce(response([BUSY]));
    await finishBlockSignalsEditor();
    expect(store.issues).toEqual([BUSY]);

    await placeLamp('s1', 'clear', 2);

    expect(store.issues).toEqual([]);
    expect(store.canFinish).toBe(true);
  });

  it('drops the issues Done returns for wiring changed while it ran', async () => {
    await wireSignal();
    const held = deferred<ComposeBlockSignalsResponse>();
    composeBlockSignalsMock.mockClear();
    composeBlockSignalsMock.mockReturnValueOnce(held.promise);
    const finishing = finishBlockSignalsEditor();
    await vi.waitFor(() => expect(composeBlockSignalsMock).toHaveBeenCalled());

    await placeLamp('s1', 'stop', 1);
    held.resolve(response([BUSY]));
    await finishing;

    expect(store.open).toBe(true);
    expect(store.issues).toEqual([]);
    expect(store.canFinish).toBe(false);
  });
});
