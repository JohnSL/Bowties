/**
 * What each signal of an Automatic Block Signals facility shows: the one owner of that
 * decision for the card's drawing. An aspect is what the Signal LCC has selected, not
 * proof of what the lamps show (FR-015), so the wording says "selected". Only a current
 * appearance carries lamps.
 */
import type { PreviewLampSet, SignalLamp, SignalType } from '$lib/api/signaling';
import { channelStateLabel, NO_READING_YET, type ChannelState } from '$lib/utils/channelState';

export type SignalDrawing = {
  signalType: SignalType;
  /** The name beside the signal: the aspect, or "Unknown". */
  label: string;
  /** The signal's accessible description. */
  spoken: string;
} & (
  | { kind: 'current'; lit: readonly SignalLamp[]; note: null }
  /** The aspect is known, but the board does not yet have the lamps that show it. */
  | { kind: 'notCurrent'; note: string }
  /** No aspect; `note` says why. */
  | { kind: 'unknown'; note: string }
);

const NOT_CURRENT_NOTE = 'Lamps not shown: changes not yet written';

function signalDrawing(
  signalType: SignalType,
  lampSet: PreviewLampSet,
  state: ChannelState | undefined,
): SignalDrawing {
  if (state && 'role' in state && state.role === 'signal-indication') {
    const label = channelStateLabel(state);
    const selected = `${label} selected`;
    if (!state.appearanceCurrent) {
      return { kind: 'notCurrent', signalType, label, note: NOT_CURRENT_NOTE, spoken: `${selected}. ${NOT_CURRENT_NOTE}` };
    }
    const lit = lampSet.appearances.find((a) => a.indication === state.state)?.lit ?? [];
    return { kind: 'current', signalType, label, lit, note: null, spoken: selected };
  }
  const note = state && 'kind' in state && state.kind === 'unavailable' ? channelStateLabel(state) : NO_READING_YET;
  return { kind: 'unknown', signalType, label: 'Unknown', note, spoken: `Unknown. ${note}` };
}

/** Signal id → its drawing. */
export function signalDrawings({
  signalType,
  lampSets,
  signalIds,
  savedSignals,
  aspects,
}: {
  /** The facility's signal type. */
  signalType: SignalType;
  lampSets: Record<SignalType, PreviewLampSet>;
  /** The preview's signals. */
  signalIds: readonly string[];
  /** The facility's saved signals, which name each signal's channel. */
  savedSignals: ReadonlyArray<{ signalId: string; channelId: string }>;
  /** Signal channel id → state (`signalAspectMap`). */
  aspects: ReadonlyMap<string, ChannelState>;
}): Map<string, SignalDrawing> {
  const channelIds = new Map(savedSignals.map((s) => [s.signalId, s.channelId]));
  return new Map(
    signalIds.map((signalId) => {
      const channelId = channelIds.get(signalId);
      const state = channelId === undefined ? undefined : aspects.get(channelId);
      return [signalId, signalDrawing(signalType, lampSets[signalType], state)];
    }),
  );
}
