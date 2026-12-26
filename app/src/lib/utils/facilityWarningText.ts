/**
 * The one wording of a facility warning, read by the facility cards and both
 * editors. Pure translation of `FacilityWarning` (built by the layout facade's
 * `facilityWarnings`) to text; a new warning kind fails to compile here.
 */
import type { FieldRoleDto, UncheckedFacilityDto } from '$lib/api/reread';
import type { PinClaimant, SignalLamp, SignalType } from '$lib/api/signaling';
import { claimantText } from './pinOwnerText';
import { lampRoleName, lampsPhrase } from './signalTypes';

const ASPECT_WORD = { stop: 'Stop', approach: 'Approach', clear: 'Clear' } as const;
const PANEL_FIELD_WORD = {
  pin: 'Lamp pin', onEvent: 'Lamp On event', offEvent: 'Lamp Off event', description: 'Lamp description',
} as const;

/**
 * The one wording of a field's domain role, for example "Red lamp · Stop" or "Lamp pin". `signalType`
 * is the owning facility's, which names a signal lamp; a panel has none.
 */
export function fieldRoleText(role: FieldRoleDto, signalType: SignalType | null): string {
  if (role.kind === 'panelLamp') return PANEL_FIELD_WORD[role.field];
  const lamp = role.lamp === 'unused'
    ? `Unused lamp ${role.lampIndex}`
    : signalType ? lampRoleName(signalType, role.lamp) : 'Lamp';
  return `${lamp} · ${ASPECT_WORD[role.aspect]}`;
}

/** What Done does to a board value that differs from the saved setting. */
export type BoardOutcome = { kind: 'putsBack' } | { kind: 'changesTo'; value: string };

export type FacilityWarning =
  | {
      kind: 'mismatch';
      nodeKey: string;
      space: number;
      address: number;
      /** The field's label, as the node overview shows it. */
      label: string;
      boardValue: string;
      savedValue: string;
      restorable: boolean;
      /** The facility part (signal, panel block) whose setting differs; `null` when not named. */
      partName: string | null;
      /** The part's id (ABS signalId, Panel entryId); `null` when not named. */
      partId: string | null;
      /** The field's domain role from the emit stage, as data (worded by `fieldRoleText`); `null` when none. */
      role: FieldRoleDto | null;
    }
  | { kind: 'pinClash'; entryId: string; nodeKey: string; pin: number; pinLabel: string; claimant: PinClaimant; claimantPartName: string | null; claimantSignalType: SignalType | null }
  | {
      kind: 'unchecked';
      reason: UncheckedFacilityDto['reason'];
      detail: string;
      /** The signal the reason is about (its part id), when known. */
      partId?: string;
      partName?: string | null;
      lamp?: SignalLamp;
      /** The facility's signal type, which names the lamp. */
      signalType?: SignalType;
    };

/** Pass this to get the editor form; `outcome` says what Done does with a mismatch. */
export interface EditorWording {
  outcome?: BoardOutcome;
}

/** One line of the "Done changes these board values back" list; null for a warning Done does not change. */
export function boardChangeText(warning: FacilityWarning, outcome: BoardOutcome | undefined): string | null {
  if (warning.kind !== 'mismatch' || !outcome) return null;
  const subject = warning.partName ? `${warning.partName}'s ${warning.label}` : warning.label;
  return `${subject}: ${warning.boardValue} to ${outcome.kind === 'putsBack' ? warning.savedValue : outcome.value}`;
}

export function facilityWarningText(warning: FacilityWarning, editor?: EditorWording): string {
  switch (warning.kind) {
    case 'mismatch': {
      const subject = warning.partName ? `${warning.partName}'s ${warning.label}` : warning.label;
      const base = `On the board, ${subject} is ${warning.boardValue}; the saved setting is ${warning.savedValue}.`;
      const outcome = editor?.outcome;
      if (!outcome) return base;
      return outcome.kind === 'putsBack'
        ? `${base} Done puts back ${warning.savedValue}.`
        : `${base} Done changes it to ${outcome.value}.`;
    }
    case 'pinClash':
      return `Pin ${warning.pinLabel} is also used by ${claimantText(warning.claimant, warning.claimantPartName, warning.claimantSignalType)}`;
    case 'unchecked':
      if (!editor && warning.reason === 'signalLampMixed' && warning.lamp && warning.signalType) {
        const subject = warning.partName ? `${warning.partName}'s` : "A signal's";
        return `${subject} ${lampsPhrase(warning.signalType, [warning.lamp])} is set to two different pins on the board. Open Edit to choose one.`;
      }
      // The core's detail cannot name the lamp; the signal type does.
      if (!editor && warning.lamp && warning.partName && warning.signalType) {
        return `Can't check: ${warning.partName}'s ${lampsPhrase(warning.signalType, [warning.lamp])} is not on a single output pin of its board.`;
      }
      return editor
        ? "Bowties couldn't check this facility against the board. Done writes the facility's settings to the board, replacing any changes made outside Bowties."
        : `Can't check: ${warning.detail}`;
    default: {
      const unreachable: never = warning;
      return unreachable;
    }
  }
}
