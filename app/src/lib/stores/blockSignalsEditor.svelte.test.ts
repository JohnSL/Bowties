import { beforeEach, describe, expect, it } from 'vitest';
import { blockSignalsEditorStore as store } from './blockSignalsEditor.svelte';
import type { BlockSignalsEditSeed } from './blockSignalsEditor.svelte';
import type { BlockSignalsPreview, ComposeIssue } from '$lib/api/signaling';
import { previewWith } from '$lib/components/BlockSignals/editorTestSupport';

const statuses = () => store.steps.map((s) => s.status);

function seed(): BlockSignalsEditSeed {
  return {
    line: {
      facilityId: 'abs-1',
      facilityName: 'Cedar Hill',
      direction: 'eastward',
      movements: 'oneDirection',
      entranceEnd: { kind: 'noPlant' },
      exitEnd: { kind: 'nothingBeyond' },
      blocks: [{ blockId: 'block:cedar', name: 'Cedar Hill', joinedToPrevious: false, turnouts: [] }],
      settings: { aspects: 3, turnoutNotLined: 'stop', approachLighting: 'alwaysLit', signalType: 'searchlightTwoLed' },
      signalOverrides: [],
      signalNames: { 'sig-1': 'Cedar Hill East' },
      release: [],
    },
    wiring: { 'sig-1': { nodeKey: 'node-a', pins: { stop: 1, approach: null, clear: 2 } } },
  };
}

const preview = (): BlockSignalsPreview => previewWith();

describe('blockSignalsEditorStore block ordering', () => {
  it('moves whole blocks to arbitrary positions and ignores invalid moves', () => {
    store.reset();
    store.start('Main');
    store.addBlock({ blockId: 'a', name: 'A' });
    store.addBlock({ blockId: 'b', name: 'B' });
    store.addBlock({ blockId: 'c', name: 'C' });
    const first = store.addTurnout('a');
    const second = store.addTurnout('a', first);
    const third = store.addTurnout('c');
    store.setJoinedToPrevious('c', true);

    store.moveBlockTo('a', 2);
    expect(store.blocks).toEqual([
      { blockId: 'b', name: 'B', joinedToPrevious: false, turnouts: [] },
      { blockId: 'c', name: 'C', joinedToPrevious: true, turnouts: [{ turnoutId: third, name: 'Turnout 3' }] },
      { blockId: 'a', name: 'A', joinedToPrevious: false, turnouts: [{ turnoutId: first, name: 'Turnout 1' }, { turnoutId: second, name: 'Turnout 2' }] },
    ]);
    store.moveBlockTo('a', 0);
    expect(store.blocks.map((block) => block.blockId)).toEqual(['a', 'b', 'c']);
    expect(store.blocks[0].turnouts.map((turnout) => turnout.turnoutId)).toEqual([first, second]);

    const unchanged = store.blocks;
    for (const [blockId, index] of [['missing', 0], ['a', -1], ['a', 3], ['a', 0.5], ['a', NaN], ['a', 0]] as const) {
      store.moveBlockTo(blockId, index);
      expect(store.blocks).toBe(unchanged);
    }
  });
});
describe('blockSignalsEditorStore step statuses', () => {
  beforeEach(() => store.reset());

  it('keeps every step but Blocks unavailable until a block is added', () => {
    store.start('Main');
    expect(statuses()).toEqual(['todo', 'unavailable', 'unavailable', 'unavailable']);
    expect(store.steps[1].unavailableReason).toBe('Add a block first');
    store.navigate('aspects');
    expect(store.step).toBe('blocks');
    store.addBlock({ blockId: 'block:cedar', name: 'Cedar Hill' });
    expect(store.steps.map((s) => s.id)).not.toContain('review');
  });

  it('marks steps later than the furthest one reached as todo while creating', () => {
    store.start('Main');
    store.addBlock({ blockId: 'block:cedar', name: 'Cedar Hill' });
    expect(statuses()).toEqual(['complete', 'todo', 'todo', 'todo']);
    store.navigate('appearance');
    expect(statuses()).toEqual(['complete', 'complete', 'complete', 'todo']);
    store.navigate('blocks');
    expect(statuses()).toEqual(['complete', 'complete', 'complete', 'todo']);
    store.start('Again');
    expect(statuses()).toEqual(['todo', 'unavailable', 'unavailable', 'unavailable']);
  });

  it('flags out-of-scope settings as needing work on the step that owns them', () => {
    store.startEdit(seed());
    store.setMovements('bothDirections');
    store.setSettings({ aspects: 2 });
    expect(statuses().slice(0, 3)).toEqual(['complete', 'needsWork', 'complete']);
    store.setMovements('oneDirection');
    store.setSettings({ aspects: 3, approachLighting: 'whenApproached' });
    expect(statuses().slice(0, 3)).toEqual(['complete', 'needsWork', 'complete']);
  });

  it('shows every step of a saved facility from its data, with Wiring todo until the preview loads', () => {
    store.startEdit(seed());
    expect(statuses()).toEqual(['complete', 'complete', 'complete', 'todo']);
    store.acceptPreview(preview());
    expect(statuses()).toEqual(['complete', 'complete', 'complete', 'complete']);
  });

  it('marks Wiring as needing work when the preview has signals that are not fully wired', () => {
    store.startEdit({ ...seed(), wiring: {} });
    store.acceptPreview(preview());
    expect(store.steps[3].status).toBe('needsWork');
  });
});

describe('blockSignalsEditorStore seating a lamp', () => {
  beforeEach(() => {
    store.reset();
    store.start('Main');
    store.chooseWiringNode('s1', 'node-a');
  });

  it('places a lamp on a free pin', () => {
    store.seatLamp('s1', 'stop', 1);
    store.seatLamp('s1', 'clear', 2);
    expect(store.wiringFor('s1')).toEqual({ nodeKey: 'node-a', pins: { stop: 1, approach: null, clear: 2 } });
  });

  it('clears the lamp when its own pin is chosen again, so wiring is no longer complete', () => {
    store.seatLamp('s1', 'stop', 1);
    store.seatLamp('s1', 'clear', 2);
    store.seatLamp('s1', 'stop', 1);
    expect(store.wiringFor('s1')).toEqual({ nodeKey: 'node-a', pins: { stop: null, approach: null, clear: 2 } });
    expect(store.wiringComplete).toBe(false);
  });

  it("swaps the lamps when the other lamp's pin is chosen", () => {
    store.seatLamp('s1', 'stop', 1);
    store.seatLamp('s1', 'clear', 2);
    store.seatLamp('s1', 'stop', 2);
    expect(store.wiringFor('s1')).toEqual({ nodeKey: 'node-a', pins: { stop: 2, approach: null, clear: 1 } });
  });

  it('moves the other lamp off the pin when the selected lamp had none', () => {
    store.seatLamp('s1', 'clear', 2);
    store.seatLamp('s1', 'stop', 2);
    expect(store.wiringFor('s1')).toEqual({ nodeKey: 'node-a', pins: { stop: 2, approach: null, clear: null } });
  });
});

describe('blockSignalsEditorStore pins held by other signals in the edit', () => {
  const sig2 = { ...previewWith().signals[0], signalId: 'sig-2', name: 'Cedar Hill West' };

  beforeEach(() => {
    store.reset();
    store.start('Main');
    store.acceptPreview(previewWith([previewWith().signals[0], sig2]));
    store.chooseWiringNode('sig-1', '020157000001');
    store.seatLamp('sig-1', 'stop', 3);
    store.seatLamp('sig-1', 'clear', 4);
    store.chooseWiringNode('sig-2', '02.01.57.00.00.01');
  });

  it('names the other signal and lamp holding a pin, comparing nodes canonically', () => {
    expect(store.pinHolder('sig-2', '020157000001', 3)).toEqual({ signalId: 'sig-1', name: 'Cedar Hill East', lamp: 'stop' });
    expect(store.pinHolder('sig-2', '020157000001', 4)).toEqual({ signalId: 'sig-1', name: 'Cedar Hill East', lamp: 'clear' });
  });

  it('reports no holder for a free pin, its own pin, or another node', () => {
    expect(store.pinHolder('sig-2', '020157000001', 5)).toBeNull();
    expect(store.pinHolder('sig-1', '020157000001', 3)).toBeNull();
    expect(store.pinHolder('sig-2', '020157000002', 3)).toBeNull();
  });

  it('refuses to seat a lamp on a pin another signal holds', () => {
    store.seatLamp('sig-2', 'stop', 3);
    expect(store.wiringFor('sig-2')).toMatchObject({ pins: { stop: null, clear: null } });
    expect(store.wiringFor('sig-1')).toMatchObject({ pins: { stop: 3, approach: null, clear: 4 } });
    store.seatLamp('sig-2', 'stop', 5);
    expect(store.wiringFor('sig-2')).toMatchObject({ pins: { stop: 5 } });
  });

  it('places a whole header at once, freeing the old pins, and refuses all of it when any pin is held', () => {
    store.placeHeader('sig-2', { stop: 7, clear: 3 });
    expect(store.wiringFor('sig-2')).toMatchObject({ pins: { stop: null, clear: null } });

    store.placeHeader('sig-2', { stop: 7, clear: 5 });
    store.placeHeader('sig-2', { stop: 7, clear: 5 });
    expect(store.wiringFor('sig-2')).toMatchObject({ pins: { stop: 7, approach: null, clear: 5 } });

    store.placeHeader('sig-2', { stop: 11, clear: 9 });
    expect(store.wiringFor('sig-2')).toMatchObject({ pins: { stop: 11, approach: null, clear: 9 } });
    expect(store.pinHolder('sig-1', '020157000001', 7)).toBeNull();

    store.placeHeader('unwired', { stop: 13 });
    expect(store.wiringFor('unwired')).toBeNull();
  });
});

describe('blockSignalsEditorStore released owners (E2c B1)', () => {
  beforeEach(() => store.reset());

  const owner = { nodeKey: '05.01.01.01.88.00', owner: 'Mast 2' };

  it('holds each released owner once by canonical node key, and clears on reset, create and edit', () => {
    store.start('Main');
    store.releaseOwner(owner);
    store.releaseOwner({ nodeKey: '050101018800', owner: 'Mast 2' });
    store.releaseOwner({ nodeKey: '050101018800', owner: 'Direct lamp 3' });
    expect(store.released).toHaveLength(2);
    expect(store.previewRequest().release).toEqual(store.released);

    store.start('Again');
    expect(store.released).toEqual([]);

    store.releaseOwner(owner);
    store.startEdit({ ...seed(), wiring: {} });
    expect(store.released).toEqual([]);

    store.releaseOwner(owner);
    store.reset();
    expect(store.released).toEqual([]);
  });

  it('releases an owner and places the clicked pin as one intent', () => {
    store.start('Main');
    store.chooseWiringNode('s1', '050101018800');
    store.releaseAndPlace('s1', 'stop', owner, 4);
    expect(store.released).toEqual([owner]);
    expect(store.wiringFor('s1')).toMatchObject({ pins: { stop: 4, clear: null } });
    store.releaseAndPlace('s1', 'clear', { nodeKey: '050101018800', owner: 'Mast 3' }, 5);
    expect(store.wiringFor('s1')).toMatchObject({ pins: { stop: 4, approach: null, clear: 5 } });
    expect(store.released).toHaveLength(2);
  });

  it('keeps a lamp already on the released pin instead of clearing it', () => {
    store.start('Main');
    store.chooseWiringNode('s1', '050101018800');
    store.seatLamp('s1', 'stop', 4);
    store.releaseAndPlace('s1', 'stop', owner, 4);
    expect(store.wiringFor('s1')).toMatchObject({ pins: { stop: 4, clear: null } });
  });
});

describe('blockSignalsEditorStore wiring attention', () => {
  const sig2 = { ...previewWith().signals[0], signalId: 'sig-2', name: 'Cedar Hill West' };
  const issue = (over: Partial<ComposeIssue>): ComposeIssue =>
    ({ code: 'outputInUse', signalId: null, nodeKey: null, detail: 'd', ...over });
  const twoSignals = () => previewWith([previewWith().signals[0], sig2]);

  beforeEach(() => store.reset());

  it('names a lamp the board shows on several pins as mixed, in place of "choose a pin", until it is picked', () => {
    store.startEdit({ ...seed(), wiring: { 'sig-1': { nodeKey: 'node-a', pins: { stop: null, approach: null, clear: 2 } } } });
    const mixed = { kind: 'signalLampMixed' as const, signalId: 'sig-1', lamp: 'stop' as const, pins: [{ pin: 1, aspects: ['stop' as const] }, { pin: 3, aspects: ['clear' as const] }] };
    store.acceptPreview({ ...previewWith(), issues: [mixed] });
    expect(store.wiringAttentionFor('sig-1')).toEqual([{ kind: 'mixed', issue: mixed }]);
    store.seatLamp('sig-1', 'stop', 3);
    expect(store.wiringAttentionFor('sig-1')).toEqual([]);
  });

  it('flags an unwired signal: Wiring needs attention and the signal names what is missing', () => {
    store.startEdit({ ...seed(), wiring: { 'sig-1': { nodeKey: 'node-a', pins: { stop: 1, approach: null, clear: 2 } } } });
    store.acceptPreview(twoSignals());
    expect(store.steps[3].status).toBe('needsWork');
    expect(store.wiringAttentionFor('sig-2')).toEqual([{ kind: 'missing', what: 'signalLcc' }]);
    expect(store.wiringAttentionFor('sig-1')).toEqual([]);
    expect(store.wiringAttentionCounts).toEqual({ 'sig-2': 1 });
    store.chooseWiringNode('sig-2', 'node-a');
    store.seatLamp('sig-2', 'clear', 3);
    expect(store.wiringAttentionFor('sig-2')).toEqual([{ kind: 'missing', what: 'pins', lamps: ['stop'] }]);
  });

  it('counts a head\'s missing pins as one item, leaving a mixed lamp to its own item', () => {
    store.startEdit({ ...seed(), wiring: { 'sig-1': { nodeKey: 'node-a', pins: { stop: null, approach: null, clear: null } } } });
    store.acceptPreview(previewWith());
    expect(store.wiringAttentionFor('sig-1')).toEqual([{ kind: 'missing', what: 'pins', lamps: ['stop', 'clear'] }]);
    expect(store.wiringAttentionCounts).toEqual({ 'sig-1': 1 });

    const mixed = { kind: 'signalLampMixed' as const, signalId: 'sig-1', lamp: 'stop' as const, pins: [] };
    store.acceptPreview({ ...previewWith(), issues: [mixed] });
    expect(store.wiringAttentionFor('sig-1')).toEqual([
      { kind: 'mixed', issue: mixed },
      { kind: 'missing', what: 'pins', lamps: ['clear'] },
    ]);
  });

  it('is not complete when wiring is complete but the accepted check has an issue for a signal', () => {
    store.startEdit(seed());
    store.acceptPreview(preview());
    expect(store.steps[3].status).toBe('complete');
    const found = issue({ signalId: 'sig-1' });
    store.acceptCheck([found], []);
    expect(store.steps[3].status).toBe('needsWork');
    expect(store.wiringAttentionCounts).toEqual({ 'sig-1': 1 });
    expect(store.wiringAttentionFor('sig-1')).toEqual([{ kind: 'issue', issue: found }]);
  });

  it('attributes a node-scoped issue to every signal wired on that node, and a bare issue to the facility', () => {
    store.startEdit({
      ...seed(),
      wiring: {
        'sig-1': { nodeKey: 'node-a', pins: { stop: 1, approach: null, clear: 2 } },
        'sig-2': { nodeKey: 'node-a', pins: { stop: 3, approach: null, clear: 4 } },
      },
    });
    store.acceptPreview(twoSignals());
    const onNode = issue({ nodeKey: 'node-a' });
    const bare = issue({});
    store.acceptCheck([onNode, bare], []);
    expect(store.wiringAttentionCounts).toEqual({ 'sig-1': 1, 'sig-2': 1 });
    expect(store.facilityWiringIssues).toEqual([bare]);
    expect(store.steps[3].status).toBe('needsWork');
    const ownPin = issue({ signalId: 'sig-1', nodeKey: 'node-a' });
    store.acceptCheck([ownPin], []);
    expect(store.wiringAttentionCounts).toEqual({ 'sig-1': 1 });
  });

  it('counts wired signals and finds the next signal needing attention, wrapping', () => {
    store.startEdit({ ...seed(), wiring: { 'sig-1': { nodeKey: 'node-a', pins: { stop: 1, approach: null, clear: 2 } } } });
    store.acceptPreview(twoSignals());
    expect(store.signalCount).toBe(2);
    expect(store.wiredCount).toBe(1);
    expect(store.nextAttentionSignalId('sig-1')).toBe('sig-2');
    expect(store.nextAttentionSignalId('sig-2')).toBeNull();
    store.chooseWiringNode('sig-1', 'node-b');
    expect(store.nextAttentionSignalId('sig-2')).toBe('sig-1');
  });
});

/** A saved three-LED or two-LED facility with red and green picked, on its preview. */
function openWithRedAndGreen(signalType: 'searchlightTwoLed' | 'searchlightThreeLed') {
  const saved = seed();
  store.startEdit({ ...saved, line: { ...saved.line, settings: { ...saved.line.settings, signalType } } });
  store.acceptPreview(preview());
}

describe('blockSignalsEditorStore lamps of the chosen signal type', () => {
  beforeEach(() => store.reset());

  it('asks for an Approach pin on a three-LED signal and not on a two-LED one', () => {
    openWithRedAndGreen('searchlightTwoLed');
    expect(store.wiringAttentionFor('sig-1')).toEqual([]);
    expect(store.wiringComplete).toBe(true);

    openWithRedAndGreen('searchlightThreeLed');
    expect(store.wiringAttentionFor('sig-1')).toEqual([{ kind: 'missing', what: 'pins', lamps: ['approach'] }]);
    expect(store.wiringComplete).toBe(false);
  });

  it('holds the Approach pin, and sends it with the picks and the wiring, with no style', () => {
    openWithRedAndGreen('searchlightThreeLed');
    store.seatLamp('sig-1', 'approach', 3);

    expect(store.pinHolder('other', 'node-a', 3)).toEqual({ signalId: 'sig-1', name: 'Cedar Hill East', lamp: 'approach' });
    expect(store.previewRequest().bindings).toStrictEqual([{
      signalId: 'sig-1',
      role: 'signal-indication',
      binding: { kind: 'signalLccOutputs', nodeKey: 'node-a' },
      pins: { stop: 1, approach: 3, clear: 2 },
    }]);
    expect(store.signalWirings()[0].pins).toEqual({ stop: 1, approach: 3, clear: 2 });
  });

  it("keeps every pick when a saved facility's type changes, so returning restores the Approach pin", () => {
    openWithRedAndGreen('searchlightThreeLed');
    store.seatLamp('sig-1', 'approach', 3);

    store.setSignalType('searchlightTwoLed');
    expect(store.settings.signalType).toBe('searchlightTwoLed');
    expect(store.wiringComplete).toBe(true);

    store.setSignalType('searchlightThreeLed');
    expect(store.wiringFor('sig-1')!.pins).toEqual({ stop: 1, approach: 3, clear: 2 });
  });

  it('lets the kept pick of a lamp the type lacks hold no pin: not sent, not swapped, and forgotten once another lamp takes it', () => {
    openWithRedAndGreen('searchlightThreeLed');
    store.seatLamp('sig-1', 'approach', 3);
    store.setSignalType('searchlightTwoLed');

    expect(store.pinHolder('other', 'node-a', 3)).toBeNull();
    expect(store.previewRequest().bindings?.[0].pins).toStrictEqual({ stop: 1, clear: 2 });
    expect(store.signalWirings()[0].pins).toStrictEqual({ stop: 1, clear: 2 });

    store.seatLamp('sig-1', 'stop', 3);
    expect(store.wiringFor('sig-1')!.pins).toEqual({ stop: 3, approach: null, clear: 2 });
    store.setSignalType('searchlightThreeLed');
    expect(store.wiringAttentionFor('sig-1')).toEqual([{ kind: 'missing', what: 'pins', lamps: ['approach'] }]);
  });

  it('forgets the pick of a signal no longer in the preview once another signal takes its pin', () => {
    store.startEdit({
      ...seed(),
      wiring: {
        ...seed().wiring,
        'sig-west': { nodeKey: 'node-a', pins: { stop: 3, approach: null, clear: 4 } },
      },
    });
    // the preview no longer derives sig-west, as after returning to one direction
    store.acceptPreview(preview());
    store.seatLamp('sig-1', 'stop', 3);

    expect(store.wiringFor('sig-west')!.pins).toEqual({ stop: null, approach: null, clear: 4 });
  });

  it('is not complete before a preview gives the lamps, and still sends the saved picks for it', () => {
    store.startEdit(seed());
    expect(store.lamps).toEqual([]);
    expect(store.wiringComplete).toBe(false);
    expect(store.signalWirings()).toEqual([]);
    expect(store.previewRequest().bindings?.[0].pins).toEqual({ stop: 1, clear: 2 });
  });
});
