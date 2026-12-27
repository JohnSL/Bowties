/**
 * Reading → channel state label and class. The backend derives the readings
 * (ADR-0021); nothing here looks at events.
 *
 * Spec 018 / S5 D3: `ChannelState` is a discriminated union over the
 * (no-config | unknown | {role; state}) space so that nonsensical pairings
 * (e.g. `{ role: 'lamp-indicator', state: 'occupied' }`) are structurally
 * unrepresentable.
 */

import type { Reading } from '$lib/api/readings';

/**
 * Tag-discriminated union over the runtime state of a channel.
 *
 * - `no-config` — the channel can't be asked.
 * - `unknown` — nothing heard yet.
 * - `{ role: 'block-occupancy', state: 'occupied' | 'clear' }` —
 *   producer-side block-detector channel.
 * - `{ role: 'lamp-indicator', state: 'lit' | 'unlit' }` —
 *   consumer-side direct-lamp channel.
 */
export type ChannelState =
  | { kind: 'no-config' }
  | { kind: 'unknown' }
  | { role: 'block-occupancy'; state: 'occupied' | 'clear' }
  | { role: 'lamp-indicator'; state: 'lit' | 'unlit' };

const NO_CONFIG: ChannelState = { kind: 'no-config' };
const UNKNOWN: ChannelState = { kind: 'unknown' };

/** The `ChannelState` a screen shows for a channel's reading; no reading is Unknown. */
export function channelStateOfReading(reading: Reading | undefined): ChannelState {
  if (!reading) return UNKNOWN;
  if (reading.state === undefined) return NO_CONFIG;
  if (reading.state === 'lit' || reading.state === 'unlit') {
    return { role: 'lamp-indicator', state: reading.state };
  }
  return { role: 'block-occupancy', state: reading.state };
}

/** Human-readable label for the state cell ("Occupied" / "Lit" / "Unknown" / "No config"). */
export function channelStateLabel(s: ChannelState): string {
  if ('kind' in s) return s.kind === 'no-config' ? 'No config' : 'Unknown';
  return s.state.charAt(0).toUpperCase() + s.state.slice(1);
}

/** CSS class name representing the state, for state-dot / row styling. */
export function channelStateClass(s: ChannelState): string {
  if ('kind' in s) return s.kind;
  return s.state;
}
