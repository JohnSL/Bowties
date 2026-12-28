import { describe, it, expect } from 'vitest';
import { channelStateOfReading, channelStateLabel, channelStateClass } from './channelState';
import type { Reading } from '$lib/api/readings';

describe('channelStateOfReading', () => {
  const base = { channelId: 'c', appearanceCurrent: true };

  it.each([
    [undefined, 'Unknown'],
    [{ ...base, reason: 'configNotRead' }, 'Configuration not read'],
    [{ ...base, reason: 'eventsNotConfigured' }, 'Events not configured'],
    [{ ...base, state: 'occupied' }, 'Occupied'],
    [{ ...base, state: 'clear' }, 'Clear'],
    [{ ...base, state: 'lit' }, 'Lit'],
    [{ ...base, state: 'unlit' }, 'Unlit'],
  ] as Array<[Reading | undefined, string]>)('shows %j as %s', (reading, label) => {
    expect(channelStateLabel(channelStateOfReading(reading, true))).toBe(label);
  });

  it.each(['stop', 'approach', 'clear'] as const)('reads %s as an aspect on a signal channel', (state) => {
    const shown = channelStateOfReading({ ...base, state }, true, 'signal-indication');
    expect(shown).toEqual({ role: 'signal-indication', state, appearanceCurrent: true });
    expect(channelStateClass(shown)).toBe('aspect');
  });

  it.each([true, false])('keeps appearanceCurrent %s on a signal aspect only', (appearanceCurrent) => {
    const reading = { channelId: 'c', appearanceCurrent };
    expect(channelStateOfReading({ ...reading, state: 'stop' }, true, 'signal-indication'))
      .toHaveProperty('appearanceCurrent', appearanceCurrent);
    expect(channelStateOfReading({ ...reading, state: 'occupied' }, true, 'block-occupancy'))
      .not.toHaveProperty('appearanceCurrent');
  });

  it('is Not connected without a connection, whatever was last read', () => {
    expect(channelStateLabel(channelStateOfReading({ ...base, state: 'occupied' }, false))).toBe('Not connected');
    expect(channelStateLabel(channelStateOfReading(undefined, false))).toBe('Not connected');
  });
});

describe('channelStateLabel', () => {
  it('formats each arm of the discriminated union', () => {
    expect(channelStateLabel({ kind: 'unavailable', reason: 'noAnswer' })).toBe('No answer');
    expect(channelStateLabel({ kind: 'unknown' })).toBe('Unknown');
    expect(channelStateLabel({ role: 'block-occupancy', state: 'occupied' })).toBe('Occupied');
    expect(channelStateLabel({ role: 'block-occupancy', state: 'clear' })).toBe('Clear');
    expect(channelStateLabel({ role: 'lamp-indicator', state: 'lit' })).toBe('Lit');
    expect(channelStateLabel({ role: 'lamp-indicator', state: 'unlit' })).toBe('Unlit');
  });
});

describe('channelStateClass', () => {
  it('returns the discriminator-or-state string', () => {
    expect(channelStateClass({ kind: 'unavailable', reason: 'noAnswer' })).toBe('unavailable');
    expect(channelStateClass({ kind: 'unknown' })).toBe('unknown');
    expect(channelStateClass({ role: 'block-occupancy', state: 'occupied' })).toBe('occupied');
    expect(channelStateClass({ role: 'block-occupancy', state: 'clear' })).toBe('clear');
    expect(channelStateClass({ role: 'lamp-indicator', state: 'lit' })).toBe('lit');
    expect(channelStateClass({ role: 'lamp-indicator', state: 'unlit' })).toBe('unlit');
  });
});
