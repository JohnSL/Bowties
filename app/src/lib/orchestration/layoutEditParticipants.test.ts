import { describe, expect, it, vi } from 'vitest';

vi.mock('$lib/api/layout', async (importOriginal) => ({
  ...(await importOriginal<typeof import('$lib/api/layout')>()),
  discardCapturedChanges: vi.fn(async () => undefined),
}));

import { nodeRereadStore } from '$lib/stores/nodeReread.svelte';
import { capturedChangesStore } from '$lib/stores/capturedChanges.svelte';
import { effectiveNodeStore } from '$lib/layout/effectiveNodeStore.svelte';
import {
  layoutEditParticipants,
  discardSpecialPhaseBuckets,
  discardBucketExemptions,
} from './layoutEditParticipants';

function unclassifiedBuckets(buckets: object): string[] {
  const classified = new Set<string>([
    ...Object.values(layoutEditParticipants).map((participant) => participant.dirtyBucket),
    ...discardSpecialPhaseBuckets.pendingRevert,
    ...Object.keys(discardBucketExemptions),
  ]);
  return Object.keys(buckets).filter((bucket) => !classified.has(bucket));
}

describe('layout discard dirty-bucket coverage', () => {
  it('classifies every actual bucket and detects newly introduced buckets', () => {
    const breakdown = effectiveNodeStore.dirtyBreakdown;
    expect(unclassifiedBuckets(breakdown)).toEqual([]);
    expect(unclassifiedBuckets({ ...breakdown, newlyIntroducedBucket: 1 }))
      .toEqual(['newlyIntroducedBucket']);
    expect(layoutEditParticipants.capturedChanges.dirtyBucket).toBe('capturedChanges');
    expect(discardSpecialPhaseBuckets.pendingRevert).toEqual(['pendingDrafts', 'revertedPendingChanges']);
    expect(Object.keys(discardBucketExemptions).sort()).toEqual([
      'configChanges', 'configNodes', 'unsavedNewNodes', 'unsavedRemovedNodes', 'waitingPendingChanges',
    ]);
    for (const reason of Object.values(discardBucketExemptions)) expect(reason.trim()).not.toBe('');
  });
});

describe('capturedChanges discard participant', () => {
  it('drops the staged changes and the overview summary that listed them', async () => {
    nodeRereadStore.resetForNewLayout();
    nodeRereadStore.start('020157000001', 'r1');
    nodeRereadStore.succeed('020157000001', 'r1',
      { kind: 'changed', count: 1, valuesRead: 4, changes: [] }, 0);
    nodeRereadStore.start('020157000002', 'r2');
    nodeRereadStore.succeed('020157000002', 'r2', { kind: 'noChanges', valuesRead: 4 }, 0);
    capturedChangesStore.recordStaged('020157000001', Array.from({ length: 1 }, () => ({ space: null, address: null })));

    await layoutEditParticipants.capturedChanges.discard();

    expect(capturedChangesStore.hasChangesFor('020157000001')).toBe(false);
    expect(nodeRereadStore.get('020157000001')?.result).toBeUndefined();
    expect(nodeRereadStore.get('020157000002')?.result).toEqual({ kind: 'noChanges', valuesRead: 4 });
  });
});
