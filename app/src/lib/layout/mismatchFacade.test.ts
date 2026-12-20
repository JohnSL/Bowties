/** Spec 022 / S6 — mismatch reads on the layout facade, against real stores (no mocks). */

import { describe, it, expect, beforeEach } from 'vitest';
import { effectiveLayoutStore } from './effectiveLayoutStore.svelte';
import { effectiveNodeStore } from './effectiveNodeStore.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import type { MismatchDto, OwnerDto } from '$lib/api/reread';
import { editKeyForLeaf } from '$lib/utils/editKey';
import type { LeafConfigNode } from '$lib/types/nodeTree';

const NODE = '020157000001';
const CHANNEL: OwnerDto = { kind: 'channel', channelId: 'ch-1', name: 'Yard Lamp', style: 'output' };
const FACILITY: OwnerDto = { kind: 'facility', facilityId: 'f-1', name: 'Panel' };

function mismatch(over: Partial<MismatchDto> = {}): MismatchDto {
  return {
    nodeKey: NODE, path: 'seg:0/elem:3', space: 253, offset: '0x00000010', elementPath: ['seg:0', 'elem:3'],
    kind: 'valueBreaksRule', effectiveValue: '9', rule: { kind: 'fixed', value: '5' }, owner: CHANNEL,
    restoreValue: '5', resolutions: ['restore', 'changeSetup', 'leave'], explanations: ['Required by Yard Lamp'],
    ...over,
  };
}

const leaf = (space: number, address: number, path: string[]): LeafConfigNode => ({
  kind: 'leaf', name: 'Delay', description: null, elementType: 'int', address, size: 1, space,
  path, value: null, eventRole: null, constraints: null,
} as LeafConfigNode);

describe('effectiveLayoutStore mismatch reads (Spec 022 / S6)', () => {
  beforeEach(() => mismatchesStore.reset());

  it('lists mismatches for a node and for a channel owner', () => {
    mismatchesStore.replace([
      mismatch(),
      mismatch({ nodeKey: '020157000002', owner: FACILITY }),
      mismatch({ path: 'seg:0/elem:4', offset: '0x00000011', owner: { ...CHANNEL, channelId: 'ch-2' } }),
    ], 1);

    expect(effectiveLayoutStore.mismatchesForNode('02.01.57.00.00.01')).toHaveLength(2);
    expect(effectiveLayoutStore.mismatchesForChannel('ch-1').map((m) => m.path)).toEqual(['seg:0/elem:3']);
    expect(effectiveLayoutStore.mismatchesForChannel('nope')).toEqual([]);
  });

  it('reports a leaf status by space and address, with the expected value, explanations and owner', () => {
    mismatchesStore.replace([mismatch()], 1);

    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(253, 16, ['seg:0', 'elem:3']))).toEqual({
      expected: '5', explanations: ['Required by Yard Lamp'], owner: CHANNEL, mismatch: mismatch(),
    });
    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(253, 17, ['seg:0', 'elem:9']))).toBeNull();
    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(251, 16, ['seg:1', 'elem:3']))).toBeNull();
  });

  it('describes a restricted and a not-in rule in the expected text', () => {
    mismatchesStore.replace([mismatch({ rule: { kind: 'restricted', allowed: ['1', '2'] } })], 1);
    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(253, 16, []))?.expected).toBe('1 or 2');
    mismatchesStore.replace([mismatch({ rule: { kind: 'notIn', denied: ['0'] } })], 2);
    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(253, 16, []))?.expected).toBe('not 0');
  });

  it('is not an unsaved layer: a mismatch changes neither isDirty nor the dirty breakdown', () => {
    const before = { ...effectiveNodeStore.dirtyBreakdown };
    mismatchesStore.replace([mismatch()], 1);

    expect(effectiveNodeStore.isDirty).toBe(false);
    expect(effectiveNodeStore.dirtyBreakdown).toEqual(before);
    const layers = effectiveNodeStore.fieldChangeLayers(editKeyForLeaf(NODE, 253, 16), leaf(253, 16, ['seg:0', 'elem:3']));
    expect(layers).toEqual([]);
    expect(effectiveNodeStore.hasUnsavedLayer(layers)).toBe(false);
  });

  it('serves managed fields from the store and asks for them once when missing', () => {
    const asked: string[] = [];
    mismatchesStore.setDemandHandler((key) => asked.push(key));

    expect(effectiveLayoutStore.managedFieldsForNode('02.01.57.00.00.01')).toBeUndefined();
    expect(asked).toEqual([NODE]);

    mismatchesStore.setManagedFields(NODE, { owners: [{ owner: CHANNEL, fields: [{ path: 'p', label: 'L' }] }] });
    expect(effectiveLayoutStore.managedFieldsForNode(NODE)?.owners).toHaveLength(1);
    expect(asked).toEqual([NODE]);
    mismatchesStore.setDemandHandler(null);
  });
});
