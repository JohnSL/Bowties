/**
 * Which facility part (an ABS signal, a Panel block) a warning is about, and the
 * split both editors use to show a part's warnings at the part and only the
 * rest at the top. Pure; the wording is `facilityWarningText`.
 */
import type { FacilityWarning } from '$lib/utils/facilityWarningText';

/** The part a warning is about: a mismatch's signal or entry, a pin clash's entry; null for none. */
export function warningPartId(warning: FacilityWarning): string | null {
  switch (warning.kind) {
    case 'mismatch': return warning.partId;
    case 'pinClash': return warning.entryId;
    case 'unchecked': return null;
  }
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
