/**
 * Facility attention wording shared by the Railroad cards: the one summary line and
 * the status chip that says how many warnings are left to fix. Pure; the cards pass
 * in the facility's warning count (`effectiveLayoutStore.facilityWarnings`).
 */

export interface StatusChip {
  text: string;
  tone: 'neutral' | 'incomplete' | 'wired';
}

export function attentionSummaryText(count: number): string {
  return `${count} ${count === 1 ? 'needs' : 'need'} attention · Open Edit to review`;
}

/** A wired facility with warnings reads "Wired · N to fix"; every other chip is unchanged. */
export function withAttentionStatus(chip: StatusChip, warningCount: number): StatusChip {
  if (chip.tone !== 'wired' || warningCount === 0) return chip;
  return { text: `${chip.text} · ${warningCount} to fix`, tone: 'incomplete' };
}
