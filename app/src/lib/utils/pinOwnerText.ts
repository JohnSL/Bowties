/**
 * The one wording for who uses a board pin, read by both pin maps, the lamp panes, the blocking
 * messages and the facility warnings. Pure translation of a `PinClaimant` (the core's record of one
 * user of a pin) plus the resolved name of its facility part.
 */
import type { PinClaimant, SignalType } from '$lib/api/signaling';
import { joinNames } from './joinNames';
import { lampName } from './signalTypes';

/** "also used by A and B": the other users of a pin the selected lamp or block is on. */
export function alsoUsedByText(names: string[]): string {
  return `also used by ${joinNames(names)}`;
}

/** The pin map's sub-label for a selected pin in conflict. */
export function conflictSubLabel(names: string[]): string {
  const text = alsoUsedByText(names);
  return text[0].toUpperCase() + text.slice(1);
}

/**
 * One claimant by name. A facility's part reads "B3 East · Red (Test)" (a mast) or "B4 (Test Panel)"
 * (a direct lamp); when the part cannot be resolved, the facility's name. A claimant no facility owns
 * is configured outside Bowties. `signalType` is the owning facility's, which names the mast's lamp.
 */
export function claimantText(claimant: PinClaimant, partName: string | null, signalType: SignalType | null): string {
  if (claimant.facility) {
    if (!partName) return claimant.facility.name;
    return `${partName}${lampSuffix(claimant, signalType)} (${claimant.facility.name})`;
  }
  if (claimant.kind === 'directLamp') {
    return claimant.description ? `Outside Bowties · “${claimant.description}”` : `Outside Bowties · Direct lamp ${claimant.row}`;
  }
  return `Outside Bowties · Mast ${claimant.mast}`;
}

/**
 * This facility's own claim on a pin that its open edit no longer holds for that part: the board
 * rule still points there until Done rewrites it. "B3 East · Red, until Done".
 */
export function staleOwnClaimText(partName: string, claimant: PinClaimant, signalType: SignalType | null): string {
  return `${partName}${lampSuffix(claimant, signalType)}, until Done`;
}

/** " · Red" for a mast claim on a lamp of a known signal type; nothing otherwise. */
function lampSuffix(claimant: PinClaimant, signalType: SignalType | null): string {
  return claimant.kind === 'mast' && claimant.lamp && signalType ? ` · ${lampName(signalType, claimant.lamp)}` : '';
}

/** How an editor names the claimants of a pin: the part behind a claim, and its own words for its own claims. */
export interface ClaimantNaming {
  /** The facility part a claimant belongs to, by name (the layout facade's claimantPartName). */
  partName: (claimant: PinClaimant) => string | null;
  /** The signal type of the facility that owns a claim, which names its lamps (the layout facade's claimantSignalType). */
  signalType: (claimant: PinClaimant) => SignalType | null;
  /** The editor's own words for a claim of the edited facility ("This signal"); when it returns a name that wins. */
  nameOwn?: (claimant: PinClaimant) => string | null;
}

/** Every claimant's name, in order. */
export function claimantNames(claimants: PinClaimant[], naming: ClaimantNaming): string[] {
  return claimants.map((claimant) => naming.nameOwn?.(claimant) || claimantText(claimant, naming.partName(claimant), naming.signalType(claimant)));
}
