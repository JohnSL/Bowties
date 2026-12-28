/**
 * Reading → channel state label and class. The backend derives the readings
 * (ADR-0021); nothing here looks at events. The one reason added here is
 * `notConnected`. This module owns the wording of every reason.
 *
 * Spec 018 / S5 D3: `ChannelState` is a discriminated union over the
 * (unavailable | unknown | {role; state}) space so that nonsensical pairings
 * (e.g. `{ role: 'lamp-indicator', state: 'occupied' }`) are structurally
 * unrepresentable.
 */

import type { Reading, ReadingReason } from '$lib/api/readings';

/** Why a channel has no state to show. */
export type UnavailableReason = ReadingReason | 'notConnected';

/** What explains an Unknown state: nothing has been heard from the channel. */
export const NO_READING_YET = 'No reading yet';

const REASON_LABEL: Record<UnavailableReason, string> = {
  notConnected: 'Not connected',
  boardNotFound: 'Board not found',
  boardOffline: 'Board offline',
  configNotRead: 'Configuration not read',
  eventsNotConfigured: 'Events not configured',
  changesNotWritten: 'Changes not yet written',
  noAnswer: 'No answer',
  boardDoesNotKnow: "Board doesn't know",
};

/**
 * Tag-discriminated union over the runtime state of a channel.
 *
 * - `unavailable` — there is no state to show, and `reason` says why.
 * - `unknown` — nothing heard yet.
 * - `{ role: 'block-occupancy', state: 'occupied' | 'clear' }` —
 *   producer-side block-detector channel.
 * - `{ role: 'lamp-indicator', state: 'lit' | 'unlit' }` —
 *   consumer-side direct-lamp channel.
 * - `{ role: 'signal-indication', state: 'stop' | 'approach' | 'clear' }` —
 *   the aspect the Signal LCC has selected. `appearanceCurrent` is false while
 *   changes to the lamps that show it are not yet written.
 */
export type ChannelState =
  | { kind: 'unavailable'; reason: UnavailableReason }
  | { kind: 'unknown' }
  | { role: 'block-occupancy'; state: 'occupied' | 'clear' }
  | { role: 'lamp-indicator'; state: 'lit' | 'unlit' }
  | { role: 'signal-indication'; state: 'stop' | 'approach' | 'clear'; appearanceCurrent: boolean };

const UNKNOWN: ChannelState = { kind: 'unknown' };

/**
 * The `ChannelState` a screen shows for a channel's reading. Without a connection every
 * channel is Not connected; with one, no reading is Unknown. `role` is the channel's role:
 * `clear` alone does not say whether it is a block or a signal.
 */
export function channelStateOfReading(
  reading: Reading | undefined,
  connected: boolean,
  role?: string,
): ChannelState {
  if (!connected) return { kind: 'unavailable', reason: 'notConnected' };
  if (!reading) return UNKNOWN;
  if (reading.state === undefined) return { kind: 'unavailable', reason: reading.reason };
  if (reading.state === 'lit' || reading.state === 'unlit') {
    return { role: 'lamp-indicator', state: reading.state };
  }
  if (
    reading.state === 'stop' ||
    reading.state === 'approach' ||
    (reading.state === 'clear' && role === 'signal-indication')
  ) {
    return { role: 'signal-indication', state: reading.state, appearanceCurrent: reading.appearanceCurrent };
  }
  return { role: 'block-occupancy', state: reading.state };
}

/** Human-readable label for a state: "Occupied", "Lit", "Unknown", or the reason it has none. */
export function channelStateLabel(s: ChannelState): string {
  if ('kind' in s) return s.kind === 'unavailable' ? REASON_LABEL[s.reason] : 'Unknown';
  return s.state.charAt(0).toUpperCase() + s.state.slice(1);
}

/** CSS class name representing the state, for state-dot / row styling. */
export function channelStateClass(s: ChannelState): string {
  if ('kind' in s) return s.kind;
  // Every aspect shares one neutral style: no signal colors, and `clear` is not the block's.
  if (s.role === 'signal-indication') return 'aspect';
  return s.state;
}
