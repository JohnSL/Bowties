/**
 * The words for a blocking pin issue in the wiring steps: ABS `outputInUse` and Panel
 * `pinOwnedElsewhere`. Other users of a pin are named by `pinOwnerText`, the one naming rule.
 */
import type { ComposeIssue, PinClaimant, SignalOutputHost } from '$lib/api/signaling';
import { claimantNames, joinClaimantNames, type ClaimantNaming } from './pinOwnerText';

/** The naming an editor supplies, plus the facility being edited. */
export interface IssueNaming extends ClaimantNaming {
  facilityId: string;
}

/** Which pin and users an ABS `outputInUse` issue names, as words; null when the issue does not say. */
export function outputInUseText(
  issue: ComposeIssue,
  outputs: SignalOutputHost['outputs'],
  naming: ClaimantNaming,
): string | null {
  const conflict = issue.bindingIssue;
  if (conflict?.kind === 'signalOutputHeldBySignal') {
    const label = outputs.find((output) => output.ordinal === conflict.output)?.label ?? `#${conflict.output}`;
    return `${label} is already used by ${conflict.holderName}. Choose a free pin.`;
  }
  if (conflict?.kind !== 'signalOutputConflict') return null;
  const pin = outputs.find((output) => output.ordinal === conflict.output);
  const label = pin?.label ?? `#${conflict.output}`;
  if (pin?.claimants?.length) return `${label} is used by ${joinClaimantNames(claimantNames(pin.claimants, naming))}.`;
  return `${label} is used by ${conflict.owner}, configured outside Bowties.`;
}

/**
 * A Panel lamp's blocking `pinOwnedElsewhere` message, naming the other users of its pin from the
 * board's claimants; the core's own `detail` when the board names no one else.
 */
export function pinOwnedElsewhereText(
  pinLabel: string,
  claimants: PinClaimant[],
  naming: IssueNaming,
  detail: string,
): string {
  const others = claimants.filter((claimant) => claimant.facility?.facilityId !== naming.facilityId);
  return others.length > 0 ? `${pinLabel} is used by ${joinClaimantNames(claimantNames(others, naming))}.` : detail;
}
