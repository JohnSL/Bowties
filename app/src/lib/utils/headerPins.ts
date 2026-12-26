/**
 * Which pins a signal head takes on each header of a Signal LCC, and why a
 * header cannot take it. Pins are derived from the output labels (`#N H1-R`),
 * never from ordinals.
 */
import type { SignalLamp } from '$lib/api/signaling';
import { parseSignalOutputLabel } from '$lib/utils/signalOutputLabels';

/** The color position each lamp is wired to, listed in header order. */
const LAMP_POSITIONS: ReadonlyArray<readonly [SignalLamp, string]> = [['clear', 'G'], ['approach', 'Y'], ['stop', 'R']];

export interface HeaderPins {
  header: string;
  pins: Partial<Record<SignalLamp, number>>;
}

/** The pins by lamp of each header that has a pin for every one of the signal's lamps. */
export function headerPins(outputs: ReadonlyArray<{ ordinal: number; label: string }>, lamps: readonly SignalLamp[]): HeaderPins[] {
  if (lamps.length === 0) return [];
  const headers = new Map<string, Map<string, number>>();
  for (const output of [...outputs].sort((a, b) => a.ordinal - b.ordinal)) {
    const parts = parseSignalOutputLabel(output.label);
    if (!parts) continue;
    const colors = headers.get(parts.header) ?? new Map<string, number>();
    headers.set(parts.header, colors.set(parts.color, output.ordinal));
  }
  const found: HeaderPins[] = [];
  for (const [header, colors] of headers) {
    const pins: HeaderPins['pins'] = {};
    for (const [lamp, color] of LAMP_POSITIONS) {
      const ordinal = colors.get(color);
      if (lamps.includes(lamp) && ordinal !== undefined) pins[lamp] = ordinal;
    }
    if (lamps.every((lamp) => pins[lamp] !== undefined)) found.push({ header, pins });
  }
  return found;
}

/** "G", "G and R", "G, Y and R". */
const listed = (items: string[]): string =>
  items.length > 1 ? `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}` : items[0];

/**
 * Why the head cannot go on a header, or null when it can. `holderOf` names
 * another user of a pin; it gives null for a free pin or one this signal holds.
 */
export function headerBlockedReason({ header, pins }: HeaderPins, holderOf: (ordinal: number) => string | null): string | null {
  const held = new Map<string, string[]>();
  for (const [lamp, color] of LAMP_POSITIONS) {
    const ordinal = pins[lamp];
    const holder = ordinal === undefined ? null : holderOf(ordinal);
    if (holder !== null) held.set(holder, [...(held.get(holder) ?? []), color]);
  }
  if (held.size === 0) return null;
  const uses = [...held].map(([holder, colors]) => `${holder} uses ${listed(colors)}`);
  return `Head 1 can't go on ${header}: ${uses.join('; ')}`;
}
