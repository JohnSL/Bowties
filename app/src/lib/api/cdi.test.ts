import { describe, it, expect, vi, beforeEach } from 'vitest';

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

const { readAllConfigValues, cancelConfigReading } = await import('$lib/api/cdi');

describe('config read IPC wrappers', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
  });

  it('readAllConfigValues sends the read id with the canonical node id', async () => {
    await readAllConfigValues('02.01.57.00.00.01', 'read-1', undefined, 0, 2);
    expect(invokeMock).toHaveBeenCalledWith('read_all_config_values', {
      nodeId: '020157000001',
      readId: 'read-1',
      timeoutMs: undefined,
      nodeIndex: 0,
      totalNodes: 2,
    });
  });

  it('cancelConfigReading cancels the read with the given id', async () => {
    await cancelConfigReading('read-1');
    expect(invokeMock).toHaveBeenCalledWith('cancel_config_reading', { readId: 'read-1' });
  });
});
