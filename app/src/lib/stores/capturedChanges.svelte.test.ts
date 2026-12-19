import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('$lib/api/layout', () => ({
  discardCapturedChanges: vi.fn(async () => undefined),
}));

import { discardCapturedChanges } from '$lib/api/layout';
import { capturedChangesStore } from './capturedChanges.svelte';

const none = { space: null, address: null };

describe('capturedChangesStore', () => {
  beforeEach(() => {
    capturedChangesStore.clear();
    vi.mocked(discardCapturedChanges).mockClear();
  });

  it('counts staged re-read changes per node and replaces on re-record', () => {
    capturedChangesStore.recordStaged('05.02.01.02.03.00', [none, none, none]);
    capturedChangesStore.recordStaged('050201020400', [none, none]);
    expect(capturedChangesStore.editCount).toBe(5);
    expect(capturedChangesStore.hasChangesFor('050201020300')).toBe(true);
    expect(capturedChangesStore.nodeKeys).toEqual(['050201020300', '050201020400']);

    capturedChangesStore.recordStaged('050201020300', [none]);
    expect(capturedChangesStore.editCount).toBe(3);

    capturedChangesStore.recordStaged('050201020300', []);
    expect(capturedChangesStore.hasChangesFor('050201020300')).toBe(false);
  });

  it('remembers which fields changed; added or removed leaves count but have no marker', () => {
    capturedChangesStore.recordStaged('05.02.01.02.03.00', [
      { space: 253, address: 16 },
      none,
    ]);
    expect(capturedChangesStore.editCount).toBe(2);
    expect(capturedChangesStore.hasChangeAt('050201020300', 253, 16)).toBe(true);
    expect(capturedChangesStore.hasChangeAt('050201020300', 253, 17)).toBe(false);
    expect(capturedChangesStore.hasChangeAt('050201020300', 251, 16)).toBe(false);
    expect(capturedChangesStore.hasChangeAt('050201020400', 253, 16)).toBe(false);
    capturedChangesStore.clear();
    expect(capturedChangesStore.hasChangeAt('050201020300', 253, 16)).toBe(false);
  });

  it('keeps the saved (old) value of each changed field', () => {
    capturedChangesStore.recordStaged('05.02.01.02.03.00', [
      { space: 253, address: 16, oldValue: '5' },
      { space: 253, address: 20, oldValue: null },
    ]);
    expect(capturedChangesStore.savedValueAt('050201020300', 253, 16)).toEqual({ raw: '5' });
    expect(capturedChangesStore.savedValueAt('050201020300', 253, 20)).toEqual({ raw: null });
    expect(capturedChangesStore.savedValueAt('050201020300', 253, 17)).toBeUndefined();
    capturedChangesStore.clear();
    expect(capturedChangesStore.savedValueAt('050201020300', 253, 16)).toBeUndefined();
  });

  it('discard drops backend captures then clears', async () => {
    capturedChangesStore.recordStaged('050201020300', [none, none]);
    await capturedChangesStore.discard();
    expect(discardCapturedChanges).toHaveBeenCalledTimes(1);
    expect(capturedChangesStore.editCount).toBe(0);
  });

  it('resetForNewLayout and resetForFreshLiveSession clear without IPC', () => {
    capturedChangesStore.recordStaged('050201020300', [none, none]);
    capturedChangesStore.resetForNewLayout();
    expect(capturedChangesStore.editCount).toBe(0);
    capturedChangesStore.recordStaged('050201020300', [none, none]);
    capturedChangesStore.resetForFreshLiveSession();
    expect(capturedChangesStore.editCount).toBe(0);
    expect(discardCapturedChanges).not.toHaveBeenCalled();
  });
});
