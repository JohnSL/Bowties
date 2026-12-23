import { describe, it, expect, beforeEach } from 'vitest';
import type { OfflineNodeSnapshot } from '$lib/api/layout';
import { layoutNodeSnapshotsStore } from './layoutNodeSnapshots.svelte';

function snap(nodeKey: string, capturedAt: string): OfflineNodeSnapshot {
  return {
    nodeKey,
    capturedAt,
    captureStatus: 'complete',
    missing: [],
    snip: {},
    config: {},
  } as unknown as OfflineNodeSnapshot;
}

describe('layoutNodeSnapshotsStore', () => {
  beforeEach(() => {
    layoutNodeSnapshotsStore.clear();
  });

  it('starts empty', () => {
    expect(layoutNodeSnapshotsStore.hasAny).toBe(false);
    expect(layoutNodeSnapshotsStore.snapshots).toHaveLength(0);
  });

  it('replace() holds the snapshots wholesale and replaces prior content', () => {
    layoutNodeSnapshotsStore.replace([snap('020157000001', 't1'), snap('020157000002', 't2')]);
    expect(layoutNodeSnapshotsStore.hasAny).toBe(true);
    expect(layoutNodeSnapshotsStore.snapshots).toHaveLength(2);

    layoutNodeSnapshotsStore.replace([snap('020157000003', 't3')]);
    expect(layoutNodeSnapshotsStore.snapshots.map((s) => s.nodeKey)).toEqual(['020157000003']);
  });

  it('get() resolves by dotted or canonical key, and placeholder keys', () => {
    const ph = 'placeholder:11111111-2222-4333-8444-555555555555';
    layoutNodeSnapshotsStore.replace([snap('020157000001', 't1'), snap(ph, 'tp')]);
    expect(layoutNodeSnapshotsStore.get('02.01.57.00.00.01')?.capturedAt).toBe('t1');
    expect(layoutNodeSnapshotsStore.get('020157000001')?.capturedAt).toBe('t1');
    expect(layoutNodeSnapshotsStore.get(ph)?.capturedAt).toBe('tp');
    expect(layoutNodeSnapshotsStore.get('020157000009')).toBeUndefined();
  });

  it('resetForNewLayout() clears; resetForFreshLiveSession is not implemented (disconnect rehydrates from it)', () => {
    layoutNodeSnapshotsStore.replace([snap('020157000001', 't1')]);
    expect((layoutNodeSnapshotsStore as { resetForFreshLiveSession?: unknown }).resetForFreshLiveSession).toBeUndefined();
    layoutNodeSnapshotsStore.resetForNewLayout();
    expect(layoutNodeSnapshotsStore.hasAny).toBe(false);
  });

  it('replaceOne() swaps the entry with the same canonical key, keeping the others and the order', () => {
    layoutNodeSnapshotsStore.replace([snap('020157000001', 't1'), snap('020157000002', 't2')]);
    layoutNodeSnapshotsStore.replaceOne(snap('020157000001', 't1b'));
    expect(layoutNodeSnapshotsStore.snapshots.map((s) => [s.nodeKey, s.capturedAt])).toEqual([
      ['020157000001', 't1b'],
      ['020157000002', 't2'],
    ]);
  });

  it('replaceOne() appends when no entry has that key', () => {
    layoutNodeSnapshotsStore.replace([snap('020157000001', 't1')]);
    layoutNodeSnapshotsStore.replaceOne(snap('020157000002', 't2'));
    expect(layoutNodeSnapshotsStore.snapshots.map((s) => s.nodeKey)).toEqual(['020157000001', '020157000002']);
  });
});
