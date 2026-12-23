import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { OfflineNodeSnapshot } from '$lib/api/layout';
import type { RereadProgressPayload, RereadResult } from '$lib/api/reread';
import { nodeRereadStore } from '$lib/stores/nodeReread.svelte';
import { layoutNodeSnapshotsStore } from '$lib/stores/layoutNodeSnapshots.svelte';
import { capturedChangesStore } from '$lib/stores/capturedChanges.svelte';
import { NodeRereadOrchestrator, type NodeRereadDeps } from './nodeRereadOrchestrator';

const KEY = '02.01.57.00.00.01';
const CANON = '020157000001';

function snap(nodeKey: string, capturedAt: string): OfflineNodeSnapshot {
  return { nodeKey, capturedAt, captureStatus: 'complete', missing: [], config: {} } as unknown as OfflineNodeSnapshot;
}

function complete(overrides: Record<string, unknown> = {}, outcome: Record<string, unknown> = {}): RereadResult {
  return {
    kind: 'complete',
    outcome: {
      nodeKey: CANON,
      valuesRead: 4,
      cdiChanged: false,
      changes: [],
      addedPaths: [],
      removedPaths: [],
      dispositions: [],
      bowtieEffects: [],
      bowtieRemovals: [],
      hasLayoutChanges: false,
      ...outcome,
    },
    staged: false,
    capturedAtPersisted: false,
    ...overrides,
  } as RereadResult;
}

function change(path: string) {
  return { path, space: 253, offset: '0x0', oldValue: '1', newValue: '2', group: 'unmanaged', hidden: false, elementPath: [path], treePath: ['seg:0', `elem:${path}`] };
}

interface Harness {
  deps: NodeRereadDeps;
  orch: NodeRereadOrchestrator;
  emitProgress: (p: RereadProgressPayload) => void;
  unlisten: ReturnType<typeof vi.fn>;
  timers: { fn: () => void; ms: number }[];
  finishRead: (r: RereadResult) => void;
  failRead: (e: unknown) => void;
}

function harness(initial?: RereadResult): Harness {
  let handler: (p: RereadProgressPayload) => void = () => {};
  const unlisten = vi.fn();
  const timers: { fn: () => void; ms: number }[] = [];
  let resolveRead: (r: RereadResult) => void = () => {};
  let rejectRead: (e: unknown) => void = () => {};
  const deps: NodeRereadDeps = {
    rereadNodeConfig: vi.fn((_n: string, _id: string) =>
      initial
        ? Promise.resolve(initial)
        : new Promise<RereadResult>((res, rej) => { resolveRead = res; rejectRead = rej; }),
    ),
    cancelConfigReading: vi.fn(async () => {}),
    listenRereadProgress: vi.fn(async (h: (p: RereadProgressPayload) => void) => { handler = h; return unlisten; }),
    now: () => 1000,
    setTimer: (fn: () => void, ms: number) => { timers.push({ fn, ms }); },
    newReadId: (() => { let n = 0; return () => `read-${++n}`; })(),
  };
  return {
    deps,
    orch: new NodeRereadOrchestrator(deps),
    emitProgress: (p) => handler(p),
    unlisten,
    timers,
    finishRead: (r) => resolveRead(r),
    failRead: (e) => rejectRead(e),
  };
}

describe('NodeRereadOrchestrator', () => {
  beforeEach(() => {
    nodeRereadStore.resetForNewLayout();
    layoutNodeSnapshotsStore.clear();
    capturedChangesStore.clear();
  });

  it('startReread opens a reading session and calls the backend with a fresh read id', async () => {
    const h = harness();
    const run = h.orch.startReread(KEY);
    await vi.waitFor(() => expect(h.deps.rereadNodeConfig).toHaveBeenCalled());

    expect(nodeRereadStore.get(KEY)).toMatchObject({ status: 'reading', readId: 'read-1', percentage: 0 });
    expect(h.deps.rereadNodeConfig).toHaveBeenCalledWith(CANON, 'read-1');
    h.finishRead(complete());
    await run;
  });

  it('progress events for this node update the percentage; other nodes are ignored; unsubscribes at the end', async () => {
    const h = harness();
    const run = h.orch.startReread(KEY);
    await vi.waitFor(() => expect(h.deps.rereadNodeConfig).toHaveBeenCalled());

    h.emitProgress({ nodeId: '02.01.57.00.00.09', elementsRead: 1, totalElements: 2, percentage: 90 });
    expect(nodeRereadStore.get(KEY)?.percentage).toBe(0);
    h.emitProgress({ nodeId: '02.01.57.00.00.01', elementsRead: 1, totalElements: 4, percentage: 25 });
    expect(nodeRereadStore.get(KEY)?.percentage).toBe(25);

    h.finishRead(complete());
    await run;
    expect(h.unlisten).toHaveBeenCalledTimes(1);
  });

  it('ignores startReread while that node is already reading', async () => {
    const h = harness();
    const run = h.orch.startReread(KEY);
    await vi.waitFor(() => expect(h.deps.rereadNodeConfig).toHaveBeenCalled());
    await h.orch.startReread(KEY);
    expect(h.deps.rereadNodeConfig).toHaveBeenCalledTimes(1);
    h.finishRead(complete());
    await run;
  });

  it('an unchanged read succeeds with no changes, replaces the whole snapshot, and flashes for about 3 seconds', async () => {
    layoutNodeSnapshotsStore.replace([snap(CANON, 'old'), snap('020157000002', 'other')]);
    const h = harness(complete({ capturedAtPersisted: true, nodeSnapshot: snap(CANON, 'new') }));

    await h.orch.startReread(KEY);

    expect(nodeRereadStore.get(KEY)).toMatchObject({
      status: 'succeeded',
      result: { kind: 'noChanges', valuesRead: 4 },
      flashUntil: 4000,
    });
    expect(layoutNodeSnapshotsStore.get(KEY)?.capturedAt).toBe('new');
    expect(layoutNodeSnapshotsStore.get('020157000002')?.capturedAt).toBe('other');

    expect(h.timers).toHaveLength(1);
    expect(h.timers[0].ms).toBe(3000);
    h.timers[0].fn();
    expect(nodeRereadStore.get(KEY)?.status).toBe('succeeded');
    expect(nodeRereadStore.get(KEY)?.flashUntil).toBeUndefined();
  });

  it('an unchanged read without a persisted snapshot leaves the snapshots store alone', async () => {
    layoutNodeSnapshotsStore.replace([snap(CANON, 'old')]);
    const h = harness(complete());
    await h.orch.startReread(KEY);
    expect(nodeRereadStore.get(KEY)?.result).toEqual({ kind: 'noChanges', valuesRead: 4 });
    expect(layoutNodeSnapshotsStore.get(KEY)?.capturedAt).toBe('old');
  });

  it('counts the changes in group mismatch so the row can say how many break a managed rule', async () => {
    const h = harness(
      complete({}, { hasLayoutChanges: true, changes: [change('a'), { ...change('b'), group: 'mismatch' }, { ...change('c'), group: 'mismatch' }] }),
    );
    await h.orch.startReread(KEY);
    expect(nodeRereadStore.get(KEY)).toMatchObject({ result: { kind: 'changed', count: 3, mismatchCount: 2 } });
  });

  it('a read with layout changes succeeds as changed with the change count and does not touch the snapshots', async () => {
    layoutNodeSnapshotsStore.replace([snap(CANON, 'old')]);
    const h = harness(
      complete({ nodeSnapshot: snap(CANON, 'new') }, { hasLayoutChanges: true, changes: [change('a'), change('b')] }),
    );
    await h.orch.startReread(KEY);
    expect(nodeRereadStore.get(KEY)).toMatchObject({ status: 'succeeded', result: { kind: 'changed', count: 2, valuesRead: 4 } });
    expect(layoutNodeSnapshotsStore.get(KEY)?.capturedAt).toBe('old');
  });

  it('staged changes record their fields; a change with no space or offset counts without a marker', async () => {
    const added = { ...change('c'), space: null, offset: null };
    const h = harness(complete({ staged: true }, { hasLayoutChanges: true, changes: [{ ...change('a'), offset: '0x00000010' }, added] }));
    await h.orch.startReread(KEY);

    expect(capturedChangesStore.editCount).toBe(2);
    expect(capturedChangesStore.hasChangeAt(KEY, 253, 16)).toBe(true);
    expect(capturedChangesStore.hasChangeAt(KEY, 253, 0)).toBe(false);
    expect(capturedChangesStore.savedValueAt(KEY, 253, 16)).toEqual({ raw: '1' });
  });

  it('staged changes are listed in the session result and recorded in the capturedChanges bucket', async () => {
    const h = harness(complete({ staged: true }, { hasLayoutChanges: true, changes: [change('a'), change('b')] }));
    await h.orch.startReread(KEY);
    const result = nodeRereadStore.get(KEY)?.result;
    expect(result).toMatchObject({ kind: 'changed', count: 2 });
    expect(result && result.kind === 'changed' ? result.changes : []).toEqual([
      { path: 'a', elementPath: ['a'], oldValue: '1', newValue: '2', treePath: ['seg:0', 'elem:a'] },
      { path: 'b', elementPath: ['b'], oldValue: '1', newValue: '2', treePath: ['seg:0', 'elem:b'] },
    ]);
    expect(capturedChangesStore.hasChangesFor(KEY)).toBe(true);
    expect(capturedChangesStore.editCount).toBe(2);
  });

  it('a failed result records the reason and message and starts no flash timer', async () => {
    const h = harness({ kind: 'failed', reason: 'timeout', message: 'No answer' });
    await h.orch.startReread(KEY);
    expect(nodeRereadStore.get(KEY)).toMatchObject({ status: 'failed', reason: 'timeout', message: 'No answer' });
    expect(h.timers).toHaveLength(0);
  });

  it('a cancelled result returns the node to its state before the read', async () => {
    const h = harness({ kind: 'cancelled' });
    await h.orch.startReread(KEY);
    expect(nodeRereadStore.get(KEY)).toBeUndefined();
  });

  it('a rejected IPC call fails the session and unsubscribes', async () => {
    const h = harness();
    const run = h.orch.startReread(KEY);
    await vi.waitFor(() => expect(h.deps.rereadNodeConfig).toHaveBeenCalled());
    h.failRead('Another configuration read is in progress');
    await run;
    expect(nodeRereadStore.get(KEY)).toMatchObject({
      status: 'failed',
      reason: 'readError',
      message: 'Another configuration read is in progress',
    });
    expect(h.unlisten).toHaveBeenCalledTimes(1);
  });

  it('cancelReread sends the cancel for that node\'s current read id', async () => {
    const h = harness();
    const run = h.orch.startReread(KEY);
    await vi.waitFor(() => expect(h.deps.rereadNodeConfig).toHaveBeenCalled());

    await h.orch.cancelReread(KEY);
    expect(h.deps.cancelConfigReading).toHaveBeenCalledWith('read-1');
    h.finishRead({ kind: 'cancelled' });
    await run;
  });

  it('cancelReread does nothing when the node is not reading', async () => {
    const h = harness();
    await h.orch.cancelReread(KEY);
    expect(h.deps.cancelConfigReading).not.toHaveBeenCalled();
  });
});
