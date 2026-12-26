import { describe, expect, it } from 'vitest';
import { headerBlockedReason, headerPins } from './headerPins';

const COLORS = ['G', 'Y', 'R', 'L'];
/** Outputs of `heads` headers with ordinals that deliberately do not follow G,Y,R,L order. */
const outputs = (heads: number) =>
  Array.from({ length: heads * 4 }, (_, i) => {
    const head = Math.floor(i / 4) + 1;
    return { ordinal: 100 + i, label: `#${100 + i} H${head}-${COLORS[3 - (i % 4)]}` };
  });

describe('headerPins', () => {
  it('gives each header the pin of every lamp the signal has, read from the labels', () => {
    expect(headerPins(outputs(2), ['stop', 'clear'])).toEqual([
      { header: 'H1', pins: { stop: 101, clear: 103 } },
      { header: 'H2', pins: { stop: 105, clear: 107 } },
    ]);
    expect(headerPins(outputs(1), ['stop', 'approach', 'clear'])).toEqual([
      { header: 'H1', pins: { stop: 101, approach: 102, clear: 103 } },
    ]);
  });

  it('leaves out a header lacking a needed pin, labels not in Hn-X form, and empty lamps', () => {
    const partial = [{ ordinal: 1, label: '#1 H1-R' }, { ordinal: 2, label: 'Output two' }, { ordinal: 3, label: '#3 H2-G' }, { ordinal: 4, label: '#4 H2-R' }];
    expect(headerPins(partial, ['stop', 'clear'])).toEqual([{ header: 'H2', pins: { stop: 4, clear: 3 } }]);
    expect(headerPins(outputs(1), [])).toEqual([]);
  });

  it('words why a header is blocked, considering only the pins the lamps use', () => {
    const h1 = { header: 'H1', pins: { stop: 1, approach: 2, clear: 3 } };
    const held = (holders: Record<number, string>) => (ordinal: number) => holders[ordinal] ?? null;
    expect(headerBlockedReason(h1, held({ 4: 'Mast 1' }))).toBeNull();
    expect(headerBlockedReason({ header: 'H1', pins: { stop: 1, clear: 3 } }, held({ 2: 'Mast 1' }))).toBeNull();
    expect(headerBlockedReason(h1, held({ 1: 'B1 East', 3: 'B1 East' }))).toBe("Head 1 can't go on H1: B1 East uses G and R");
    expect(headerBlockedReason(h1, held({ 1: 'B1 East', 2: 'B1 East', 3: 'B1 East' }))).toBe("Head 1 can't go on H1: B1 East uses G, Y and R");
    expect(headerBlockedReason(h1, held({ 1: 'Mast 3', 3: 'B1 East' }))).toBe("Head 1 can't go on H1: B1 East uses G; Mast 3 uses R");
  });
});
