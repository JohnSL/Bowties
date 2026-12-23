/**
 * The words for a blocking pin issue in the wiring steps: ABS `outputInUse` and Panel
 * `pinOwnedElsewhere`. Other users of a pin are named by `pinOwnerText`, the one naming rule.
 */
import type { ComposeIssue, LampColor, LampPinReading, PinClaimant, SignalOutputHost } from '$lib/api/signaling';
import { alsoUsedByText, claimantNames, joinClaimantNames, type ClaimantNaming } from './pinOwnerText';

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

const LAMP_NAME: Record<LampColor, string> = { red: 'Red', green: 'Green' };
const ASPECT_NAME: Record<LampPinReading['aspects'][number], string> = { stop: 'Stop', approach: 'Approach', clear: 'Clear' };

/** The display names of a lamp pin reading's aspects ("Approach", "Clear"). */
export const aspectDisplayNames = (aspects: LampPinReading['aspects']): string[] => aspects.map((aspect) => ASPECT_NAME[aspect]);

const labelOf =(outputs: SignalOutputHost['outputs'], pin: number) => outputs.find((output) => output.ordinal === pin)?.label ?? `#${pin}`;

/** An ABS lamp the board sets to several pins, and what to do: "Red is set to two different pins on the board: #8 H2-L for Stop and #10 H3-Y for Approach. Choose one pin for Red." */
export function signalLampMixedText(lamp: LampColor, pins: LampPinReading[], outputs: SignalOutputHost['outputs']): string {
  const readings = pins.map((reading) => `${labelOf(outputs, reading.pin)} for ${joinClaimantNames(aspectDisplayNames(reading.aspects))}`);
  const count = pins.length === 2 ? 'two' : 'several';
  return `${LAMP_NAME[lamp]} is set to ${count} different pins on the board: ${joinClaimantNames(readings)}. Choose one pin for ${LAMP_NAME[lamp]}.`;
}

/**
 * The conflict on one board pin of a mixed lamp, which has no picked pin for the check to name:
 * "#8 H2-L is also used by B4 (Test Panel)." Null when no one else uses the pin.
 */
export function lampPinConflictText(label: string, claimants: PinClaimant[], naming: IssueNaming): string | null {
  const others = claimants.filter((claimant) => claimant.facility?.facilityId !== naming.facilityId);
  return others.length > 0 ? `${label} is ${alsoUsedByText(claimantNames(others, naming))}.` : null;
}

/** The note on a lamp whose pin is not the one last saved: the board moved it, and Done keeps the board's pin. */
export function savedPinNoteText(lamp: LampColor, pin: number, savedPin: number, outputs: SignalOutputHost['outputs']): string {
  return `${LAMP_NAME[lamp]} is ${labelOf(outputs, pin)} on the board. Its saved setting was ${labelOf(outputs, savedPin)}.`;
}
