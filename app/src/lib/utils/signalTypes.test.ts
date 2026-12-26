import { describe, expect, it } from 'vitest';
import { SIGNAL_LAMPS, lampName } from './signalTypes';

describe('the two-LED signal lamps', () => {
  it('shows the Stop lamp as Red and the Clear lamp as Green, Stop first', () => {
    expect(SIGNAL_LAMPS.map(lampName)).toEqual(['Red', 'Green']);
    expect(SIGNAL_LAMPS).toEqual(['stop', 'clear']);
  });
});
