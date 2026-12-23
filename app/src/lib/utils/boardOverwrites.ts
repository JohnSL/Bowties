/**
 * Which board values Done changes: the join of a facility's mismatches with the
 * edits its dry-run compose produced, on (node, space, address). An edit equal
 * to the mismatch's restore value puts the saved setting back; any other edit
 * changes the board value to something else. An edit with no mismatch (create
 * mode, a fresh event ID, a Panel pin) is not listed.
 */
import type { MismatchDto } from '$lib/api/reread';
import type { TreeConfigValue } from '$lib/types/nodeTree';
import { offsetHexToAddress, parseLeafValue } from '$lib/utils/editKey';
import { formatTreeConfigValue } from '$lib/utils/formatters';
import { toCanonicalNodeKey } from '$lib/utils/nodeKey';
import type { BoardOutcome, FacilityWarning } from '$lib/utils/facilityWarningText';

export interface BoardOverwrite {
  nodeKey: string;
  space: number;
  address: number;
  outcome: BoardOutcome;
}

interface EditAt {
  nodeKey: string;
  space: number;
  address: number;
  value: TreeConfigValue;
}

function sameValue(a: TreeConfigValue, b: TreeConfigValue): boolean {
  if (a.type === 'eventId' && b.type === 'eventId') return a.hex === b.hex;
  return a.type === b.type && 'value' in a && 'value' in b && a.value === b.value;
}

export function boardOverwrites(
  mismatches: readonly Pick<MismatchDto, 'nodeKey' | 'space' | 'offset' | 'restoreValue'>[],
  edits: readonly EditAt[],
): BoardOverwrite[] {
  const out: BoardOverwrite[] = [];
  for (const edit of edits) {
    const key = toCanonicalNodeKey(edit.nodeKey);
    const hit = mismatches.find(
      (m) =>
        toCanonicalNodeKey(m.nodeKey) === key && m.space === edit.space && offsetHexToAddress(m.offset) === edit.address,
    );
    if (!hit) continue;
    // The edit's own type is the leaf's element type: the compose writes typed values.
    const restore = parseLeafValue(hit.restoreValue, { elementType: edit.value.type });
    out.push({
      nodeKey: key,
      space: edit.space,
      address: edit.address,
      outcome:
        restore && sameValue(restore, edit.value)
          ? { kind: 'putsBack' }
          : { kind: 'changesTo', value: formatTreeConfigValue(edit.value) },
    });
  }
  return out;
}

/** What Done does with one mismatch warning: the overwrite at the same node, space and address, if any. */
export function boardOutcomeFor(overwrites: readonly BoardOverwrite[], warning: FacilityWarning): BoardOutcome | undefined {
  if (warning.kind !== 'mismatch') return undefined;
  const key = toCanonicalNodeKey(warning.nodeKey);
  return overwrites.find((o) => o.nodeKey === key && o.space === warning.space && o.address === warning.address)?.outcome;
}