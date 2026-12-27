/**
 * Which facility part (an ABS signal, a Panel block) a warning is about, and the
 * split both editors use to show a part's warnings at the part and only the
 * rest at the top. Pure; the wording is `facilityWarningText`.
 */
import type { SignalLamp } from '$lib/api/signaling';
import type { FacilityWarning } from '$lib/utils/facilityWarningText';
import { toCanonicalNodeKey } from '$lib/utils/nodeKey';

/** The part a warning is about: a mismatch's or can't-check's signal or entry, a pin clash's entry; null for none. */
export function warningPartId(warning: FacilityWarning): string | null {
  switch (warning.kind) {
    case 'mismatch': return warning.partId;
    case 'pinClash': return warning.entryId;
    case 'unchecked': return warning.partId ?? null;
  }
}

/**
 * A warning an editor never lists because its own panes already explain it: a facility that could
 * not be checked only because a signal lamp is set to several pins on the board (the lamp pane
 * says so, and blocks Done).
 */
export function explainedByEditor(warning: FacilityWarning): boolean {
  return warning.kind === 'unchecked' && warning.reason === 'signalLampMixed';
}

/**
 * `byPart` holds the warnings of the parts the editor shows (`knownPartIds`); `general` holds the
 * rest: warnings about no part and about a part the editor does not show, so none is lost.
 */
export function splitWarningsByPart(
  warnings: readonly FacilityWarning[],
  knownPartIds: readonly string[],
): { general: FacilityWarning[]; byPart: Map<string, FacilityWarning[]> } {
  const general: FacilityWarning[] = [];
  const byPart = new Map<string, FacilityWarning[]>();
  for (const warning of warnings) {
    const part = warningPartId(warning);
    if (part === null || !knownPartIds.includes(part)) general.push(warning);
    else byPart.set(part, [...(byPart.get(part) ?? []), warning]);
  }
  return { general, byPart };
}

/** The warnings about one part. */
export function warningsForPart(warnings: readonly FacilityWarning[], partId: string): FacilityWarning[] {
  return splitWarningsByPart(warnings, [partId]).byPart.get(partId) ?? [];
}

/** Which of `partIds` have any warning. */
export function warnedPartIds(warnings: readonly FacilityWarning[], partIds: readonly string[]): string[] {
  return [...splitWarningsByPart(warnings, partIds).byPart.keys()];
}

/** Where an editor currently holds a part's output: what Done writes for it. */
export type PartHolds = ReadonlyMap<string, { nodeKey: string; output: number }>;

/** The pins an ABS edit holds for each signal's lamps (a lamp without a pick is absent or null). */
export type LampHolds = ReadonlyMap<string, Partial<Record<SignalLamp, number | null>>>;

/**
 * An editor's warnings without what its edit already resolves, so the editor's marks clear as the
 * user decides: a pin clash is about the pin the board has the part on, so a part held on another
 * pin no longer clashes (Done moves it); a mixed-lamp can't-check clears once the edit picks a pin
 * for that lamp. Cards pass no holds and keep both until Done.
 */
export function withoutResolvedByEdit(
  warnings: readonly FacilityWarning[],
  holds: PartHolds | undefined,
  lampHolds?: LampHolds,
): FacilityWarning[] {
  return warnings.filter((warning) => {
    if (warning.kind === 'pinClash') {
      const held = holds?.get(warning.entryId);
      if (!held) return true;
      return held.output === warning.pin && toCanonicalNodeKey(held.nodeKey) === toCanonicalNodeKey(warning.nodeKey);
    }
    if (explainedByEditor(warning) && warning.kind === 'unchecked' && warning.partId && warning.lamp) {
      return lampHolds?.get(warning.partId)?.[warning.lamp] == null;
    }
    return true;
  });
}
