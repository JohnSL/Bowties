import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import type { MismatchDto } from '$lib/api/reread';
import { configChangesStore } from '$lib/stores/configChanges.svelte';
import { nodeRereadStore } from '$lib/stores/nodeReread.svelte';
import { nodeTreeStore } from '$lib/stores/nodeTree.svelte';
import { editKeyForLeaf } from '$lib/utils/editKey';
import type { LeafConfigNode } from '$lib/types/nodeTree';

import { restoreMismatch } from './mismatchResolutionOrchestrator';

const NODE_ID = '05.02.01.02.03.00';
const NODE_KEY = '050201020300';

function makeLeaf(overrides: Partial<LeafConfigNode> = {}): LeafConfigNode {
  return {
    kind: 'leaf',
    name: 'Input Function',
    description: null,
    elementType: 'int',
    address: 16,
    size: 1,
    space: 253,
    path: ['seg:0', 'elem:0'],
    value: { type: 'int', value: 3 },
    eventRole: null,
    constraints: null,
    ...overrides,
  } as LeafConfigNode;
}

function seedTree(leaf: LeafConfigNode): void {
  nodeTreeStore.setTree(NODE_ID, {
    nodeId: NODE_ID,
    identity: null,
    segments: [{ name: 'Seg', description: null, origin: 0, space: 253, children: [leaf] }],
  } as any);
}

function makeMismatch(overrides: Partial<MismatchDto> = {}): MismatchDto {
  return {
    nodeKey: NODE_KEY,
    path: 'Seg/Input Function',
    space: 253,
    offset: '0x00000010',
    elementPath: ['seg:0', 'elem:0'],
    kind: 'valueBreaksRule',
    effectiveValue: '3',
    rule: { kind: 'fixed', value: '1' },
    owner: {} as any,
    restoreValue: '1',
    resolutions: ['restore', 'leave'],
    ...overrides,
  } as MismatchDto;
}

describe('mismatchResolutionOrchestrator.restoreMismatch', () => {
  beforeEach(() => {
    nodeTreeStore.reset();
    configChangesStore.resetForNewLayout();
    nodeRereadStore.resetForNewLayout();
  });
  afterEach(() => {
    nodeTreeStore.reset();
    configChangesStore.resetForNewLayout();
    nodeRereadStore.resetForNewLayout();
  });

  it('stages the expected value as an unsaved draft and returns true', () => {
    const leaf = makeLeaf();
    seedTree(leaf);

    expect(restoreMismatch(makeMismatch())).toBe(true);

    expect(configChangesStore.visibleValue(editKeyForLeaf(NODE_KEY, 253, 16))).toEqual({ type: 'int', value: 1 });
  });

  it('stages Restore with the facility as the draft origin for a facility mismatch, and none for a channel mismatch', () => {
    seedTree(makeLeaf());

    expect(restoreMismatch(makeMismatch({ owner: { kind: 'facility', facilityId: 'f-1', name: 'Panel' } }))).toBe(true);
    expect(configChangesStore.draftEntries()).toEqual([
      { key: editKeyForLeaf(NODE_KEY, 253, 16), value: { type: 'int', value: 1 }, origin: { facilityId: 'f-1' } },
    ]);

    configChangesStore.resetForNewLayout();
    expect(restoreMismatch(makeMismatch({ owner: { kind: 'channel', channelId: 'c', name: 'C', style: 's' } }))).toBe(true);
    expect(configChangesStore.draftEntries()[0].origin).toBeUndefined();
  });

  it('stages a draft when a same-address field in another space already holds the expected value', () => {
    nodeTreeStore.setTree(NODE_ID, {
      nodeId: NODE_ID,
      identity: null,
      segments: [
        { name: 'Seg', description: null, origin: 0, space: 253, children: [makeLeaf()] },
        {
          name: 'Other',
          description: null,
          origin: 0,
          space: 251,
          children: [makeLeaf({ space: 251, path: ['seg:1', 'elem:0'], value: { type: 'int', value: 1 } })],
        },
      ],
    } as any);

    expect(restoreMismatch(makeMismatch())).toBe(true);

    expect(configChangesStore.draftEntries()).toEqual([
      { key: editKeyForLeaf(NODE_KEY, 253, 16), value: { type: 'int', value: 1 } },
    ]);
  });

  it('does nothing while any re-read is running', () => {
    seedTree(makeLeaf());
    nodeRereadStore.start('09.00.99.05.00.01', 'r1');

    expect(restoreMismatch(makeMismatch())).toBe(false);
    expect(configChangesStore.draftEntries()).toHaveLength(0);
  });

  it('does nothing when restore is not offered, has no value, or the leaf is gone', () => {
    seedTree(makeLeaf());

    expect(restoreMismatch(makeMismatch({ resolutions: ['leave'] }))).toBe(false);
    expect(restoreMismatch(makeMismatch({ restoreValue: null }))).toBe(false);
    expect(restoreMismatch(makeMismatch({ offset: '0x00000099' }))).toBe(false);
    expect(restoreMismatch(makeMismatch({ restoreValue: 'abc' }))).toBe(false);
    expect(configChangesStore.draftEntries()).toHaveLength(0);
  });
});
