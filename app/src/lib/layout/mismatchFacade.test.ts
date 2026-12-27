/** Spec 022 / S6 — mismatch reads on the layout facade, against real stores (no mocks). */

import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { behaviorTemplatesStore } from '$lib/stores/behaviorTemplates.svelte';
import type { BehaviorTemplate } from '$lib/api/behaviorTemplates';

const TEMPLATE: BehaviorTemplate = {
  templateId: 'block-indicator', displayName: 'Block Indicator', mapping: [],
  slots: [{ label: 'input', displayLabel: 'block', kind: 'producer', requiredRole: 'block-occupancy', minChannels: 1, maxChannels: 1 }],
};
vi.mock('$lib/api/behaviorTemplates', () => ({ listBehaviorTemplates: async () => [TEMPLATE] }));
import { effectiveLayoutStore } from './effectiveLayoutStore.svelte';
import { effectiveNodeStore } from './effectiveNodeStore.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import { nodeTreeStore } from '$lib/stores/nodeTree.svelte';
import { channelsStore } from '$lib/stores/channels.svelte';
import { nodeInfoStore } from '$lib/stores/nodeInfo';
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
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [
      mismatch(),
      mismatch({ nodeKey: '020157000002', owner: FACILITY }),
      mismatch({ path: 'seg:0/elem:4', offset: '0x00000011', owner: { ...CHANNEL, channelId: 'ch-2' } }),
    ] }, 1);

    expect(effectiveLayoutStore.mismatchesForNode('02.01.57.00.00.01')).toHaveLength(2);
    expect(effectiveLayoutStore.mismatchesForChannel('ch-1').map((m) => m.path)).toEqual(['seg:0/elem:3']);
    expect(effectiveLayoutStore.mismatchesForChannel('nope')).toEqual([]);
  });

  it('exposes a signal channel\'s board pins by channel id', () => {
    mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [], signalBoardPins: { 'ch-sig': [{ lamp: 'stop', pin: 8 }, { lamp: 'clear', pin: null }] } }, 1);

    expect(effectiveLayoutStore.signalBoardPins('ch-sig')).toEqual([{ lamp: 'stop', pin: 8 }, { lamp: 'clear', pin: null }]);
    expect(effectiveLayoutStore.signalBoardPins('ch-other')).toBeUndefined();
  });

  it('reports a leaf status by space and address, with the expected value, explanations and owner', () => {
    mismatchesStore.replace({ mismatches: [mismatch()], unchecked: [], pinClashes: [] }, 1);

    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(253, 16, ['seg:0', 'elem:3']))).toEqual({
      expected: '5', explanations: ['Required by Yard Lamp'], owner: CHANNEL, mismatch: mismatch(),
    });
    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(253, 17, ['seg:0', 'elem:9']))).toBeNull();
    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(251, 16, ['seg:1', 'elem:3']))).toBeNull();
  });

  it('describes a restricted and a not-in rule in the expected text', () => {
    mismatchesStore.replace({ mismatches: [mismatch({ rule: { kind: 'restricted', allowed: ['1', '2'] } })], unchecked: [], pinClashes: [] }, 1);
    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(253, 16, []))?.expected).toBe('1 or 2');
    mismatchesStore.replace({ mismatches: [mismatch({ rule: { kind: 'notIn', denied: ['0'] } })], unchecked: [], pinClashes: [] }, 2);
    expect(effectiveLayoutStore.mismatchAt(NODE, leaf(253, 16, []))?.expected).toBe('not 0');
  });

  it('is not an unsaved layer: a mismatch changes neither isDirty nor the dirty breakdown', () => {
    const before = { ...effectiveNodeStore.dirtyBreakdown };
    mismatchesStore.replace({ mismatches: [mismatch()], unchecked: [], pinClashes: [] }, 1);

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

  it('lists mismatches a facility owns, and includes them in the node reads', () => {
    mismatchesStore.replace({ unchecked: [], pinClashes: [], mismatches: [
      mismatch(),
      mismatch({ path: 'seg:0/elem:5', offset: '0x00000012', owner: FACILITY }),
      mismatch({ path: 'seg:0/elem:6', offset: '0x00000013', owner: { ...FACILITY, facilityId: 'f-2' } }),
    ] }, 1);

    expect(effectiveLayoutStore.mismatchesForFacility('f-1').map((m) => m.path)).toEqual(['seg:0/elem:5']);
    expect(effectiveLayoutStore.mismatchesForFacility('nope')).toEqual([]);
    expect(effectiveLayoutStore.mismatchesForNode(NODE).map((m) => m.path)).toEqual(['seg:0/elem:3', 'seg:0/elem:5', 'seg:0/elem:6']);
  });

  const unchecked = (facilityId: string, nodeKeys: string[]) => ({
    facilityId, name: facilityId, nodeKeys, reason: 'signalWiringMissing' as const, detail: 'd',
  });

  it('lists the facilities that could not be checked, by node and by facility', () => {
    mismatchesStore.replace({ mismatches: [], pinClashes: [], unchecked: [
      unchecked('f-1', ['02.01.57.00.00.01', '020157000009']),
      unchecked('f-2', ['020157000002']),
    ] }, 1);

    expect(effectiveLayoutStore.uncheckedForNode(NODE).map((u) => u.facilityId)).toEqual(['f-1']);
    expect(effectiveLayoutStore.uncheckedForNode('02.01.57.00.00.02').map((u) => u.facilityId)).toEqual(['f-2']);
    expect(effectiveLayoutStore.uncheckedForNode('020157000077')).toEqual([]);
    expect(effectiveLayoutStore.uncheckedForFacility('f-2')).toHaveLength(1);
    expect(effectiveLayoutStore.uncheckedForFacility('nope')).toEqual([]);
  });

  it('lists the pin clashes of a facility', () => {
    const clash = (facilityId: string, pin: number) => ({
      facilityId, entryId: 'e', nodeKey: NODE, pin, claimant: { kind: 'directLamp' as const, row: 1 },
    });
    mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [clash('f-1', 3), clash('f-2', 4)] }, 1);

    expect(effectiveLayoutStore.pinClashesForFacility('f-1').map((c) => c.pin)).toEqual([3]);
    expect(effectiveLayoutStore.pinClashesForFacility('nope')).toEqual([]);
  });

  it('does not change Facility Status: mismatches, unchecked state and pin clashes are not status inputs', async () => {
    await behaviorTemplatesStore.loadBehaviorTemplates();
    facilitiesStore.hydrateBaseline([
      { facilityId: 'f-1', templateId: 'block-indicator', name: 'Panel', slotBindings: { input: ['ch-1'] } },
      { facilityId: 'f-2', templateId: 'block-indicator', name: 'Empty', slotBindings: { input: [] } },
    ]);
    const before = [effectiveLayoutStore.facilityStatus('f-1'), effectiveLayoutStore.facilityStatus('f-2')];
    const panelBefore = effectiveLayoutStore.panelStatus('f-1');

    mismatchesStore.replace({
      mismatches: [mismatch({ owner: FACILITY })],
      unchecked: [unchecked('f-1', [NODE])],
      pinClashes: [{ facilityId: 'f-1', entryId: 'e', nodeKey: NODE, pin: 3, claimant: { kind: 'directLamp', row: 1 } }],
    }, 1);

    expect(before).toEqual(['Wired', 'Incomplete']);
    expect([effectiveLayoutStore.facilityStatus('f-1'), effectiveLayoutStore.facilityStatus('f-2')]).toEqual(before);
    expect(effectiveLayoutStore.panelStatus('f-1')).toEqual(panelBefore);
    facilitiesStore.reset();
    behaviorTemplatesStore.reset();
  });
  describe('facilityWarnings', () => {
    const PIN_MAP = [{ value: 8, label: '#8 H2-L' }, { value: 10, label: '#10 H3-Y' }];
    const abs = (facilityId = 'f-1') => ({
      facilityId, templateId: 'automatic-block-signals', name: 'Main ABS', slotBindings: {},
      blockSignals: { settings: { signalType: 'searchlightTwoLed' }, signals: [{ signalId: 'sig-a', name: 'B3 East' }] },
    }) as any;
    const panel = () => ({
      facilityId: 'f-2', templateId: 'panel', name: 'Yard', slotBindings: {},
      panel: { litWhen: 'occupied', entries: [{ entryId: 'e1', blockId: 'blk-1' }] },
    }) as any;

    beforeEach(() => {
      nodeTreeStore.reset();
      channelsStore.reset();
      nodeTreeStore.setTree(NODE, {
        nodeId: NODE, identity: null, connectorProfile: null,
        segments: [{
          name: 'Mast', description: null, origin: 0, space: 253,
          children: [{
            kind: 'leaf', name: 'Lamp Selection', description: null, elementType: 'int', address: 16, size: 1, space: 253,
            path: ['seg:0', 'elem:0'], value: null, eventRole: null,
            constraints: { min: null, max: null, defaultValue: null, mapEntries: PIN_MAP },
          }],
        }],
      } as any);
      nodeInfoStore.set(new Map([[NODE, {} as any]]));
      facilitiesStore.hydrateBaseline([abs(), panel()]);
    });

    afterEach(() => {
      nodeInfoStore.set(new Map());
      nodeTreeStore.reset();
      channelsStore.reset();
      facilitiesStore.reset();
    });

    const drift = (over: Partial<MismatchDto> = {}) => mismatch({
      owner: { kind: 'facility', facilityId: 'f-1', name: 'Main ABS', partId: 'sig-a' },
      effectiveValue: '8', rule: { kind: 'fixed', value: '10' }, restoreValue: '10',
      elementPath: ['seg:0', 'elem:0'], ...over,
    });

    it('describes a mismatch with the field label, option-list values and the part name', () => {
      mismatchesStore.replace({ mismatches: [drift()], unchecked: [], pinClashes: [] }, 1);

      expect(effectiveLayoutStore.facilityWarnings('f-1')).toEqual([{
        kind: 'mismatch', nodeKey: NODE, space: 253, address: 16, label: 'Mast.Lamp Selection',
        boardValue: '#8 H2-L', savedValue: '#10 H3-Y', restorable: true, partName: 'B3 East', partId: 'sig-a', role: null,
      }]);
    });

    it('names the field by the domain role the emit stage set, not by its CDI label', () => {
      mismatchesStore.replace({ mismatches: [drift({
        owner: { kind: 'facility', facilityId: 'f-1', name: 'Main ABS', partId: 'sig-a', role: { kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' } },
      })], unchecked: [], pinClashes: [] }, 1);

      expect(effectiveLayoutStore.facilityWarnings('f-1')[0]).toMatchObject({ kind: 'mismatch', label: 'Red lamp · Stop', role: { kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' }, partId: 'sig-a' });
      expect(effectiveLayoutStore.mismatchFieldLabel(drift({
        owner: { kind: 'facility', facilityId: 'f-1', name: 'Main ABS', role: { kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' } },
      }))).toBe('Red lamp · Stop');
    });

    it('names a panel part by its block and marks a mismatch without Restore', () => {
      mismatchesStore.replace({ mismatches: [drift({
        owner: { kind: 'facility', facilityId: 'f-2', name: 'Yard', partId: 'e1' },
        resolutions: ['changeSetup', 'leave'],
      })], unchecked: [], pinClashes: [] }, 1);
      channelsStore.hydrateBaseline([{ id: 'blk-1', name: 'Block One' } as any]);

      const [warning] = effectiveLayoutStore.facilityWarnings('f-2');
      expect(warning).toMatchObject({ kind: 'mismatch', restorable: false, partName: 'Block One' });
    });

    it('has no part name when the mismatch names no part', () => {
      mismatchesStore.replace({ mismatches: [drift({ owner: { kind: 'facility', facilityId: 'f-1', name: 'Main ABS' } })], unchecked: [], pinClashes: [] }, 1);
      expect(effectiveLayoutStore.facilityWarnings('f-1')[0]).toMatchObject({ partName: null, partId: null, role: null });
    });

    it('describes pin clashes by structured claimant, its resolved part name and the board pin label', () => {
      const clash = (claimant: any) => ({ facilityId: 'f-2', entryId: 'e1', nodeKey: NODE, pin: 8, claimant });
      const mast = { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Main ABS' }, partId: 'sig-a', lamp: 'stop' };
      const outside = { kind: 'directLamp', row: 4, description: 'Yard lamp' };
      mismatchesStore.replace({ mismatches: [], unchecked: [], pinClashes: [clash(mast), clash(outside)] }, 1);

      const warnings = effectiveLayoutStore.facilityWarnings('f-2');
      expect(warnings[0]).toMatchObject({ kind: 'pinClash', claimant: mast, claimantPartName: 'B3 East', entryId: 'e1', nodeKey: NODE, pin: 8, pinLabel: '#8 H2-L' });
      expect(warnings[1]).toMatchObject({ claimant: outside, claimantPartName: null });
    });

    it('resolves the part name of a claimant: a signal by its id, a panel block by its entry id', () => {
      expect(effectiveLayoutStore.claimantPartName({ kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Main ABS' }, partId: 'sig-a' })).toBe('B3 East');
      expect(effectiveLayoutStore.claimantPartName({ kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Main ABS' }, partId: 'nope' })).toBeNull();
      expect(effectiveLayoutStore.claimantPartName({ kind: 'mast', mast: 1, partId: 'sig-a' })).toBeNull();
      expect(effectiveLayoutStore.claimantPartName({ kind: 'directLamp', row: 1, facility: { facilityId: 'zz', name: 'X' }, partId: 'sig-a' })).toBeNull();
    });

    it("names a claimant's lamp and a warning's lamp from the owning facility's signal type, not the warned one's", () => {
      const position = { ...abs('f-3'), name: 'East Signals' };
      position.blockSignals = { settings: { signalType: 'positionLight' }, signals: [{ signalId: 'sig-p', name: 'B1 East' }] };
      facilitiesStore.hydrateBaseline([abs(), panel(), position]);
      const claimant = { kind: 'mast' as const, mast: 1, facility: { facilityId: 'f-3', name: 'East Signals' }, partId: 'sig-p', lamp: 'stop' as const };
      mismatchesStore.replace({
        mismatches: [drift({ owner: { kind: 'facility', facilityId: 'f-3', name: 'East Signals', partId: 'sig-p', role: { kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' } } })],
        pinClashes: [{ facilityId: 'f-2', entryId: 'e1', nodeKey: NODE, pin: 8, claimant }],
        unchecked: [{ facilityId: 'f-3', name: 'East Signals', nodeKeys: [NODE], reason: 'signalLampMixed', detail: 'd', partId: 'sig-p', lamp: 'stop' }],
      }, 1);

      expect(effectiveLayoutStore.claimantSignalType(claimant)).toBe('positionLight');
      expect(effectiveLayoutStore.claimantSignalType({ kind: 'mast', mast: 1 })).toBeNull();
      expect(effectiveLayoutStore.facilityWarnings('f-2')[0]).toMatchObject({ kind: 'pinClash', claimantSignalType: 'positionLight' });
      const [mismatched, uncheckedWarning] = effectiveLayoutStore.facilityWarnings('f-3');
      expect(mismatched).toMatchObject({ kind: 'mismatch', label: 'Horizontal row · Stop' });
      expect(uncheckedWarning).toMatchObject({ kind: 'unchecked', signalType: 'positionLight' });
    });

    it('describes a facility that could not be checked', () => {
      mismatchesStore.replace({ mismatches: [], pinClashes: [], unchecked: [unchecked('f-1', [NODE])] }, 1);
      expect(effectiveLayoutStore.facilityWarnings('f-1')).toEqual([
        { kind: 'unchecked', reason: 'signalWiringMissing', detail: 'd' },
      ]);
      expect(effectiveLayoutStore.facilityWarnings('f-2')).toEqual([]);
    });
  });
});
