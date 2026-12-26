import { describe, expect, it } from 'vitest';
import type { SignalType } from '$lib/api/signaling';
import { lampName, lampRoleName, lampsPhrase } from './signalTypes';

const ALL = ['stop', 'approach', 'clear'] as const;
const names = (type: SignalType) => ALL.map((lamp) => lampName(type, lamp));

describe('lamp names by signal type', () => {
  it('names color lamps by their color', () => {
    for (const type of ['searchlightTwoLed', 'searchlightThreeLed', 'colorLight'] as const) {
      expect(names(type)).toEqual(['Red', 'Yellow', 'Green']);
    }
  });

  it('names position light lamps by their row and color position light lamps by their pair', () => {
    expect(names('positionLight')).toEqual(['Horizontal row', 'Diagonal row', 'Vertical row']);
    expect(names('colorPositionLight')).toEqual(['Red pair', 'Yellow pair', 'Green pair']);
  });

  it('words lamps in a sentence, a list sharing the noun', () => {
    expect(lampsPhrase('searchlightThreeLed', ['stop'])).toBe('red lamp');
    expect(lampsPhrase('searchlightTwoLed', ['stop', 'clear'])).toBe('red and green lamps');
    expect(lampsPhrase('positionLight', ['stop'])).toBe('horizontal row');
    expect(lampsPhrase('positionLight', ALL)).toBe('horizontal, diagonal and vertical rows');
    expect(lampsPhrase('colorPositionLight', ['stop'])).toBe('red pair');
    expect(lampsPhrase('colorPositionLight', ALL)).toBe('red, yellow and green pairs');
  });

  it('names one lamp as a field or control label', () => {
    expect(lampRoleName('colorLight', 'stop')).toBe('Red lamp');
    expect(lampRoleName('positionLight', 'stop')).toBe('Horizontal row');
    expect(lampRoleName('colorPositionLight', 'stop')).toBe('Red pair');
  });
});
