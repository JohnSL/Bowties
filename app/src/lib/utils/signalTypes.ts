/**
 * The lamps of the two-LED signal: the one owner of their display names and
 * display order.
 */
import type { SignalLamp } from '$lib/api/signaling';

/** Every lamp, in display order. */
export const SIGNAL_LAMPS: readonly SignalLamp[] = ['stop', 'clear'];

const LAMP_NAMES: Record<SignalLamp, string> = { stop: 'Red', clear: 'Green' };

export const lampName = (lamp: SignalLamp): string => LAMP_NAMES[lamp];
