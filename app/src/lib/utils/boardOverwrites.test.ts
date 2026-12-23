import { describe, it, expect } from 'vitest';
import { boardOutcomeFor, boardOverwrites } from './boardOverwrites';
import type { FacilityWarning } from './facilityWarningText';
import type { MismatchDto } from '$lib/api/reread';
import type { TreeConfigValue } from '$lib/types/nodeTree';

const NODE = '020157000001';

const mismatch = (over: Partial<MismatchDto> = {}) => ({
  nodeKey: NODE, space: 253, offset: '0x00000010', restoreValue: '10', ...over,
}) as MismatchDto;

const edit = (value: TreeConfigValue, over: Partial<{ nodeKey: string; space: number; address: number }> = {}) => ({
  nodeKey: NODE, space: 253, address: 16, value, ...over,
});

describe('boardOverwrites', () => {
  it('says Done puts back the saved value when the edit equals the restore value', () => {
    expect(boardOverwrites([mismatch()], [edit({ type: 'int', value: 10 })])).toEqual([
      { nodeKey: NODE, space: 253, address: 16, outcome: { kind: 'putsBack' } },
    ]);
  });

  it('says Done changes it to another value when the edit differs from the restore value', () => {
    expect(boardOverwrites([mismatch()], [edit({ type: 'int', value: 12 })])).toEqual([
      { nodeKey: NODE, space: 253, address: 16, outcome: { kind: 'changesTo', value: '12' } },
    ]);
  });

  it('compares event IDs by their canonical hex and shows the new one', () => {
    const hex = '0501010100000001';
    const bytes = [5, 1, 1, 1, 0, 0, 0, 1];
    const m = mismatch({ restoreValue: hex });
    expect(boardOverwrites([m], [edit({ type: 'eventId', bytes, hex })])[0].outcome).toEqual({ kind: 'putsBack' });
    const other = '0501010100000002';
    expect(boardOverwrites([m], [edit({ type: 'eventId', bytes: [5, 1, 1, 1, 0, 0, 0, 2], hex: other })])[0].outcome).toEqual({
      kind: 'changesTo', value: '05.01.01.01.00.00.00.02',
    });
  });

  it('joins on the canonical node key', () => {
    const result = boardOverwrites([mismatch()], [edit({ type: 'int', value: 10 }, { nodeKey: '02.01.57.00.00.01' })]);
    expect(result).toHaveLength(1);
  });

  it('lists nothing for an edit with no mismatch (create mode, fresh event IDs, a panel pin)', () => {
    const edits = [
      edit({ type: 'int', value: 10 }, { address: 99 }),
      edit({ type: 'int', value: 10 }, { space: 251 }),
      edit({ type: 'int', value: 10 }, { nodeKey: '020157000002' }),
    ];
    expect(boardOverwrites([mismatch()], edits)).toEqual([]);
    expect(boardOverwrites([], edits)).toEqual([]);
  });

  it('lists nothing when there are no edits', () => {
    expect(boardOverwrites([mismatch()], [])).toEqual([]);
  });

  it('never calls an edit a put-back when the mismatch has no restore value', () => {
    expect(boardOverwrites([mismatch({ restoreValue: null })], [edit({ type: 'int', value: 10 })])[0].outcome).toEqual({
      kind: 'changesTo', value: '10',
    });
  });
});

describe('boardOutcomeFor', () => {
  it('finds the outcome for the mismatch warning at the same node, space and address', () => {
    const overwrites = boardOverwrites([mismatch()], [edit({ type: 'int', value: 10 })]);
    const warning = { kind: 'mismatch', nodeKey: '02.01.57.00.00.01', space: 253, address: 16 } as FacilityWarning;
    expect(boardOutcomeFor(overwrites, warning)).toEqual({ kind: 'putsBack' });
    expect(boardOutcomeFor(overwrites, { ...warning, address: 17 } as FacilityWarning)).toBeUndefined();
    expect(boardOutcomeFor(overwrites, { kind: 'unchecked', reason: 'signalWiringMissing', detail: '' })).toBeUndefined();
  });
});
