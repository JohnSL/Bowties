import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { BoardWriteProgress, CompareResult } from '$lib/api/boardWrite';
import { boardWriteStore } from '$lib/stores/boardWrite.svelte';
import { BoardWriteOrchestrator, type BoardWriteDeps } from './boardWriteOrchestrator';

function harness(overrides: Partial<BoardWriteDeps> = {}) {
  let resolve: (r: CompareResult) => void = () => {};
  let reject: (e: unknown) => void = () => {};
  let n = 0;
  let report: (p: BoardWriteProgress) => void = () => {};
  const unlisten = vi.fn();
  const deps: BoardWriteDeps = {
    compareLayoutToBoards: vi.fn(
      (_runId: string) => new Promise<CompareResult>((res, rej) => { resolve = res; reject = rej; }),
    ),
    cancelConfigReading: vi.fn(async (_runId: string) => {}),
    listenBoardWriteProgress: vi.fn(async (handler: (p: BoardWriteProgress) => void) => {
      report = handler;
      return unlisten;
    }),
    hasUnsavedChanges: () => false,
    newRunId: () => `run-${++n}`,
    ...overrides,
  };
  return {
    deps,
    orch: new BoardWriteOrchestrator(deps),
    unlisten,
    report: (p: BoardWriteProgress) => report(p),
    /** Wait until the backend has been asked to compare. */
    invoked: (times = 1) => vi.waitFor(() => expect(deps.compareLayoutToBoards).toHaveBeenCalledTimes(times)),
    finish: (r: CompareResult) => resolve(r),
    failWith: (e: unknown) => reject(e),
  };
}

describe('BoardWriteOrchestrator', () => {
  beforeEach(() => {
    boardWriteStore.resetForNewLayout();
  });

  it('start() opens a comparison under a new run id and shows its boards', async () => {
    const h = harness();
    const run = h.orch.start();
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'run-1', boards: [] });
    await h.invoked();
    expect(h.deps.compareLayoutToBoards).toHaveBeenCalledWith('run-1');

    const boards = [{ nodeKey: '020157000001', status: 'skipped' as const, reason: 'Offline' }];
    h.finish({ kind: 'complete', boards });
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'compared', boards });
  });

  it('start() is refused with unsaved changes, without calling the backend', async () => {
    const h = harness({ hasUnsavedChanges: () => true });
    await h.orch.start();
    expect(boardWriteStore.state).toEqual({
      phase: 'blocked',
      message: 'Save or discard the unsaved changes, then choose the command again.',
    });
    expect(h.deps.compareLayoutToBoards).not.toHaveBeenCalled();
  });

  it('start() does nothing while a comparison is running', async () => {
    const h = harness();
    void h.orch.start();
    await h.orch.start();
    await h.invoked();
    expect(h.deps.compareLayoutToBoards).toHaveBeenCalledTimes(1);
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'run-1', boards: [] });
  });

  it('maps a cancelled comparison to failed with a message', async () => {
    const h = harness();
    const run = h.orch.start();
    await h.invoked();
    h.finish({ kind: 'cancelled' });
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'The comparison was cancelled.' });
  });

  it('maps a backend failure to its message', async () => {
    const h = harness();
    const run = h.orch.start();
    await h.invoked();
    h.finish({ kind: 'failed', message: 'Another read is running' });
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'Another read is running' });
  });

  it('maps a thrown error to failed', async () => {
    const h = harness();
    const run = h.orch.start();
    await h.invoked();
    h.failWith('ipc broke');
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'ipc broke' });
  });

  it('compareAgain() runs a fresh comparison under a new run id', async () => {
    const h = harness();
    const first = h.orch.start();
    await h.invoked();
    h.finish({ kind: 'failed', message: 'x' });
    await first;
    void h.orch.compareAgain();
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'run-2', boards: [] });
  });

  it('cancel() cancels the running comparison by its run id, and only while comparing', async () => {
    const h = harness();
    await h.orch.cancel();
    expect(h.deps.cancelConfigReading).not.toHaveBeenCalled();

    void h.orch.start();
    await h.invoked();
    await h.orch.cancel();
    expect(h.deps.cancelConfigReading).toHaveBeenCalledWith('run-1');
  });

  it('cancel() swallows a rejected cancel and leaves the comparison running', async () => {
    const h = harness({ cancelConfigReading: vi.fn(async () => { throw new Error('gone'); }) });
    void h.orch.start();
    await h.invoked();
    await expect(h.orch.cancel()).resolves.toBeUndefined();
    expect(boardWriteStore.state.phase).toBe('comparing');
  });

  const PROGRESS: BoardWriteProgress = {
    runId: 'run-1', stage: 'reading', kind: 'started', nodeKeys: ['020157000001'],
  };

  it('subscribes to progress before it asks the backend, and records it', async () => {
    const h = harness();
    void h.orch.start();
    await h.invoked();
    expect(vi.mocked(h.deps.listenBoardWriteProgress).mock.invocationCallOrder[0])
      .toBeLessThan(vi.mocked(h.deps.compareLayoutToBoards).mock.invocationCallOrder[0]);

    h.report(PROGRESS);
    expect(boardWriteStore.state).toEqual({
      phase: 'comparing',
      runId: 'run-1',
      boards: [{ nodeKey: '020157000001', percentage: 0, status: 'waiting' }],
    });
    expect(h.unlisten).not.toHaveBeenCalled();
  });

  it.each([
    ['completes', (h: ReturnType<typeof harness>) => h.finish({ kind: 'complete', boards: [] })],
    ['is cancelled', (h: ReturnType<typeof harness>) => h.finish({ kind: 'cancelled' })],
    ['fails', (h: ReturnType<typeof harness>) => h.finish({ kind: 'failed', message: 'x' })],
    ['throws', (h: ReturnType<typeof harness>) => h.failWith('ipc broke')],
  ])('unsubscribes when the run %s', async (_name, end) => {
    const h = harness();
    const run = h.orch.start();
    await h.invoked();
    end(h);
    await run;
    expect(h.unlisten).toHaveBeenCalledTimes(1);
  });

  it('compares without progress when subscribing fails', async () => {
    const h = harness({ listenBoardWriteProgress: vi.fn(async () => { throw new Error('no events'); }) });
    const run = h.orch.start();
    await h.invoked();
    h.finish({ kind: 'complete', boards: [] });
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'compared', boards: [] });
  });

  /** A harness whose subscription resolves only when `subscribe()` is called. */
  function slowSubscription() {
    const unlisten = vi.fn();
    const pending: Array<() => void> = [];
    const h = harness({
      listenBoardWriteProgress: vi.fn(
        () => new Promise<() => void>((res) => { pending.push(() => res(unlisten)); }),
      ),
    });
    return { h, unlisten, subscribe: () => pending.forEach((p) => p()) };
  }

  it('does not compare, and unsubscribes, when the layout is reset while subscribing', async () => {
    const { h, unlisten, subscribe } = slowSubscription();
    const run = h.orch.start();
    boardWriteStore.resetForNewLayout();
    subscribe();
    await run;
    expect(h.deps.compareLayoutToBoards).not.toHaveBeenCalled();
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it('ends as cancelled, without comparing, when cancelled while subscribing', async () => {
    const { h, unlisten, subscribe } = slowSubscription();
    const run = h.orch.start();
    await h.orch.cancel();
    subscribe();
    await run;
    expect(h.deps.compareLayoutToBoards).not.toHaveBeenCalled();
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'The comparison was cancelled.' });
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it('ignores a second start() while subscribing', async () => {
    const { h, subscribe } = slowSubscription();
    void h.orch.start();
    await h.orch.start();
    expect(h.deps.listenBoardWriteProgress).toHaveBeenCalledTimes(1);
    subscribe();
    await h.invoked();
  });

  it('close() closes the dialog', async () => {
    const h = harness({ hasUnsavedChanges: () => true });
    await h.orch.start();
    h.orch.close();
    expect(boardWriteStore.isOpen).toBe(false);
  });
});
