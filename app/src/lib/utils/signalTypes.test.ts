import { describe, expect, it } from 'vitest';
import { lampName } from './signalTypes';

describe('searchlight lamp names', () => {
  it('shows the Stop, Approach and Clear lamps as Red, Yellow and Green', () => {
    expect((['stop', 'approach', 'clear'] as const).map(lampName)).toEqual(['Red', 'Yellow', 'Green']);
  });
});
