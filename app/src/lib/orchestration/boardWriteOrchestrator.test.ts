import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { BoardDto, BoardWriteProgress, CompareResult, WriteResult } from '$lib/api/boardWrite';
import { boardWriteStore } from '$lib/stores/boardWrite.svelte';
import { BoardWriteOrchestrator, type BoardWriteDeps } from './boardWriteOrchestrator';

function harness(overrides: Partial<BoardWriteDeps> = {}) {
  let resolve: (r: CompareResult) => void = () => {};
  let reject: (e: unknown) => void = () => {};
  let n = 0;
  let resolveWrite: (r: WriteResult) => void = () => {};
  let rejectWrite: (e: unknown) => void = () => {};
  let report: (p: BoardWriteProgress) => void = () => {};
  const unlisten = vi.fn();
  const deps: BoardWriteDeps = {
    compareLayoutToBoards: vi.fn(
      (_runId: string) => new Promise<CompareResult>((res, rej) => { resolve = res; reject = rej; }),
    ),
    writeLayoutToBoards: vi.fn(
      (_runId: string) => new Promise<WriteResult>((res, rej) => { resolveWrite = res; rejectWrite = rej; }),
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
    /** Wait until the backend has been asked to write. */
    writeInvoked: () => vi.waitFor(() => expect(deps.writeLayoutToBoards).toHaveBeenCalledTimes(1)),
    finishWrite: (r: WriteResult) => resolveWrite(r),
    failWriteWith: (e: unknown) => rejectWrite(e),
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

describe('BoardWriteOrchestrator overwrite', () => {
  const KEY = '020157000001';
  const difference = {
    path: ['A'], space: 253, offset: '0x00000000', elementType: 'int' as const, boardValue: '1', layoutValue: '2',
  };
  const DIFFERENT: BoardDto[] = [{ nodeKey: KEY, status: 'compared', differences: [difference], notComparableCount: 0 }];
  const WRITTEN = [{ nodeKey: KEY, total: 1, written: 1, failures: [] }];

  beforeEach(() => {
    boardWriteStore.resetForNewLayout();
  });

  async function compared(h: ReturnType<typeof harness>, boards: BoardDto[] = DIFFERENT) {
    const run = h.orch.start();
    await h.invoked();
    h.finish({ kind: 'complete', boards });
    await run;
  }

  it('writes under a fresh run id, records progress and shows the results', async () => {
    const h = harness();
    await compared(h);
    h.unlisten.mockClear();

    const run = h.orch.overwrite();
    expect(boardWriteStore.state).toEqual({ phase: 'writing', runId: 'run-2', boards: [] });
    await h.writeInvoked();
    expect(h.deps.writeLayoutToBoards).toHaveBeenCalledWith('run-2');

    h.report({ runId: 'run-2', stage: 'writing', kind: 'started', nodeKeys: [KEY] });
    expect(boardWriteStore.state).toMatchObject({ boards: [{ nodeKey: KEY, status: 'waiting' }] });

    h.finishWrite({ kind: 'finished', boards: WRITTEN });
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'written', boards: WRITTEN });
    expect(h.unlisten).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['there is no comparison', null],
    ['no board differs', [{ nodeKey: KEY, status: 'compared', differences: [], notComparableCount: 0 }] as BoardDto[]],
  ])('does nothing when %s', async (_name, boards) => {
    const h = harness();
    if (boards) await compared(h, boards);
    const before = boardWriteStore.state;
    await h.orch.overwrite();
    expect(boardWriteStore.state).toEqual(before);
    expect(h.deps.writeLayoutToBoards).not.toHaveBeenCalled();
  });

  it.each([
    ['a failed write', (h: ReturnType<typeof harness>) => h.finishWrite({ kind: 'failed', message: 'Layout changed' }), 'Layout changed'],
    ['a thrown error', (h: ReturnType<typeof harness>) => h.failWriteWith('ipc broke'), 'ipc broke'],
  ])('maps %s to failed', async (_name, end, message) => {
    const h = harness();
    await compared(h);
    const run = h.orch.overwrite();
    await h.writeInvoked();
    end(h);
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message });
  });

  it('ignores another overwrite, start, compare again and cancel while writing', async () => {
    const h = harness();
    await compared(h);
    void h.orch.overwrite();
    await h.writeInvoked();

    await h.orch.overwrite();
    await h.orch.start();
    await h.orch.compareAgain();
    await h.orch.cancel();

    expect(boardWriteStore.state).toEqual({ phase: 'writing', runId: 'run-2', boards: [] });
    expect(h.deps.writeLayoutToBoards).toHaveBeenCalledTimes(1);
    expect(h.deps.compareLayoutToBoards).toHaveBeenCalledTimes(1);
    expect(h.deps.cancelConfigReading).not.toHaveBeenCalled();
  });

  it('sends nothing when the layout is reset while subscribing', async () => {
    const h = harness();
    await compared(h);
    const unlisten = vi.fn();
    let subscribe: () => void = () => {};
    vi.mocked(h.deps.listenBoardWriteProgress).mockImplementation(
      () => new Promise((res) => { subscribe = () => res(unlisten); }),
    );

    const run = h.orch.overwrite();
    await h.orch.cancel();
    boardWriteStore.resetForNewLayout();
    subscribe();
    await run;

    expect(h.deps.writeLayoutToBoards).not.toHaveBeenCalled();
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it('compareAgain() compares from the results', async () => {
    const h = harness();
    await compared(h);
    const run = h.orch.overwrite();
    await h.writeInvoked();
    h.finishWrite({ kind: 'finished', boards: WRITTEN });
    await run;

    void h.orch.compareAgain();
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'run-3', boards: [] });
  });
});
