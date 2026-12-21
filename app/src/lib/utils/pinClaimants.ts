/** Words for a pin that more than one owner selects (a pin clash). */

/** "A", "A and B", "A, B and C". */
export function joinClaimantNames(names: string[]): string {
  return names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}` : (names[0] ?? '');
}
