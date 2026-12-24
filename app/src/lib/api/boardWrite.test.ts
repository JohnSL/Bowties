import { describe, it, expect, vi, beforeEach } from 'vitest';

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

const { compareLayoutToBoards } = await import('$lib/api/boardWrite');

describe('board write IPC wrappers', () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it('compareLayoutToBoards sends the run id and returns the typed result', async () => {
    const result = { kind: 'complete', boards: [{ nodeKey: '020157000001', status: 'ready' }] };
    invokeMock.mockResolvedValue(result);
    await expect(compareLayoutToBoards('run-1')).resolves.toEqual(result);
    expect(invokeMock).toHaveBeenCalledWith('compare_layout_to_boards', { runId: 'run-1' });
  });
});
