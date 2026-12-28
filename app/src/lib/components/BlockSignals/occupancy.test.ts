import { describe, expect, it } from 'vitest';
import type { InformationChannel } from '$lib/api/channels';
import type { Reading } from '$lib/api/readings';
import { blockOccupancyMap, occupancyOf, occupancyStatus } from './occupancy';

const channel = (id: string, role: string) => ({ id, role }) as unknown as InformationChannel;
const readings = (...list: Reading[]) => new Map(list.map((reading) => [reading.channelId, reading]));

describe('blockOccupancyMap', () => {
  const channels = [
    channel('b1', 'block-occupancy'), channel('b2', 'block-occupancy'), channel('b3', 'block-occupancy'),
    channel('b4', 'block-occupancy'), channel('lamp', 'lamp-indicator'),
  ];

  it('maps each occupancy channel to occupied, clear or its reason and ignores other roles', () => {
    const map = blockOccupancyMap(channels, readings(
      { channelId: 'b1', state: 'occupied', appearanceCurrent: true },
      { channelId: 'b2', state: 'clear', appearanceCurrent: true },
      { channelId: 'b4', reason: 'eventsNotConfigured', appearanceCurrent: true },
      { channelId: 'lamp', state: 'lit', appearanceCurrent: true },
    ), true);

    expect(occupancyOf(map, 'b1')).toEqual({ state: 'occupied', label: 'Occupied' });
    expect(occupancyOf(map, 'b2')).toEqual({ state: 'clear', label: 'Clear' });
    expect(occupancyOf(map, 'b3')).toEqual({ state: 'unavailable', label: 'Unknown' });
    expect(occupancyOf(map, 'b4')).toEqual({ state: 'unavailable', label: 'Events not configured' });
    expect(map.has('lamp')).toBe(false);
  });

  it('names each distinct reason beside the diagram until a listed block is live', () => {
    const map = blockOccupancyMap(channels, readings(
      { channelId: 'b1', reason: 'boardOffline', appearanceCurrent: true },
      { channelId: 'b2', reason: 'boardOffline', appearanceCurrent: true },
      { channelId: 'b4', state: 'clear', appearanceCurrent: true },
    ), true);

    expect(occupancyStatus(map, ['b1', 'b2'])).toBe('Board offline');
    expect(occupancyStatus(map, ['b1', 'b3'])).toBe('Board offline, Unknown');
    expect(occupancyStatus(map, ['b1', 'b4'])).toBe('Live occupancy');
    expect(occupancyStatus(map, [])).toBe('Occupancy unavailable');
  });
});
