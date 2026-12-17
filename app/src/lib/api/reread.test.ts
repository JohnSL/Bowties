import { describe, it, expect, vi, beforeEach } from 'vitest';

const invokeMock = vi.hoisted(() => vi.fn());
const listenMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

const { rereadNodeConfig, listenRereadProgress } = await import('$lib/api/reread');

describe('reread IPC wrappers', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    listenMock.mockReset();
  });

  it('rereadNodeConfig sends the canonical node id and read id and returns the typed result', async () => {
    const result = { kind: 'cancelled' };
    invokeMock.mockResolvedValue(result);
    await expect(rereadNodeConfig('02.01.57.00.00.01', 'read-9')).resolves.toEqual(result);
    expect(invokeMock).toHaveBeenCalledWith('reread_node_config', {
      nodeId: '020157000001',
      readId: 'read-9',
    });
  });

  it('listenRereadProgress subscribes to node-reread-progress and hands the payload to the handler', async () => {
    const unlisten = vi.fn();
    listenMock.mockImplementation(async (_event: string, cb: (e: { payload: unknown }) => void) => {
      cb({ payload: { nodeId: '020157000001', elementsRead: 1, totalElements: 4, percentage: 25 } });
      return unlisten;
    });
    const handler = vi.fn();
    const stop = await listenRereadProgress(handler);
    expect(listenMock).toHaveBeenCalledWith('node-reread-progress', expect.any(Function));
    expect(handler).toHaveBeenCalledWith({
      nodeId: '020157000001',
      elementsRead: 1,
      totalElements: 4,
      percentage: 25,
    });
    expect(stop).toBe(unlisten);
  });
});
