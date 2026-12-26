import { describe, it, expect, beforeEach } from 'vitest';
import { mismatchesStore } from './mismatches.svelte';
import type { LayoutCheckDto, MismatchDto } from '$lib/api/reread';

const m = (nodeKey: string): MismatchDto => ({
  nodeKey, path: 'p', space: 253, offset: '0x00000010', elementPath: ['seg:0', 'elem:1'],
  kind: 'valueBreaksRule', effectiveValue: '9', rule: { kind: 'fixed', value: '5' },
  owner: { kind: 'channel', channelId: 'c', name: 'C', style: 's' }, restoreValue: '5',
  resolutions: ['restore'], explanations: [],
});

const emptyCheck: LayoutCheckDto = { mismatches: [], unchecked: [], pinClashes: [] };
const withList = (list: MismatchDto[]): LayoutCheckDto => ({ ...emptyCheck, mismatches: list });

const EIGHT_AND_ONE = [{ lamp: 'stop' as const, pin: 8 }, { lamp: 'clear' as const, pin: 1 }];

describe('mismatchesStore', () => {
  beforeEach(() => mismatchesStore.reset());

  it('replaces the list and records the applied revision', () => {
    expect(mismatchesStore.replace(withList([m('A')]), 3)).toBe(true);
    expect(mismatchesStore.list).toHaveLength(1);
    expect(mismatchesStore.revision).toBe(3);
  });

  it('holds mismatches, unchecked facilities and pin clashes together under one revision, and an empty check clears all three', () => {
    const check: LayoutCheckDto = {
      mismatches: [m('A')],
      unchecked: [{ facilityId: 'f1', name: 'F', nodeKeys: ['A'], reason: 'signalWiringMissing', detail: 'd' }],
      pinClashes: [{ facilityId: 'f1', entryId: 'e1', nodeKey: 'A', pin: 3, claimant: { kind: 'directLamp', row: 2 } }],
    };
    expect(mismatchesStore.replace(check, 7)).toBe(true);
    expect(mismatchesStore.list).toHaveLength(1);
    expect(mismatchesStore.unchecked).toEqual(check.unchecked);
    expect(mismatchesStore.pinClashes).toEqual(check.pinClashes);
    expect(mismatchesStore.revision).toBe(7);

    mismatchesStore.replace(emptyCheck, 8);
    expect(mismatchesStore.list).toEqual([]);
    expect(mismatchesStore.unchecked).toEqual([]);
    expect(mismatchesStore.pinClashes).toEqual([]);
  });

  it('holds each signal channel\'s board pins, replaced on every check and cleared by reset', () => {
    mismatchesStore.replace({ ...emptyCheck, signalBoardPins: { 'ch-a': EIGHT_AND_ONE } }, 1);
    expect(mismatchesStore.signalBoardPins).toEqual({ 'ch-a': EIGHT_AND_ONE });

    mismatchesStore.replace(emptyCheck, 2);
    expect(mismatchesStore.signalBoardPins).toEqual({});

    mismatchesStore.replace({ ...emptyCheck, signalBoardPins: { 'ch-a': [{ lamp: 'stop' as const, pin: 3 }, { lamp: 'clear' as const, pin: null }] } }, 3);
    mismatchesStore.reset();
    expect(mismatchesStore.signalBoardPins).toEqual({});
  });

  it('ignores a stale revision (latest wins)', () => {
    mismatchesStore.replace(withList([m('A')]), 5);
    expect(mismatchesStore.replace(emptyCheck, 4)).toBe(false);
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
    mismatchesStore.replace(withList([m('A')]), 5);
    mismatchesStore.setManagedFields('A', { owners: [] });
    mismatchesStore.resetForNewLayout();
    expect(mismatchesStore.list).toEqual([]);
    expect(mismatchesStore.managedFields('A')).toBeUndefined();
    expect(mismatchesStore.revision).toBe(-1);
  });
});
