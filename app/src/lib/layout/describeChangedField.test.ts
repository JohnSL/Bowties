import { describe, it, expect, beforeEach } from 'vitest';
import { describeChangedField } from './index';
import { nodeTreeStore } from '$lib/stores/nodeTree.svelte';

const NODE = '020157000001';

function leaf(name: string, elementType: string, path: string[], constraints: unknown = null) {
  return {
    kind: 'leaf', name, description: null, elementType, address: path.length * 100 + Number(path[path.length - 1].split(':')[1]),
    size: 1, space: 253, path, value: null, eventRole: null, constraints,
  };
}

function seedTree() {
  nodeTreeStore.setTree(NODE, {
    nodeId: NODE, identity: null, connectorProfile: null,
    segments: [{
      name: 'Port I/O', description: null, origin: 0, space: 253,
      children: [
        leaf('Mode', 'int', ['seg:0', 'elem:0'], {
          min: null, max: null, defaultValue: null,
          mapEntries: [{ value: 0, label: 'Off' }, { value: 1, label: 'Steady' }],
        }),
        leaf('Note', 'string', ['seg:0', 'elem:1']),
      ],
    }],
  } as any);
}

describe('describeChangedField', () => {
  beforeEach(() => {
    nodeTreeStore.reset();
    seedTree();
  });

  it('labels the field and formats the values through its option list', () => {
    expect(describeChangedField(NODE, ['seg:0', 'elem:0'], '0', '1')).toEqual({
      label: 'Port I/O.Mode', was: 'Off', now: 'Steady',
    });
  });

  it('formats a string field and shows a dash for a missing value', () => {
    expect(describeChangedField(NODE, ['seg:0', 'elem:1'], 'a', null)).toEqual({
      label: 'Port I/O.Note', was: 'a', now: '—',
    });
  });

  it('returns null when the leaf is not in the live tree', () => {
    expect(describeChangedField(NODE, ['seg:0', 'elem:9'], '1', '2')).toBeNull();
    expect(describeChangedField(NODE, [], '1', '2')).toBeNull();
  });
});
