import { describe, expect, it } from 'vitest';
import type { FacilityWarning } from '$lib/utils/facilityWarningText';
import { withoutResolvedByEdit, splitWarningsByPart, warnedPartIds, warningPartId, warningsForPart } from './facilityWarningParts';

const mismatch = (partId: string | null): FacilityWarning => ({
  kind: 'mismatch', nodeKey: '050101010101', space: 253, address: 16, label: 'Red lamp · Stop',
  boardValue: '#8', savedValue: '#10', restorable: true, partName: 'B3 East', partId, role: { kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' },
});
const clash: FacilityWarning = { kind: 'pinClash', entryId: 'e1', nodeKey: '050101010101', pin: 8, pinLabel: '#8', claimant: { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Test' }, partId: 's1', lamp: 'stop' }, claimantPartName: 'B3 East', claimantSignalType: 'searchlightTwoLed' };
const unchecked: FacilityWarning = { kind: 'unchecked', reason: 'signalWiringMissing', detail: 'no signal wiring saved' };

describe('facility warnings grouped by part', () => {
  it('names the part a warning is about: a mismatch\'s part, a pin clash\'s entry, none for an unchecked facility', () => {
    expect(warningPartId(mismatch('sig-a'))).toBe('sig-a');
    expect(warningPartId(mismatch(null))).toBeNull();
    expect(warningPartId(clash)).toBe('e1');
    expect(warningPartId(unchecked)).toBeNull();
    expect(warningPartId({ ...unchecked, partId: 'sig-a' })).toBe('sig-a');
  });

  it('keeps warnings about no part, or about a part the editor does not show, in the general list', () => {
    const a = mismatch('sig-a');
    const gone = mismatch('sig-gone');
    const noPart = mismatch(null);
    const { general, byPart } = splitWarningsByPart([a, clash, unchecked, gone, noPart], ['sig-a', 'e1']);
    expect(general).toEqual([unchecked, gone, noPart]);
    expect(byPart.get('sig-a')).toEqual([a]);
    expect(byPart.get('e1')).toEqual([clash]);
  });
});

describe('one part, or which parts have warnings', () => {
  it('returns the warnings of one part, none for a part without any', () => {
    const a = mismatch('sig-a');
    expect(warningsForPart([a, clash, unchecked], 'sig-a')).toEqual([a]);
    expect(warningsForPart([a, clash, unchecked], 'sig-b')).toEqual([]);
  });

  it('lists the parts, of those shown, that have a warning', () => {
    expect(warnedPartIds([mismatch('sig-a'), clash, mismatch('sig-gone'), unchecked], ['sig-a', 'e1', 'sig-b'])).toEqual(['sig-a', 'e1']);
  });
});

describe('warnings the edit already resolves', () => {
  it("drops a clash whose part the editor holds on another pin, keeps one it still holds or does not hold", () => {
    const off = new Map([['e1', { nodeKey: '05.01.01.01.01.01', output: 7 }]]);
    const on = new Map([['e1', { nodeKey: '050101010101', output: 8 }]]);
    expect(withoutResolvedByEdit([clash, unchecked], off)).toEqual([unchecked]);
    expect(withoutResolvedByEdit([clash], on)).toEqual([clash]);
    expect(withoutResolvedByEdit([clash], new Map())).toEqual([clash]);
    expect(withoutResolvedByEdit([clash], undefined)).toEqual([clash]);
  });
});

describe('a mixed-lamp can\'t-check the edit picks a pin for', () => {
  const mixed: FacilityWarning = { kind: 'unchecked', reason: 'signalLampMixed', detail: 'mixed', partId: 'sig-a', lamp: 'stop' };

  it('drops it once the edit holds a pin for that signal lamp, keeps it for another lamp, signal or no pick', () => {
    expect(withoutResolvedByEdit([mixed, unchecked], undefined, new Map([['sig-a', { stop: 10 }]]))).toEqual([unchecked]);
    expect(withoutResolvedByEdit([mixed], undefined, new Map([['sig-a', { clear: 10 }]]))).toEqual([mixed]);
    expect(withoutResolvedByEdit([mixed], undefined, new Map([['sig-b', { stop: 10 }]]))).toEqual([mixed]);
    expect(withoutResolvedByEdit([mixed], undefined, new Map([['sig-a', { stop: null }]]))).toEqual([mixed]);
    expect(withoutResolvedByEdit([mixed], undefined, undefined)).toEqual([mixed]);
  });
});

describe('the Approach lamp in an edit', () => {
  it('drops a mixed yellow lamp only once the edit picks its pin', () => {
    const mixed = { kind: 'unchecked' as const, reason: 'signalLampMixed' as const, detail: 'd', partId: 'sig-1', lamp: 'approach' as const };
    expect(withoutResolvedByEdit([mixed], undefined, new Map([['sig-1', { stop: 1, clear: 2 }]]))).toEqual([mixed]);
    expect(withoutResolvedByEdit([mixed], undefined, new Map([['sig-1', { stop: 1, approach: 3, clear: 2 }]]))).toEqual([]);
  });
});
