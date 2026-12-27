import { describe, expect, it } from 'vitest';
import type { InformationChannel } from '$lib/api/channels';
import type { Reading } from '$lib/api/readings';
import { blockOccupancyMap } from './occupancy';

const channel = (id: string, role: string) => ({ id, role }) as unknown as InformationChannel;
const readings = (...list: Reading[]) => new Map(list.map((reading) => [reading.channelId, reading]));

describe('blockOccupancyMap', () => {
  const channels = [
    channel('b1', 'block-occupancy'), channel('b2', 'block-occupancy'), channel('b3', 'block-occupancy'),
    channel('b4', 'block-occupancy'), channel('lamp', 'lamp-indicator'),
  ];

  it('maps each occupancy channel to occupied, clear or unavailable and ignores other roles', () => {
    const map = blockOccupancyMap(channels, readings(
      { channelId: 'b1', state: 'occupied', appearanceCurrent: true },
      { channelId: 'b2', state: 'clear', appearanceCurrent: true },
      { channelId: 'b4', reason: 'eventsNotConfigured', appearanceCurrent: true },
      { channelId: 'lamp', state: 'lit', appearanceCurrent: true },
    ));

    expect(map.get('b1')).toBe('occupied');
    expect(map.get('b2')).toBe('clear');
    expect(map.get('b3')).toBe('unavailable');
    expect(map.get('b4')).toBe('unavailable');
    expect(map.has('lamp')).toBe(false);
  });

  it('is unavailable for every block when nothing has been heard', () => {
    const map = blockOccupancyMap(channels, readings());
    expect([...map.values()].every((value) => value === 'unavailable')).toBe(true);
  });
});
