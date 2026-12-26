/** Test doubles for the Automatic Block Signals editor components: a plain view and spy intents. */
import { vi } from 'vitest';
import type { BlockSignalsPreview, PreviewLampSet, SignalLamp, SignalPreview, SignalType } from '$lib/api/signaling';
import type { BlockSignalsEditorView, BlockSignalsStep, BlockSignalsStepState, BlockSignalsStepStatus } from '$lib/stores/blockSignalsEditor.svelte';
import type { BlockSignalsEditorActions } from '$lib/orchestration/blockSignalsEditorOrchestrator';

export const SIGNAL: SignalPreview = {
  signalId: 'sig-1',
  name: 'Cedar Hill East',
  governs: 'eastward',
  run: 'withList',
  entranceBlockId: 'block:cedar',
  protectedBlockIds: ['block:cedar'],
  turnoutIds: [],
  settings: { aspects: 3, approachLighting: 'alwaysLit' },
  overridden: false,
  next: { kind: 'nothingBeyond' },
  rules: [
    { condition: { kind: 'blockOccupied' }, indication: 'stop' },
    { condition: { kind: 'blockClear' }, indication: 'clear' },
  ],
  observation: 'unavailable',
};

/** A lamp set as core sends it; `lit` is the lamps lit for Stop, Approach and Clear. */
function lampSet(style: string, lamps: SignalLamp[], lit: SignalLamp[][]): PreviewLampSet {
  const indications = ['stop', 'approach', 'clear'] as const;
  return { style, lamps, appearances: indications.map((indication, i) => ({ indication, lit: lit[i] })) };
}

const THREE_LAMP = lampSet('three-lamp-signal', ['stop', 'approach', 'clear'], [['stop'], ['approach'], ['clear']]);

/** The preview's lamp sets for every signal type. */
export const LAMP_SETS: Record<SignalType, PreviewLampSet> = {
  searchlightTwoLed: lampSet('two-driver-rg-signal', ['stop', 'clear'], [['stop'], ['stop', 'clear'], ['clear']]),
  searchlightThreeLed: THREE_LAMP,
  colorLight: THREE_LAMP,
  positionLight: THREE_LAMP,
  colorPositionLight: THREE_LAMP,
};

export function previewWith(signals: SignalPreview[] = [SIGNAL]): BlockSignalsPreview {
  return {
    facilityName: 'Cedar Hill',
    direction: 'eastward',
    movements: 'oneDirection',
    blocks: [],
    entranceEnd: { kind: 'noPlant' },
    exitEnd: { kind: 'nothingBeyond' },
    signals,
    lampSets: LAMP_SETS,
    capability: { kind: 'incompletePreview', stage: 'unavailable', save: 'unavailable', apply: 'unavailable' },
    issues: [],
  };
}

/** Step states for a view: every step `complete` unless overridden. */
export function stepsWith(overrides: Partial<Record<BlockSignalsStep, BlockSignalsStepStatus>> = {}): BlockSignalsStepState[] {
  const ids: BlockSignalsStep[] = ['blocks', 'aspects', 'appearance', 'wiring'];
  return ids.map((id) => ({ id, status: overrides[id] ?? 'complete' }));
}

export function fakeView(overrides: Partial<BlockSignalsEditorView> = {}): BlockSignalsEditorView {
  return {
    mode: 'create',
    step: 'blocks' as BlockSignalsStep,
    facilityName: 'Cedar Hill',
    facilityId: 'facility-under-edit',
    direction: 'eastward',
    movements: 'oneDirection',
    blocks: [{ blockId: 'block:cedar', name: 'Cedar Hill', joinedToPrevious: false, turnouts: [] }],
    entranceEnd: { kind: 'noPlant' },
    exitEnd: { kind: 'nothingBeyond' },
    settings: { aspects: 3, turnoutNotLined: 'stop', approachLighting: 'alwaysLit', signalType: 'searchlightTwoLed' },
    signalOverrides: {},
    signalNames: {},
    turnoutShapes: {},
    preview: previewWith(),
    error: null,
    steps: stepsWith(),
    outputHosts: [],
    lampSet: LAMP_SETS.searchlightTwoLed,
    lamps: LAMP_SETS.searchlightTwoLed.lamps,
    canChangeSignalType: true,
    wiringComplete: false,
    outOfScopeSettings: [],
    issues: [],
    checkEdits: [],
    finishError: null,
    canFinish: false,
    wiringAttentionFor: () => [],
    wiringAttentionCounts: {},
    facilityWiringIssues: [],
    signalCount: 1,
    wiredCount: 1,
    nextAttentionSignalId: () => null,
    wiringFor: () => null,
    pinHolder: () => null,
    canMoveTurnout: () => false,
    ...overrides,
  };
}

export function spyActions(): BlockSignalsEditorActions {
  return new Proxy({}, { get: (target: Record<string, unknown>, key: string) => (target[key] ??= vi.fn()) }) as BlockSignalsEditorActions;
}
