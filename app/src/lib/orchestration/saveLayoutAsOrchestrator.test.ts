import { describe, it, expect, vi } from 'vitest';
import { saveLayoutAs, type SaveLayoutAsArgs } from './saveLayoutAsOrchestrator';

const COPY = 'D:\\Layouts\\Yard 2';

function makeArgs(overrides: Partial<SaveLayoutAsArgs> = {}) {
  const calls: string[] = [];
  const args: SaveLayoutAsArgs = {
    name: ' Yard 2 ',
    path: COPY,
    switchToCopy: vi.fn(async (path: string) => {
      calls.push('switch');
      return {
        layoutId: 'Yard 2',
        rootPath: path,
        mode: 'offline_file' as const,
        capturedAt: null,
        pendingChangeCount: 3,
        layoutNodeKeys: ['0201570002D9'],
      };
    }),
    setActiveContext: vi.fn(() => { calls.push('context'); }),
    api: {
      addKnownLayout: vi.fn(async (entry) => { calls.push('register'); return [entry]; }),
    },
    store: { setEntries: vi.fn(), setBusy: vi.fn() },
    save: vi.fn(async () => { calls.push('save'); return 'saved'; }),
    ...overrides,
  };
  return { args, calls };
}

describe('saveLayoutAs', () => {
  it('switches to the copy, makes it the active layout, registers it, then saves into it', async () => {
    const { args, calls } = makeArgs();

    await expect(saveLayoutAs(args)).resolves.toBe('saved');

    expect(calls).toEqual(['switch', 'context', 'register', 'save']);
    expect(args.switchToCopy).toHaveBeenCalledWith(COPY);
    expect(args.setActiveContext).toHaveBeenCalledWith({
      layoutId: 'Yard 2',
      rootPath: COPY,
      mode: 'offline_file',
      capturedAt: undefined,
      pendingChangeCount: 3,
      layoutNodeIds: ['0201570002D9'],
    });
    expect(args.api.addKnownLayout).toHaveBeenCalledWith(
      expect.objectContaining({ name: 'Yard 2', path: COPY }),
    );
    expect(args.store.setEntries).toHaveBeenCalled();
    expect(args.save).toHaveBeenCalledWith(COPY);
  });

  it('changes nothing and saves nothing when the copy fails', async () => {
    const { args } = makeArgs({
      switchToCopy: vi.fn(async () => { throw new Error('folder is not empty'); }),
    });

    await expect(saveLayoutAs(args)).rejects.toThrow('folder is not empty');

    expect(args.setActiveContext).not.toHaveBeenCalled();
    expect(args.api.addKnownLayout).not.toHaveBeenCalled();
    expect(args.save).not.toHaveBeenCalled();
  });

  it('still saves into the copy when the layout list cannot be updated', async () => {
    const { args } = makeArgs({
      api: { addKnownLayout: vi.fn(async () => { throw new Error('registry'); }) },
    });

    await saveLayoutAs(args);

    expect(args.save).toHaveBeenCalledWith(COPY);
  });
});
