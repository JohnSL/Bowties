import { describe, it, expect, vi, beforeEach } from 'vitest';

const invokeMock = vi.hoisted(() => vi.fn());

const listenMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

const { compareLayoutToBoards, listenBoardWriteProgress, writeLayoutToBoards } = await import(
  '$lib/api/boardWrite'
);

describe('board write IPC wrappers', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    listenMock.mockReset();
  });

  it('compareLayoutToBoards sends the run id and returns the typed result', async () => {
    const result = { kind: 'complete', boards: [{ nodeKey: '020157000001', status: 'compared', differences: [], notComparableCount: 0 }] };
    invokeMock.mockResolvedValue(result);
    await expect(compareLayoutToBoards('run-1')).resolves.toEqual(result);
    expect(invokeMock).toHaveBeenCalledWith('compare_layout_to_boards', { runId: 'run-1' });
  });

  it('writeLayoutToBoards sends the run id and returns the typed result', async () => {
    const result = { kind: 'finished', boards: [{ nodeKey: '020157000001', total: 2, written: 1, failures: [{ path: ['A'], message: 'refused' }] }] };
    invokeMock.mockResolvedValue(result);
    await expect(writeLayoutToBoards('run-1')).resolves.toEqual(result);
    expect(invokeMock).toHaveBeenCalledWith('write_layout_to_boards', { runId: 'run-1' });
  });

  it('listenBoardWriteProgress subscribes to board-write-progress and hands the payload to the handler', async () => {
    const payload = { runId: 'run-1', stage: 'reading', kind: 'advanced', nodeKey: '020157000001', done: 3, total: 10 };
    const unlisten = vi.fn();
    listenMock.mockImplementation(async (_event: string, cb: (e: { payload: unknown }) => void) => {
      cb({ payload });
      return unlisten;
    });
    const handler = vi.fn();
    await expect(listenBoardWriteProgress(handler)).resolves.toBe(unlisten);
    expect(listenMock).toHaveBeenCalledWith('board-write-progress', expect.any(Function));
    expect(handler).toHaveBeenCalledWith(payload);
  });
});
