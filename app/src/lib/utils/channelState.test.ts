import { describe, it, expect } from 'vitest';
import { channelStateOfReading, channelStateLabel, channelStateClass } from './channelState';
import type { Reading } from '$lib/api/readings';

describe('channelStateOfReading', () => {
  const base = { channelId: 'c', appearanceCurrent: true };

  it.each([
    [undefined, 'Unknown'],
    [{ ...base, reason: 'configNotRead' }, 'No config'],
    [{ ...base, reason: 'eventsNotConfigured' }, 'No config'],
    [{ ...base, state: 'occupied' }, 'Occupied'],
    [{ ...base, state: 'clear' }, 'Clear'],
    [{ ...base, state: 'lit' }, 'Lit'],
    [{ ...base, state: 'unlit' }, 'Unlit'],
  ] as Array<[Reading | undefined, string]>)('shows %j as %s', (reading, label) => {
    expect(channelStateLabel(channelStateOfReading(reading))).toBe(label);
  });
});

describe('channelStateLabel', () => {
  it('formats each arm of the discriminated union', () => {
    expect(channelStateLabel({ kind: 'no-config' })).toBe('No config');
    expect(channelStateLabel({ kind: 'unknown' })).toBe('Unknown');
    expect(channelStateLabel({ role: 'block-occupancy', state: 'occupied' })).toBe('Occupied');
    expect(channelStateLabel({ role: 'block-occupancy', state: 'clear' })).toBe('Clear');
    expect(channelStateLabel({ role: 'lamp-indicator', state: 'lit' })).toBe('Lit');
    expect(channelStateLabel({ role: 'lamp-indicator', state: 'unlit' })).toBe('Unlit');
  });
});

describe('channelStateClass', () => {
  it('returns the discriminator-or-state string', () => {
    expect(channelStateClass({ kind: 'no-config' })).toBe('no-config');
    expect(channelStateClass({ kind: 'unknown' })).toBe('unknown');
    expect(channelStateClass({ role: 'block-occupancy', state: 'occupied' })).toBe('occupied');
    expect(channelStateClass({ role: 'block-occupancy', state: 'clear' })).toBe('clear');
    expect(channelStateClass({ role: 'lamp-indicator', state: 'lit' })).toBe('lit');
    expect(channelStateClass({ role: 'lamp-indicator', state: 'unlit' })).toBe('unlit');
  });
});
