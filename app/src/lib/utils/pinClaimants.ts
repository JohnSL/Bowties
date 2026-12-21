/** Words for a pin that more than one owner selects (a pin clash). */

/** "A", "A and B", "A, B and C". */
export function joinClaimantNames(names: string[]): string {
  return names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}` : (names[0] ?? '');
}

/** "also used by A and B": the other users of a pin the selected lamp or block is on. */
export function alsoUsedByText(names: string[]): string {
  return `also used by ${joinClaimantNames(names)}`;
}

/** The pin map's sub-label for a selected pin in conflict. */
export function conflictSubLabel(names: string[]): string {
  const text = alsoUsedByText(names);
  return text[0].toUpperCase() + text.slice(1);
}
