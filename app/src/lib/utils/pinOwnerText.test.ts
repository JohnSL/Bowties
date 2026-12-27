import { describe, expect, it } from 'vitest';
import type { PinClaimant } from '$lib/api/signaling';
import { alsoUsedByText, claimantNames, claimantText, conflictSubLabel, staleOwnClaimText } from './pinOwnerText';

const TEST = { facilityId: 'f-1', name: 'Test' };
const PANEL = { facilityId: 'p-1', name: 'Test Panel' };

describe('pin claimant words', () => {
  it('words the other users of a pin, in sentence and sub-label form', () => {
    expect(alsoUsedByText(['A', 'B'])).toBe('also used by A and B');
    expect(conflictSubLabel(['A', 'B'])).toBe('Also used by A and B');
  });
});

describe('claimantText', () => {
  it('names a facility mast by its signal, lamp and facility', () => {
    const mast: PinClaimant = { kind: 'mast', mast: 1, facility: TEST, partId: 's1', lamp: 'stop' };
    expect(claimantText(mast, 'B3 East', 'searchlightTwoLed')).toBe('B3 East · Red (Test)');
    expect(claimantText({ ...mast, lamp: 'clear' }, 'B3 East', 'searchlightTwoLed')).toBe('B3 East · Green (Test)');
    expect(claimantText({ ...mast, lamp: undefined }, 'B3 East', 'searchlightTwoLed')).toBe('B3 East (Test)');
  });

  it("names a mast's lamp after the owning facility's signal type", () => {
    const mast: PinClaimant = { kind: 'mast', mast: 1, facility: TEST, partId: 's1', lamp: 'stop' };
    expect(claimantText(mast, 'B1 East', 'positionLight')).toBe('B1 East · Horizontal row (Test)');
    expect(claimantText(mast, 'B1 East', 'colorPositionLight')).toBe('B1 East · Red pair (Test)');
    expect(claimantText(mast, 'B1 East', null)).toBe('B1 East (Test)');
    expect(staleOwnClaimText('B1 East', mast, 'positionLight')).toBe('B1 East · Horizontal row, until Done');
  });

  it('names a facility direct lamp by its block and facility', () => {
    expect(claimantText({ kind: 'directLamp', row: 4, facility: PANEL, partId: 'e1' }, 'B4', null)).toBe('B4 (Test Panel)');
  });

  it('names the facility when the part cannot be resolved', () => {
    expect(claimantText({ kind: 'mast', mast: 1, facility: TEST }, null, null)).toBe('Test');
    expect(claimantText({ kind: 'directLamp', row: 4, facility: PANEL }, null, null)).toBe('Test Panel');
  });

  it('names an owner outside Bowties', () => {
    expect(claimantText({ kind: 'directLamp', row: 5, description: 'Yard lamp' }, null, null)).toBe('Outside Bowties · “Yard lamp”');
    expect(claimantText({ kind: 'directLamp', row: 5 }, null, null)).toBe('Outside Bowties · Direct lamp 5');
    expect(claimantText({ kind: 'mast', mast: 3 }, null, null)).toBe('Outside Bowties · Mast 3');
  });
});

describe('claimantNames', () => {
  const mast: PinClaimant = { kind: 'mast', mast: 1, facility: TEST, partId: 's1', lamp: 'stop' };
  const lamp: PinClaimant = { kind: 'directLamp', row: 4, facility: PANEL, partId: 'e1' };
  const partName = (claimant: PinClaimant) => (claimant.partId === 's1' ? 'B3 East' : claimant.partId === 'e1' ? 'B4' : null);

  const signalType = () => 'searchlightTwoLed' as const;

  it('names each claimant through the one rule', () => {
    expect(claimantNames([mast, lamp], { partName, signalType })).toEqual(['B3 East · Red (Test)', 'B4 (Test Panel)']);
  });

  it('lets an editor-supplied name win for its own claims', () => {
    const nameOwn = (claimant: PinClaimant) => (claimant === mast ? 'This signal' : null);
    expect(claimantNames([mast, lamp], { partName, signalType, nameOwn })).toEqual(['This signal', 'B4 (Test Panel)']);
  });
});
