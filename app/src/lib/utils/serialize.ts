/**
 * Event ID text conversion: parse, format and canonicalise.
 */

import { formatCanonicalHex, formatDottedHex, parseHexId } from '$lib/utils/hexId';

/**
 * Parse an event ID hex string into an 8-byte array.
 *
 * Accepts both canonical contiguous (`05010101220000FF`) and legacy dotted
 * (`05.01.01.01.22.00.00.FF`) formats, matching the backend's dual-format parsing.
 *
 * Thin wrapper around `parseHexId(hex, 8)` — the byte-count rule lives in
 * `$lib/utils/hexId`.
 *
 * @param hex  The hex string to parse (dotted or contiguous).
 * @returns    An 8-element number array, or `null` if the input is invalid.
 */
export function parseEventIdHex(hex: string): number[] | null {
  return parseHexId(hex, 8);
}

/**
 * Format an 8-byte array as a dotted-hex event ID string for display.
 *
 * @param bytes  Array of 8 bytes.
 * @returns      Dotted-hex string, e.g. `05.01.01.01.22.00.00.FF`.
 */
export function formatEventIdHex(bytes: number[]): string {
  return formatDottedHex(bytes);
}

/**
 * Format an 8-byte array as a canonical contiguous hex string.
 *
 * This is the canonical storage/comparison form, matching `NodeID.to_canonical()`.
 *
 * @param bytes  Array of 8 bytes.
 * @returns      16-char uppercase hex string, e.g. `05010101220000FF`.
 */
export function canonicalEventIdHex(bytes: number[]): string {
  return formatCanonicalHex(bytes);
}

/**
 * Normalize an event ID hex string to canonical contiguous form.
 *
 * Accepts dotted, contiguous, or mixed formats. Returns `null` if invalid.
 */
export function normalizeEventIdHex(hex: string): string | null {
  const bytes = parseHexId(hex, 8);
  return bytes ? formatCanonicalHex(bytes) : null;
}
