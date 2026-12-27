/**
 * Live block occupancy as the Automatic Block Signals editor shows it.
 * `unavailable` covers every case without a live reading: nothing heard yet,
 * offline, or a channel that can't be asked. It is never shown as if it were live.
 */
import type { InformationChannel } from '$lib/api/channels';
import type { Reading } from '$lib/api/readings';
import { channelStateOfReading, type ChannelState } from '$lib/utils/channelState';

export type BlockOccupancy = 'occupied' | 'clear' | 'unavailable';

/** Block id → occupancy; a block that isn't in the map is unavailable. */
export type BlockOccupancyMap = ReadonlyMap<string, BlockOccupancy>;

export const OCCUPANCY_LABEL: Record<BlockOccupancy, string> = {
  occupied: 'Occupied',
  clear: 'Clear',
  unavailable: 'Occupancy unavailable',
};

export function occupancyFromChannelState(state: ChannelState): BlockOccupancy {
  if ('kind' in state || state.role !== 'block-occupancy') return 'unavailable';
  return state.state;
}

export function occupancyOf(map: BlockOccupancyMap | undefined, blockId: string): BlockOccupancy {
  return map?.get(blockId) ?? 'unavailable';
}

/** Status shown beside the track diagram: live once any listed block has a reading. */
export function occupancyStatus(map: BlockOccupancyMap | undefined, blockIds: string[]): string {
  return blockIds.some((id) => occupancyOf(map, id) !== 'unavailable') ? 'Live occupancy' : 'Occupancy unavailable';
}

/** Occupancy of every block-occupancy channel, from the same readings as the Channels panel. */
export function blockOccupancyMap(
  channels: readonly InformationChannel[],
  readings: ReadonlyMap<string, Reading>,
): Map<string, BlockOccupancy> {
  const states = new Map<string, BlockOccupancy>();
  for (const channel of channels) {
    if (channel.role !== 'block-occupancy') continue;
    states.set(channel.id, occupancyFromChannelState(channelStateOfReading(readings.get(channel.id))));
  }
  return states;
}
