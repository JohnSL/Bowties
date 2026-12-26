import { describe, expect, it } from 'vitest';
import type { PinClaimant } from '$lib/api/signaling';
import { alsoUsedByText, claimantNames, claimantText, conflictSubLabel, joinClaimantNames } from './pinOwnerText';

const TEST = { facilityId: 'f-1', name: 'Test' };
const PANEL = { facilityId: 'p-1', name: 'Test Panel' };

describe('pin claimant words', () => {
  it('joins names as "A", "A and B", "A, B and C"', () => {
    expect(joinClaimantNames([])).toBe('');
    expect(joinClaimantNames(['A'])).toBe('A');
    expect(joinClaimantNames(['A', 'B'])).toBe('A and B');
    expect(joinClaimantNames(['A', 'B', 'C'])).toBe('A, B and C');
  });

  it('words the other users of a pin, in sentence and sub-label form', () => {
    expect(alsoUsedByText(['A', 'B'])).toBe('also used by A and B');
    expect(conflictSubLabel(['A', 'B'])).toBe('Also used by A and B');
  });
});

describe('claimantText', () => {
  it('names a facility mast by its signal, lamp and facility', () => {
    const mast: PinClaimant = { kind: 'mast', mast: 1, facility: TEST, partId: 's1', lamp: 'stop' };
    expect(claimantText(mast, 'B3 East')).toBe('B3 East · Red (Test)');
    expect(claimantText({ ...mast, lamp: 'clear' }, 'B3 East')).toBe('B3 East · Green (Test)');
    expect(claimantText({ ...mast, lamp: undefined }, 'B3 East')).toBe('B3 East (Test)');
  });

  it('names a facility direct lamp by its block and facility', () => {
    expect(claimantText({ kind: 'directLamp', row: 4, facility: PANEL, partId: 'e1' }, 'B4')).toBe('B4 (Test Panel)');
  });

  it('names the facility when the part cannot be resolved', () => {
    expect(claimantText({ kind: 'mast', mast: 1, facility: TEST }, null)).toBe('Test');
    expect(claimantText({ kind: 'directLamp', row: 4, facility: PANEL }, null)).toBe('Test Panel');
  });

  it('names an owner outside Bowties', () => {
    expect(claimantText({ kind: 'directLamp', row: 5, description: 'Yard lamp' }, null)).toBe('Outside Bowties · “Yard lamp”');
    expect(claimantText({ kind: 'directLamp', row: 5 }, null)).toBe('Outside Bowties · Direct lamp 5');
    expect(claimantText({ kind: 'mast', mast: 3 }, null)).toBe('Outside Bowties · Mast 3');
  });
});

describe('claimantNames', () => {
  const mast: PinClaimant = { kind: 'mast', mast: 1, facility: TEST, partId: 's1', lamp: 'stop' };
  const lamp: PinClaimant = { kind: 'directLamp', row: 4, facility: PANEL, partId: 'e1' };
  const partName = (claimant: PinClaimant) => (claimant.partId === 's1' ? 'B3 East' : claimant.partId === 'e1' ? 'B4' : null);

  it('names each claimant through the one rule', () => {
    expect(claimantNames([mast, lamp], { partName })).toEqual(['B3 East · Red (Test)', 'B4 (Test Panel)']);
  });

  it('lets an editor-supplied name win for its own claims', () => {
    const nameOwn = (claimant: PinClaimant) => (claimant === mast ? 'This signal' : null);
    expect(claimantNames([mast, lamp], { partName, nameOwn })).toEqual(['This signal', 'B4 (Test Panel)']);
  });
});
