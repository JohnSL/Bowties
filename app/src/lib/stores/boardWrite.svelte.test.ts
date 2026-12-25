import { describe, it, expect, beforeEach } from 'vitest';
import type { BoardDto } from '$lib/api/boardWrite';
import { boardWriteStore } from './boardWrite.svelte';

const BOARDS: BoardDto[] = [{ nodeKey: '020157000001', status: 'compared', differences: [], notComparableCount: 0 }];
const RUN = { runId: 'r1', stage: 'reading' as const };
const STARTED = { ...RUN, kind: 'started' as const, nodeKeys: ['020157000001', '020157000002'] };
const advanced = (nodeKey: string, done: number, total: number) => ({
  ...RUN, kind: 'advanced' as const, nodeKey, done, total,
});
const finished = (nodeKey: string, succeeded: boolean) => ({
  ...RUN, kind: 'finished' as const, nodeKey, succeeded,
});

describe('boardWriteStore', () => {
  beforeEach(() => {
    boardWriteStore.resetForNewLayout();
  });

  it('is closed until a command opens it', () => {
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });
    expect(boardWriteStore.isOpen).toBe(false);
  });

  it('block() opens with the refusal message', () => {
    boardWriteStore.block('Save first');
    expect(boardWriteStore.state).toEqual({ phase: 'blocked', message: 'Save first' });
    expect(boardWriteStore.isOpen).toBe(true);
  });

  it('start() then complete() shows the boards of that run', () => {
    boardWriteStore.start('r1');
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'r1', boards: [] });
    expect(boardWriteStore.isOpen).toBe(true);

    boardWriteStore.complete('r1', BOARDS);
    expect(boardWriteStore.state).toEqual({ phase: 'compared', boards: BOARDS });
    expect(boardWriteStore.isOpen).toBe(true);
  });

  it('fail() records the message of that run', () => {
    boardWriteStore.start('r1');
    boardWriteStore.fail('r1', 'Not connected');
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'Not connected' });
    expect(boardWriteStore.isOpen).toBe(true);
  });

  it('ignores a result for a run that is not the current one', () => {
    boardWriteStore.start('r2');
    boardWriteStore.complete('r1', BOARDS);
    boardWriteStore.fail('r1', 'old');
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'r2', boards: [] });
  });

  it('tracks each board of the current run, only while comparing', () => {
    boardWriteStore.reportProgress(STARTED);
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });

    const [a, b] = STARTED.nodeKeys;
    const boards = () => (boardWriteStore.state as { boards: unknown }).boards;
    boardWriteStore.start('r1');
    boardWriteStore.reportProgress(STARTED);
    expect(boards()).toEqual([
      { nodeKey: a, percentage: 0, status: 'waiting' },
      { nodeKey: b, percentage: 0, status: 'waiting' },
    ]);

    boardWriteStore.reportProgress(advanced(a, 1, 3));
    boardWriteStore.reportProgress({ ...advanced(a, 3, 3), runId: 'old' });
    expect(boards()).toEqual([
      { nodeKey: a, percentage: 33, status: 'reading' },
      { nodeKey: b, percentage: 0, status: 'waiting' },
    ]);

    boardWriteStore.reportProgress(finished(a, false));
    boardWriteStore.reportProgress(advanced(b, 0, 0));
    expect(boards()).toEqual([
      { nodeKey: a, percentage: 33, status: 'failed' },
      { nodeKey: b, percentage: 0, status: 'reading' },
    ]);

    boardWriteStore.reportProgress(finished(b, true));
    expect(boards()).toEqual([
      { nodeKey: a, percentage: 33, status: 'failed' },
      { nodeKey: b, percentage: 100, status: 'complete' },
    ]);

    boardWriteStore.complete('r1', BOARDS);
    boardWriteStore.reportProgress(STARTED);
    expect(boardWriteStore.state).toEqual({ phase: 'compared', boards: BOARDS });
  });

  it('refuses to close while comparing, and closes from every other phase', () => {
    boardWriteStore.start('r1');
    boardWriteStore.close();
    expect(boardWriteStore.state.phase).toBe('comparing');

    boardWriteStore.complete('r1', BOARDS);
    boardWriteStore.close();
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });

    boardWriteStore.block('Save first');
    boardWriteStore.close();
    expect(boardWriteStore.isOpen).toBe(false);

    boardWriteStore.start('r2');
    boardWriteStore.fail('r2', 'x');
    boardWriteStore.close();
    expect(boardWriteStore.isOpen).toBe(false);
  });

  it('resetForNewLayout() closes even while comparing, so a late result is dropped', () => {
    boardWriteStore.start('r1');
    boardWriteStore.resetForNewLayout();
    boardWriteStore.complete('r1', BOARDS);
    boardWriteStore.fail('r1', 'late');
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });
  });
});

describe('boardWriteStore writing', () => {
  const KEY = '020157000001';
  const DIFFERENT: BoardDto[] = [
    {
      nodeKey: KEY, status: 'compared', notComparableCount: 0,
      differences: [
        { path: ['A'], space: 253, offset: '0x00000000', elementType: 'int', boardValue: '1', layoutValue: '2' },
      ],
    },
    { nodeKey: '020157000002', status: 'compared', differences: [], notComparableCount: 0 },
    { nodeKey: '020157000003', status: 'skipped', reason: 'Offline' },
  ];
  const WRITTEN = [{ nodeKey: KEY, total: 1, written: 1, failures: [] }];
  const started = (runId: string, stage: 'reading' | 'writing') => ({
    runId, stage, kind: 'started' as const, nodeKeys: [KEY],
  });
  const compare = () => {
    boardWriteStore.start('r1');
    boardWriteStore.complete('r1', DIFFERENT);
  };

  beforeEach(() => {
    boardWriteStore.resetForNewLayout();
  });

  it('counts the boards to overwrite only while their differences are shown', () => {
    expect(boardWriteStore.overwriteCount).toBe(0);
    compare();
    expect(boardWriteStore.overwriteCount).toBe(1);
    boardWriteStore.startWrite('w1');
    expect(boardWriteStore.overwriteCount).toBe(0);
  });

  it('startWrite() starts only from a comparison', () => {
    boardWriteStore.startWrite('w1');
    boardWriteStore.start('r1');
    boardWriteStore.startWrite('w1');
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'r1', boards: [] });

    boardWriteStore.complete('r1', DIFFERENT);
    boardWriteStore.startWrite('w1');
    expect(boardWriteStore.state).toEqual({ phase: 'writing', runId: 'w1', boards: [] });
    expect(boardWriteStore.isOpen).toBe(true);
    expect(boardWriteStore.isRunning).toBe(true);
    expect(boardWriteStore.isCurrentRun('w1')).toBe(true);
  });

  it('applies progress only when the run id and stage fit the phase', () => {
    boardWriteStore.start('r1');
    boardWriteStore.reportProgress(started('r1', 'writing'));
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'r1', boards: [] });

    boardWriteStore.complete('r1', DIFFERENT);
    boardWriteStore.startWrite('w1');
    boardWriteStore.reportProgress(started('w1', 'reading'));
    boardWriteStore.reportProgress(started('old', 'writing'));
    expect(boardWriteStore.state).toEqual({ phase: 'writing', runId: 'w1', boards: [] });

    boardWriteStore.reportProgress(started('w1', 'writing'));
    expect(boardWriteStore.state).toEqual({
      phase: 'writing', runId: 'w1', boards: [{ nodeKey: KEY, percentage: 0, status: 'waiting' }],
    });
  });

  it('cannot be closed while writing, and completeWrite() shows the results', () => {
    compare();
    boardWriteStore.startWrite('w1');
    boardWriteStore.close();
    boardWriteStore.complete('w1', DIFFERENT);
    boardWriteStore.completeWrite('old', WRITTEN);
    expect(boardWriteStore.state.phase).toBe('writing');

    boardWriteStore.completeWrite('w1', WRITTEN);
    expect(boardWriteStore.state).toEqual({ phase: 'written', boards: WRITTEN });
    expect(boardWriteStore.isOpen).toBe(true);
    expect(boardWriteStore.isRunning).toBe(false);
    boardWriteStore.close();
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });
  });

  it('fail() records a failed write, and a late result after a reset is ignored', () => {
    compare();
    boardWriteStore.startWrite('w1');
    boardWriteStore.fail('w1', 'Nothing was written');
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'Nothing was written' });

    compare();
    boardWriteStore.startWrite('w2');
    boardWriteStore.resetForNewLayout();
    boardWriteStore.completeWrite('w2', WRITTEN);
    boardWriteStore.fail('w2', 'late');
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });
  });
});
