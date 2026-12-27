/**
 * Live block occupancy as the Automatic Block Signals editor and card show it, and the
 * signal aspects the card lists.
 * `unavailable` covers every case without a live reading; its label says why,
 * in the wording of `$lib/utils/channelState`. It is never shown as if it were live.
 */
import type { InformationChannel } from '$lib/api/channels';
import type { Reading } from '$lib/api/readings';
import { channelStateLabel, channelStateOfReading, type ChannelState } from '$lib/utils/channelState';

/** Block id → the block channel's state; a block that isn't in the map is Unknown. */
export type BlockOccupancyMap = ReadonlyMap<string, ChannelState>;

export interface BlockOccupancy {
  state: 'occupied' | 'clear' | 'unavailable';
  /** "Occupied", "Clear", "Unknown", or why there is no occupancy. */
  label: string;
}

export function occupancyOf(map: BlockOccupancyMap | undefined, blockId: string): BlockOccupancy {
  const channelState = map?.get(blockId) ?? { kind: 'unknown' };
  const label = channelStateLabel(channelState);
  if ('kind' in channelState || channelState.role !== 'block-occupancy') return { state: 'unavailable', label };
  return { state: channelState.state, label };
}

/** A block dot's accessible name. */
export function occupancyText(blockName: string, { state, label }: BlockOccupancy): string {
  return `${blockName}: ${state === 'unavailable' ? label : label.toLowerCase()}`;
}

/** Status shown beside the track diagram: live once any listed block has a reading, else why none has. */
export function occupancyStatus(map: BlockOccupancyMap | undefined, blockIds: string[]): string {
  const blocks = blockIds.map((id) => occupancyOf(map, id));
  if (blocks.some((block) => block.state !== 'unavailable')) return 'Live occupancy';
  return [...new Set(blocks.map((block) => block.label))].join(', ') || 'Occupancy unavailable';
}

/** State of every channel with `role`, from the same readings as the Channels panel. */
function channelStatesOfRole(
  role: string,
  channels: readonly InformationChannel[],
  readings: ReadonlyMap<string, Reading>,
  connected: boolean,
): Map<string, ChannelState> {
  const states = new Map<string, ChannelState>();
  for (const channel of channels) {
    if (channel.role !== role) continue;
    states.set(channel.id, channelStateOfReading(readings.get(channel.id), connected, role));
  }
  return states;
}

/** State of every block-occupancy channel. */
export function blockOccupancyMap(
  channels: readonly InformationChannel[],
  readings: ReadonlyMap<string, Reading>,
  connected: boolean,
): Map<string, ChannelState> {
  return channelStatesOfRole('block-occupancy', channels, readings, connected);
}

/** Signal channel id → the aspect the Signal LCC has selected, or why there is none. */
export function signalAspectMap(
  channels: readonly InformationChannel[],
  readings: ReadonlyMap<string, Reading>,
  connected: boolean,
): Map<string, ChannelState> {
  return channelStatesOfRole('signal-indication', channels, readings, connected);
}
