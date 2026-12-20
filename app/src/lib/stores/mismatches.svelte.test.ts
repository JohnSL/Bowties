import { describe, it, expect, beforeEach } from 'vitest';
import { mismatchesStore } from './mismatches.svelte';
import type { MismatchDto } from '$lib/api/reread';

const m = (nodeKey: string): MismatchDto => ({
  nodeKey, path: 'p', space: 253, offset: '0x00000010', elementPath: ['seg:0', 'elem:1'],
  kind: 'valueBreaksRule', effectiveValue: '9', rule: { kind: 'fixed', value: '5' },
  owner: { kind: 'channel', channelId: 'c', name: 'C', style: 's' }, restoreValue: '5',
  resolutions: ['restore'], explanations: [],
});

describe('mismatchesStore', () => {
  beforeEach(() => mismatchesStore.reset());

  it('replaces the list and records the applied revision', () => {
    expect(mismatchesStore.replace([m('A')], 3)).toBe(true);
    expect(mismatchesStore.list).toHaveLength(1);
    expect(mismatchesStore.revision).toBe(3);
  });

  it('ignores a stale revision (latest wins)', () => {
    mismatchesStore.replace([m('A')], 5);
    expect(mismatchesStore.replace([], 4)).toBe(false);
    expect(mismatchesStore.list).toHaveLength(1);
    expect(mismatchesStore.revision).toBe(5);
  });

  it('holds managed-field summaries per node and drops them on invalidate', () => {
    mismatchesStore.setManagedFields('020157000001', { owners: [] });
    expect(mismatchesStore.managedFields('020157000001')).toEqual({ owners: [] });
    mismatchesStore.invalidateManagedFields();
    expect(mismatchesStore.managedFields('020157000001')).toBeUndefined();
  });

  it('reset clears the list, summaries and revision', () => {
    mismatchesStore.replace([m('A')], 5);
    mismatchesStore.setManagedFields('A', { owners: [] });
    mismatchesStore.resetForNewLayout();
    expect(mismatchesStore.list).toEqual([]);
    expect(mismatchesStore.managedFields('A')).toBeUndefined();
    expect(mismatchesStore.revision).toBe(-1);
  });
});
