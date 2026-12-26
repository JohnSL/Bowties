/** Unit tests for event ID text conversion. */

import { describe, it, expect } from 'vitest';
import { parseEventIdHex } from '$lib/utils/serialize';

// ─── T033: parseEventIdHex ────────────────────────────────────────────────────

describe('T033: parseEventIdHex', () => {
  it('parses a valid lowercase dotted-hex event ID', () => {
    expect(parseEventIdHex('05.01.01.01.22.00.00.ff')).toEqual([0x05, 0x01, 0x01, 0x01, 0x22, 0x00, 0x00, 0xff]);
  });

  it('parses a valid uppercase dotted-hex event ID', () => {
    expect(parseEventIdHex('05.01.01.01.22.00.00.FF')).toEqual([0x05, 0x01, 0x01, 0x01, 0x22, 0x00, 0x00, 0xff]);
  });

  it('parses all-zeros event ID', () => {
    expect(parseEventIdHex('00.00.00.00.00.00.00.00')).toEqual([0, 0, 0, 0, 0, 0, 0, 0]);
  });

  it('parses all-FF event ID', () => {
    expect(parseEventIdHex('FF.FF.FF.FF.FF.FF.FF.FF')).toEqual([255, 255, 255, 255, 255, 255, 255, 255]);
  });

  it('returns null for wrong byte count (only 4 bytes)', () => {
    expect(parseEventIdHex('05.01.01.01')).toBeNull();
  });

  it('returns null for wrong byte count (9 bytes)', () => {
    expect(parseEventIdHex('05.01.01.01.22.00.00.FF.AA')).toBeNull();
  });

  it('returns null for non-hex characters', () => {
    expect(parseEventIdHex('05.ZZ.01.01.22.00.00.FF')).toBeNull();
  });

  it('accepts contiguous hex (ADR-0010 canonical form)', () => {
    expect(parseEventIdHex('0501010122000000')).toEqual([0x05, 0x01, 0x01, 0x01, 0x22, 0x00, 0x00, 0x00]);
  });

  it('returns null for empty string', () => {
    expect(parseEventIdHex('')).toBeNull();
  });

  it('returns null for single-digit hex pairs', () => {
    expect(parseEventIdHex('5.1.1.1.22.0.0.FF')).toBeNull();
  });

  it('returns null when separators are colons instead of dots', () => {
    expect(parseEventIdHex('05:01:01:01:22:00:00:FF')).toBeNull();
  });
});
