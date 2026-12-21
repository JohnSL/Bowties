import { describe, expect, it } from 'vitest';
import type { FacilityWarning } from '$lib/utils/facilityWarningText';
import { splitWarningsByPart, warnedPartIds, warningPartId, warningsForPart } from './facilityWarningParts';

const mismatch = (partId: string | null): FacilityWarning => ({
  kind: 'mismatch', nodeKey: '050101010101', space: 253, address: 16, label: 'Red lamp · Stop',
  boardValue: '#8', savedValue: '#10', restorable: true, partName: 'B3 East', partId, role: { kind: 'signalLamp', lamp: 'red', lampIndex: 1, aspect: 'stop' },
});
const clash: FacilityWarning = { kind: 'pinClash', entryId: 'e1', nodeKey: '050101010101', pin: 8, pinLabel: '#8', claimant: { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Test' }, partId: 's1', lamp: 'red' }, claimantPartName: 'B3 East' };
const unchecked: FacilityWarning = { kind: 'unchecked', reason: 'signalWiringMissing', detail: 'no signal wiring saved' };

describe('facility warnings grouped by part', () => {
  it('names the part a warning is about: a mismatch\'s part, a pin clash\'s entry, none for an unchecked facility', () => {
    expect(warningPartId(mismatch('sig-a'))).toBe('sig-a');
    expect(warningPartId(mismatch(null))).toBeNull();
    expect(warningPartId(clash)).toBe('e1');
    expect(warningPartId(unchecked)).toBeNull();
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
