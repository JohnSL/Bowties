import { describe, it, expect } from 'vitest';
import { signalDrawings } from './signalDrawing';
import { LAMP_SETS } from './editorTestSupport';
import type { SignalType } from '$lib/api/signaling';
import type { ChannelState } from '$lib/utils/channelState';

function drawingOf(
  state: ChannelState | undefined,
  signalType: SignalType = 'searchlightTwoLed',
  savedSignals = [{ signalId: 'sig-1', channelId: 'ch-1' }],
) {
  return signalDrawings({
    signalType,
    lampSets: LAMP_SETS,
    signalIds: ['sig-1'],
    savedSignals,
    aspects: new Map(state ? [['ch-1', state]] : []),
  }).get('sig-1');
}

const aspect = (state: 'stop' | 'approach' | 'clear', appearanceCurrent = true): ChannelState =>
  ({ role: 'signal-indication', state, appearanceCurrent });

describe('signalDrawings', () => {
  it.each([
    ['searchlightTwoLed', 'stop', 'Stop', ['stop']],
    ['searchlightTwoLed', 'approach', 'Approach', ['stop', 'clear']],
    ['colorLight', 'approach', 'Approach', ['approach']],
    ['colorLight', 'clear', 'Clear', ['clear']],
  ] as const)('draws a %s at %s with the lamp set\'s lamps', (signalType, state, label, lit) => {
    expect(drawingOf(aspect(state), signalType)).toEqual({
      kind: 'current', signalType, label, lit, note: null, spoken: `${label} selected`,
    });
  });

  it('names the aspect but carries no lamps while its appearance is not current', () => {
    expect(drawingOf(aspect('clear', false))).toStrictEqual({
      kind: 'notCurrent',
      signalType: 'searchlightTwoLed',
      label: 'Clear',
      note: 'Lamps not shown: changes not yet written',
      spoken: 'Clear selected. Lamps not shown: changes not yet written',
    });
  });

  it.each([
    [{ kind: 'unavailable', reason: 'boardOffline' }, 'Board offline'],
    [{ kind: 'unavailable', reason: 'notConnected' }, 'Not connected'],
    [{ kind: 'unknown' }, 'No reading yet'],
    [undefined, 'No reading yet'],
  ] as Array<[ChannelState | undefined, string]>)('is Unknown for %j, explained by "%s"', (state, note) => {
    expect(drawingOf(state)).toStrictEqual({
      kind: 'unknown', signalType: 'searchlightTwoLed', label: 'Unknown', note, spoken: `Unknown. ${note}`,
    });
  });

  it('is Unknown with no reading yet for a signal with no saved channel', () => {
    expect(drawingOf(aspect('stop'), 'searchlightTwoLed', [])).toMatchObject({
      kind: 'unknown', note: 'No reading yet',
    });
  });
});
