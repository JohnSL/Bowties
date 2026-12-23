import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { flushSync } from 'svelte';
import {
  MismatchRefreshOrchestrator,
  PUSH_DEBOUNCE_MS,
  type MismatchRefreshDeps,
} from './mismatchRefreshOrchestrator.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import { configChangesStore } from '$lib/stores/configChanges.svelte';
import { layoutStore } from '$lib/stores/layout.svelte';
import { editKeyForLeaf } from '$lib/utils/editKey';
import type { LayoutCheckDto, MismatchDto, ManagedFieldSummaryDto } from '$lib/api/reread';

const NODE = '020157000001';
const mismatch = (path = 'p'): MismatchDto => ({
  nodeKey: NODE, path, space: 253, offset: '0x00000010', elementPath: ['seg:0', 'elem:1'],
  kind: 'valueBreaksRule', effectiveValue: '9', rule: { kind: 'fixed', value: '5' },
  owner: { kind: 'channel', channelId: 'c', name: 'C', style: 's' }, restoreValue: '5',
  resolutions: ['restore'], explanations: [],
});

const check = (...list: MismatchDto[]): LayoutCheckDto => ({ mismatches: list, unchecked: [], pinClashes: [] });

function setup() {
  let onEvent: (p: { revision: number }) => void = () => {};
  const deps = {
    push: vi.fn(async () => {}),
    getLayoutMismatches: vi.fn(async (): Promise<LayoutCheckDto> => check()),
    getManagedFields: vi.fn(async (): Promise<ManagedFieldSummaryDto> => ({ owners: [] })),
    listenLayoutStateChanged: vi.fn(async (h: (p: { revision: number }) => void) => { onEvent = h; return () => {}; }),
  } satisfies MismatchRefreshDeps;
  const orch = new MismatchRefreshOrchestrator(deps);
  return { deps, orch, emit: (revision: number) => onEvent({ revision }) };
}

const settle = async (ms = 0) => { await vi.advanceTimersByTimeAsync(ms); };

describe('mismatchRefreshOrchestrator (Spec 022 / S6)', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    mismatchesStore.reset();
    configChangesStore.resetForNewLayout();
    layoutStore.reset();
    layoutStore.setActiveContext({ layoutId: 'L', rootPath: '', mode: 'legacy_file', pendingChangeCount: 0 });
  });
  afterEach(() => { vi.useRealTimers(); });

  it('fetches once when a layout is open at start', async () => {
    const { deps, orch } = setup();
    deps.getLayoutMismatches.mockResolvedValue(check(mismatch()));
    await orch.start();
    flushSync();
    await settle(100);
    expect(deps.getLayoutMismatches).toHaveBeenCalledTimes(1);
    expect(mismatchesStore.list).toHaveLength(1);
    orch.stop();
  });

  it('pushes the drafts once after a draft change settles, then fetches once', async () => {
    const { deps, orch } = setup();
    await orch.start(); flushSync(); await settle(100);
    deps.getLayoutMismatches.mockClear();

    configChangesStore.set(editKeyForLeaf('02.01.57.00.00.01', 253, 1), { type: 'int', value: 1 });
    flushSync();
    configChangesStore.set(editKeyForLeaf('02.01.57.00.00.01', 253, 2), { type: 'int', value: 2 });
    flushSync();
    await settle(PUSH_DEBOUNCE_MS - 50);
    expect(deps.push).not.toHaveBeenCalled();
    await settle(60);

    expect(deps.push).toHaveBeenCalledTimes(1);
    expect(deps.getLayoutMismatches).toHaveBeenCalledTimes(1);
    expect(deps.push.mock.invocationCallOrder[0]).toBeLessThan(deps.getLayoutMismatches.mock.invocationCallOrder[0]);
    orch.stop();
  });

  it('coalesces a burst of layout-state-changed events into one fetch', async () => {
    const { deps, orch, emit } = setup();
    await orch.start(); flushSync(); await settle(100);
    deps.getLayoutMismatches.mockClear();

    emit(10); emit(11); emit(12);
    await settle(200);
    expect(deps.getLayoutMismatches).toHaveBeenCalledTimes(1);
    expect(mismatchesStore.revision).toBe(12);
    orch.stop();
  });

  it('ignores an event whose revision the applied list already reflects', async () => {
    const { deps, orch, emit } = setup();
    await orch.start(); flushSync(); await settle(100);
    emit(10); await settle(200);
    deps.getLayoutMismatches.mockClear();

    emit(9); await settle(200);
    expect(deps.getLayoutMismatches).not.toHaveBeenCalled();
    orch.stop();
  });

  it('never runs two fetches at once, and the latest result wins', async () => {
    const { deps, orch, emit } = setup();
    await orch.start(); flushSync(); await settle(100);
    let release!: (v: LayoutCheckDto) => void;
    deps.getLayoutMismatches.mockReset();
    deps.getLayoutMismatches.mockImplementationOnce(() => new Promise((r) => { release = r; }));
    deps.getLayoutMismatches.mockResolvedValue(check(mismatch('second')));

    emit(20); await settle(100);
    emit(21); await settle(100);
    expect(deps.getLayoutMismatches).toHaveBeenCalledTimes(1);

    release(check(mismatch('first')));
    await settle(100);
    expect(deps.getLayoutMismatches).toHaveBeenCalledTimes(2);
    expect(mismatchesStore.list.map((m) => m.path)).toEqual(['second']);
    orch.stop();
  });

  it('drops results that arrive after a reset', async () => {
    const { deps, orch, emit } = setup();
    await orch.start(); flushSync(); await settle(100);
    let release!: (v: LayoutCheckDto) => void;
    deps.getLayoutMismatches.mockImplementationOnce(() => new Promise((r) => { release = r; }));
    emit(30); await settle(100);

    orch.resetForNewLayout();
    release(check(mismatch()));
    await settle(100);
    expect(mismatchesStore.list).toEqual([]);
    orch.stop();
  });

  it('after a Discard clears the drafts, the next push sends the empty set and starts only after the stale push finished', async () => {
    const { deps, orch } = setup();
    await orch.start(); flushSync(); await settle(100);
    const sent: number[] = [];
    let releaseFirst!: () => void;
    deps.push.mockImplementation(async () => {
      sent.push(configChangesStore.draftEntries().length);
      if (sent.length === 1) await new Promise<void>((r) => { releaseFirst = r; });
    });

    configChangesStore.set(editKeyForLeaf('02.01.57.00.00.01', 253, 1), { type: 'int', value: 1 });
    flushSync();
    await settle(PUSH_DEBOUNCE_MS + 10);
    expect(sent).toEqual([1]);

    configChangesStore.clearAllDrafts();            // Discard while the first push is still in flight
    flushSync();
    await settle(PUSH_DEBOUNCE_MS + 10);
    expect(sent).toEqual([1]);                      // serialized behind the in-flight push

    releaseFirst();
    await settle(50);
    expect(sent).toEqual([1, 0]);                   // the last push the backend sees is the empty set
    orch.stop();
  });

  it('loads a node\'s managed fields on demand, once, and again after a layout-state-changed', async () => {
    const { deps, orch, emit } = setup();
    await orch.start(); flushSync(); await settle(100);
    deps.getManagedFields.mockResolvedValue({ owners: [{ owner: { kind: 'facility', facilityId: 'f', name: 'F' }, fields: [] }] });

    mismatchesStore.demandManagedFields(NODE);
    mismatchesStore.demandManagedFields(NODE);
    await settle(100);
    expect(deps.getManagedFields).toHaveBeenCalledTimes(1);
    expect(mismatchesStore.managedFields(NODE)?.owners).toHaveLength(1);

    emit(40); await settle(200);
    expect(mismatchesStore.managedFields(NODE)).toBeUndefined();
    mismatchesStore.demandManagedFields(NODE);
    await settle(100);
    expect(deps.getManagedFields).toHaveBeenCalledTimes(2);
    orch.stop();
  });
});
