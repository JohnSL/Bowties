import { describe, expect, it } from 'vitest';
import { alsoUsedByText, conflictSubLabel, joinClaimantNames } from './pinClaimants';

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
