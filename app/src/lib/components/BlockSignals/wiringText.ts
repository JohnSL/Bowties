/** Product wording for the problems found when checking the signals' wiring. */
import type { ComposeIssue, ComposeIssueCode, SignalLamp, SignalOutputHost, SignalType } from '$lib/api/signaling';
import type { WiringAttentionItem } from '$lib/stores/blockSignalsEditor.svelte';
import type { ClaimantNaming } from '$lib/utils/pinOwnerText';
import { outputInUseText, signalLampMixedText } from '$lib/utils/wiringIssueText';
import { lampsPhrase } from '$lib/utils/signalTypes';
import type { FacilityWarning } from '$lib/utils/facilityWarningText';

/** Issues worded from the Logic numbers they name, so they are not in `ISSUE_TEXT`. */
type LogicIssueCode = Extract<ComposeIssueCode, `logic${string}`>;
/** Issues whose backend detail names the signal involved, so it is shown as is. */
type DetailIssueCode = 'linkAddressMissing';

const ISSUE_TEXT: Record<Exclude<ComposeIssueCode, LogicIssueCode | DetailIssueCode>, string> = {
  wiringMissing: 'Choose a Signal LCC and a pin for each lamp of this signal.',
  bindingInvalid: 'The chosen pins cannot drive this signal. Choose different pins.',
  hardwareUnavailable: 'The Signal LCC settings could not be read. Check that the node is online.',
  styleUnsupported: 'This Signal LCC cannot drive this type of signal.',
  outputDuplicate: 'Two lamps of this signal use the same pin. Give each lamp its own pin.',
  outputInUse: 'A chosen pin is already in use by another signal. Choose a free pin.',
  outputCapacity: 'This Signal LCC does not have enough free pins.',
  noFreeMast: 'This Signal LCC has no free mast. Choose another Signal LCC.',
  noFreeLogic: 'This Signal LCC has no free logic left for these signals. Choose another Signal LCC.',
  claimedSlotUnavailable:
    'The mast and logic this signal already uses are no longer available on this Signal LCC. Choose the original Signal LCC.',
  occupancyEventsMissing: 'Occupancy events are missing for a protected block. Set up its detector first.',
  aspectEventsMissing: 'The aspect events for this signal are missing on the Signal LCC.',
  noFreeTrackCircuit: 'This Signal LCC has no free Track Circuit left for these signals. Choose another Signal LCC.',
  unsupportedMovements: 'This release builds signals for one direction only.',
  unsupportedEnds: 'This release does not build signals for these track ends.',
  unsupportedAspects: 'This release builds three-aspect signals only.',
  unsupportedApproachLighting: 'This release builds always-lit signals only.',
  releaseInvalid: 'A released mast or lamp can no longer be released.',
};

/**
 * The lamp a mismatch warning is about, from the structured role its emit stage set; null for a
 * warning about the signal as a whole (an unused lamp, a panel field, no role).
 */
export function lampOfWarning(warning: FacilityWarning): SignalLamp | null {
  if (warning.kind !== 'mismatch' || warning.role?.kind !== 'signalLamp') return null;
  return warning.role.lamp === 'unused' ? null : warning.role.lamp;
}

/** "Logic 3", "Logic 3 and 5", "Logic 3, 5 and 7"; null when the issue names none. */
function logicNames(logic: number[] | undefined): { names: string; many: boolean } | null {
  if (!logic || logic.length === 0) return null;
  const list = logic.length > 1 ? `${logic.slice(0, -1).join(', ')} and ${logic[logic.length - 1]}` : String(logic[0]);
  return { names: `Logic ${list}`, many: logic.length > 1 };
}

const FIX_OR_RELEASE = 'Fix it on the board, or release it, before Bowties places signals here.';

/** Words for a Logic placement issue; null when it names no Logic (the issue's own detail is used). */
function logicIssueText(issue: ComposeIssue & { code: LogicIssueCode }): string | null {
  const named = logicNames(issue.logic);
  if (!named) return null;
  const { names, many } = named;
  switch (issue.code) {
    case 'logicUndefinedFunction':
      return `${names} ${many ? 'have' : 'has'} a Function value this board does not define. ${FIX_OR_RELEASE}`;
    case 'logicUnterminatedGroup':
      return `${names} ${many ? 'start' : 'starts'} a group that never ends with a Last (Single) Logic. ${FIX_OR_RELEASE}`;
    case 'logicUnread':
      return `${names} could not be read from this board. Check that the node is online, then try again.`;
  }
}

/** Names facilities only, for a caller that cannot resolve parts. */
const NO_PARTS: ClaimantNaming = { partName: () => null, signalType: () => null };

function missingText(item: Extract<WiringAttentionItem, { kind: 'missing' }>, signalType: SignalType): string {
  if (item.what === 'signalLcc') return 'Choose a Signal LCC for this signal.';
  const pins = item.lamps.length === 1 ? 'a pin' : 'pins';
  return `Head 1: choose ${pins} for the ${lampsPhrase(signalType, item.lamps)}.`;
}

/** One Wiring attention item in words: a missing choice or a check issue. `signalType` is the edited facility's. */
export function attentionText(
  item: WiringAttentionItem,
  signalType: SignalType,
  outputs: SignalOutputHost['outputs'],
  naming: ClaimantNaming = NO_PARTS,
): string {
  if (item.kind === 'missing') return missingText(item, signalType);
  if (item.kind === 'mixed') return signalLampMixedText(signalType, item.issue.lamp, item.issue.pins, outputs);
  return issueText(item.issue, signalType, outputs, naming);
}

/** `outputs` are the chosen Signal LCC's pins, used to name the pin an issue is about. */
export function issueText(
  issue: ComposeIssue,
  // Null where no signal type applies (a facility removal): no lamp is named then.
  signalType: SignalType | null,
  outputs: SignalOutputHost['outputs'],
  naming: ClaimantNaming = NO_PARTS,
): string {
  if (issue.code === 'outputInUse') {
    const named = outputInUseText(issue, outputs, naming);
    if (named) return named;
  }
  if (issue.bindingIssue?.kind === 'duplicateSignalOutputs' && signalType) {
    return `The ${lampsPhrase(signalType, issue.bindingIssue.lamps)} need different pins.`;
  }
  if (issue.code.startsWith('logic')) {
    return logicIssueText(issue as ComposeIssue & { code: LogicIssueCode }) ?? issue.detail;
  }
  return ISSUE_TEXT[issue.code as keyof typeof ISSUE_TEXT] ?? issue.detail;
}
