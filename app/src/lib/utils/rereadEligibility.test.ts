import { describe, it, expect } from 'vitest';
import { rereadEligibility, rereadBlockMessage, type RereadFacts } from './rereadEligibility';

const OK: RereadFacts = {
  isPlaceholder: false,
  isOffline: false,
  isReading: false,
  anyReading: false,
  firstReadRunning: false,
  isWriting: false,
  hasUnsavedEdits: false,
};

describe('rereadEligibility', () => {
  it('allows a re-read when nothing blocks it', () => {
    expect(rereadEligibility(OK)).toBeNull();
  });

  it.each([
    ['placeholder', { isPlaceholder: true }, 'Placeholder boards have no node to read'],
    ['offline', { isOffline: true }, 'Node is offline'],
    ['reading', { isReading: true, anyReading: true }, 'A re-read is already in progress'],
    ['otherReading', { anyReading: true }, 'Another node is being read'],
    ['firstRead', { firstReadRunning: true }, 'Configuration is being read for the first time'],
    ['writing', { isWriting: true }, 'Configuration is being written to the nodes'],
    ['unsavedEdits', { hasUnsavedEdits: true }, 'Save or discard your edits to this node first'],
  ] as const)('blocks with %s', (code, facts, message) => {
    expect(rereadEligibility({ ...OK, ...facts })).toBe(code);
    expect(rereadBlockMessage(code)).toBe(message);
  });

  it('reports the highest-precedence reason when several apply', () => {
    const all: RereadFacts = {
      isPlaceholder: true, isOffline: true, isReading: true, anyReading: true,
      firstReadRunning: true, isWriting: true, hasUnsavedEdits: true,
    };
    expect(rereadEligibility(all)).toBe('placeholder');
    expect(rereadEligibility({ ...all, isPlaceholder: false })).toBe('offline');
    expect(rereadEligibility({ ...all, isPlaceholder: false, isOffline: false })).toBe('reading');
    expect(rereadEligibility({ ...all, isPlaceholder: false, isOffline: false, isReading: false })).toBe('otherReading');
    expect(rereadEligibility({ ...OK, firstReadRunning: true, isWriting: true, hasUnsavedEdits: true })).toBe('firstRead');
    expect(rereadEligibility({ ...OK, isWriting: true, hasUnsavedEdits: true })).toBe('writing');
  });
});
