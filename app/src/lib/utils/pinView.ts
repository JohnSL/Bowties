/**
 * The one rule that turns a board pin's claimants into what a pin map shows (state, who line,
 * sub-label, aria text, disabled), shared by the Automatic Block Signals and Panel wiring steps,
 * plus the one legend table. Each editor supplies only its context: its own facility, part noun,
 * and the pins held in the edit (the session draft, which the board's facts do not know).
 */
import type { PinClaimant } from '$lib/api/signaling';
import type { PinGridState } from '$lib/components/SignalLcc/PinGrid.svelte';
import { alsoUsedByText, claimantNames, conflictSubLabel, joinClaimantNames, type ClaimantNaming } from './pinOwnerText';

/** A pin held within this editor session. `who` is the editor's own words ("Red", "This block", "B3 West · Red"). */
export type PinHold =
  | { kind: 'selected'; who: string }
  | { kind: 'ownOther'; who: string }
  | { kind: 'sibling'; who: string };

export interface PinViewContext extends ClaimantNaming {
  /** The facility being edited; its saved claims are not "another facility". */
  facilityId: string;
  /** What the editor's parts are called. */
  partNoun: 'signal' | 'block';
  /** What the edit holds on a pin: the selected part's pin, its other lamp, or a sibling part. */
  held?: (output: number) => PinHold | null;
}

export interface PinViewResult {
  state: PinGridState;
  who: string;
  subLabel?: string;
  ariaLabel: string;
  disabled: boolean;
}

/** One pin's view; the pin is a board fact (`PinFact`, a signal output host's output) with its claimants. */
export function pinView(
  pin: { output: number; label: string; claimants?: PinClaimant[] },
  ctx: PinViewContext,
): PinViewResult {
  const claimants = pin.claimants ?? [];
  const isOwn = (claimant: PinClaimant) => claimant.facility?.facilityId === ctx.facilityId;
  const others = claimants.filter((claimant) => !isOwn(claimant));
  const hold = ctx.held?.(pin.output) ?? null;
  const subject = `This ${ctx.partNoun}`;

  if (hold?.kind === 'sibling') {
    return { state: 'sibling', who: hold.who, ariaLabel: `${pin.label}: Used by ${hold.who}`, disabled: true };
  }
  if (hold?.kind === 'ownOther') {
    return { state: 'mine', who: hold.who, ariaLabel: `${pin.label}: ${subject}`, disabled: false };
  }
  if (hold?.kind === 'selected') {
    if (others.length === 0) return { state: 'selected', who: hold.who, ariaLabel: `${pin.label}: ${subject}`, disabled: false };
    const names = claimantNames(others, ctx);
    return {
      state: 'conflict',
      who: hold.who,
      subLabel: conflictSubLabel(names),
      ariaLabel: `${pin.label}: ${hold.who}, in conflict: ${alsoUsedByText(names)}`,
      disabled: false,
    };
  }

  if (others.length === 0) {
    const own = claimants.map((claimant) => ctx.nameOwn?.(claimant)).find(Boolean) ?? null;
    return {
      state: 'free',
      who: own ?? 'Free',
      ariaLabel: own ? `${pin.label}: ${own} (this facility)` : `${pin.label}: Free`,
      disabled: false,
    };
  }

  const named = claimants.filter((claimant) => !isOwn(claimant) || ctx.nameOwn?.(claimant));
  const who = joinClaimantNames(claimantNames(named, ctx));
  if (others.some((claimant) => claimant.facility)) {
    return { state: 'facility', who, ariaLabel: `${pin.label}: Used by ${who}`, disabled: true };
  }
  return { state: 'outside', who, ariaLabel: `${pin.label}: ${who}`, disabled: false };
}

/** The one legend table; `{part}` is the editor's part noun. Wording and order are shared by both editors. */
export const PIN_LEGEND: ReadonlyArray<{ state: PinGridState; text: string }> = [
  { state: 'selected', text: 'Selected lamp' },
  { state: 'conflict', text: 'Selected · in conflict' },
  { state: 'mine', text: "This signal's other lamp" },
  { state: 'sibling', text: 'Used by another {part} in this facility' },
  { state: 'facility', text: 'Used by another facility' },
  { state: 'outside', text: 'Used outside Bowties' },
  { state: 'free', text: 'Free' },
];

/** An editor's legend: the states its pin map can produce. "This signal's other lamp" only when a part has more than one lamp. */
export function pinLegend(partNoun: 'signal' | 'block', hasOtherLamp: boolean): Array<{ state: PinGridState; text: string }> {
  return PIN_LEGEND.filter((entry) => hasOtherLamp || entry.state !== 'mine').map((entry) => ({
    state: entry.state,
    text: entry.text.replace('{part}', partNoun),
  }));
}
