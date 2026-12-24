import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { CompareResult } from '$lib/api/boardWrite';
import { boardWriteStore } from '$lib/stores/boardWrite.svelte';
import { BoardWriteOrchestrator, type BoardWriteDeps } from './boardWriteOrchestrator';

function harness(overrides: Partial<BoardWriteDeps> = {}) {
  let resolve: (r: CompareResult) => void = () => {};
  let reject: (e: unknown) => void = () => {};
  let n = 0;
  const deps: BoardWriteDeps = {
    compareLayoutToBoards: vi.fn(
      (_runId: string) => new Promise<CompareResult>((res, rej) => { resolve = res; reject = rej; }),
    ),
    cancelConfigReading: vi.fn(async (_runId: string) => {}),
    hasUnsavedChanges: () => false,
    newRunId: () => `run-${++n}`,
    ...overrides,
  };
  return {
    deps,
    orch: new BoardWriteOrchestrator(deps),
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
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'run-1' });
    expect(h.deps.compareLayoutToBoards).toHaveBeenCalledWith('run-1');

    const boards = [{ nodeKey: '020157000001', status: 'ready' as const }];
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
    expect(h.deps.compareLayoutToBoards).toHaveBeenCalledTimes(1);
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'run-1' });
  });

  it('maps a cancelled comparison to failed with a message', async () => {
    const h = harness();
    const run = h.orch.start();
    h.finish({ kind: 'cancelled' });
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'The comparison was cancelled.' });
  });

  it('maps a backend failure to its message', async () => {
    const h = harness();
    const run = h.orch.start();
    h.finish({ kind: 'failed', message: 'Another read is running' });
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'Another read is running' });
  });

  it('maps a thrown error to failed', async () => {
    const h = harness();
    const run = h.orch.start();
    h.failWith('ipc broke');
    await run;
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'ipc broke' });
  });

  it('compareAgain() runs a fresh comparison under a new run id', async () => {
    const h = harness();
    const first = h.orch.start();
    h.finish({ kind: 'failed', message: 'x' });
    await first;
    void h.orch.compareAgain();
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'run-2' });
  });

  it('cancel() cancels the running comparison by its run id, and only while comparing', async () => {
    const h = harness();
    await h.orch.cancel();
    expect(h.deps.cancelConfigReading).not.toHaveBeenCalled();

    void h.orch.start();
    await h.orch.cancel();
    expect(h.deps.cancelConfigReading).toHaveBeenCalledWith('run-1');
  });

  it('cancel() swallows a rejected cancel and leaves the comparison running', async () => {
    const h = harness({ cancelConfigReading: vi.fn(async () => { throw new Error('gone'); }) });
    void h.orch.start();
    await expect(h.orch.cancel()).resolves.toBeUndefined();
    expect(boardWriteStore.state.phase).toBe('comparing');
  });

  it('close() closes the dialog', async () => {
    const h = harness({ hasUnsavedChanges: () => true });
    await h.orch.start();
    h.orch.close();
    expect(boardWriteStore.isOpen).toBe(false);
  });
});
