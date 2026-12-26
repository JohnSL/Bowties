import { describe, expect, it } from 'vitest';
import { joinNames } from './joinNames';

describe('joinNames', () => {
  it('lists one, two and many names', () => {
    expect(joinNames([])).toBe('');
    expect(joinNames(['A'])).toBe('A');
    expect(joinNames(['A', 'B'])).toBe('A and B');
    expect(joinNames(['A', 'B', 'C'])).toBe('A, B and C');
  });
});
