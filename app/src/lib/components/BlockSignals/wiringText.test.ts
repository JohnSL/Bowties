import { describe, expect, it } from 'vitest';
import type { ComposeIssue, SignalOutputHost } from '$lib/api/signaling';
import type { FacilityWarning } from '$lib/utils/facilityWarningText';
import { attentionText, issueText, lampOfWarning } from './wiringText';

const OUTPUTS: SignalOutputHost['outputs'] = [
  { ordinal: 10, label: '#10 H3-Y', owner: 'Mast 1', claimants: [{ kind: 'mast', mast: 1 }] },
  { ordinal: 11, label: '#11 H4-R', owner: 'Mast 2', claimants: [{ kind: 'mast', mast: 2, facility: { facilityId: 'fac-1', name: 'Mill Signals' } }] },
];

const conflict = (output: number, owner: string, withDetail = true): ComposeIssue => ({
  code: 'outputInUse', signalId: 'sig-1', nodeKey: 'N', detail: 'x',
  ...(withDetail ? { bindingIssue: { kind: 'signalOutputConflict', signalId: 'sig-1', nodeKey: 'N', output, owner } } : {}),
}) as ComposeIssue;

describe('issueText outputInUse', () => {
  it('names an owner configured outside Bowties', () => {
    expect(issueText(conflict(10, 'Mast 1'), 'searchlightThreeLed', OUTPUTS)).toBe('#10 H3-Y is used by Outside Bowties · Mast 1.');
  });

  it('names the Bowties facility that owns the pin', () => {
    expect(issueText(conflict(11, 'Mast 2'), 'searchlightThreeLed', OUTPUTS)).toBe('#11 H4-R is used by Mill Signals.');
  });

  it('falls back to the pin number when the host does not list the pin', () => {
    expect(issueText(conflict(12, 'Mast 4'), 'searchlightThreeLed', OUTPUTS)).toBe('#12 is used by Mast 4, configured outside Bowties.');
  });

  it('keeps the generic text without a binding issue', () => {
    expect(issueText(conflict(10, 'Mast 1', false), 'searchlightThreeLed', OUTPUTS)).toBe('A chosen pin is already in use by another signal. Choose a free pin.');
  });
});

describe('issueText outputInUse naming another signal in the edit', () => {
  const sibling = (output: number, holderName: string): ComposeIssue =>
    ({
      code: 'outputInUse', signalId: 'sig-2', nodeKey: 'N', detail: 'x',
      bindingIssue: {
        kind: 'signalOutputHeldBySignal', signalId: 'sig-2', nodeKey: 'N', output,
        holderSignalId: 'sig-3', holderName,
      },
    }) as ComposeIssue;

  it('names the pin and the other signal from the structured issue', () => {
    expect(issueText(sibling(10, 'Signal 2'), 'searchlightThreeLed', OUTPUTS)).toBe(
      '#10 H3-Y is already used by Signal 2. Choose a free pin.',
    );
  });

  it('falls back to the pin number when the host does not list the pin', () => {
    expect(issueText(sibling(12, 'Signal 2'), 'searchlightThreeLed', OUTPUTS)).toBe('#12 is already used by Signal 2. Choose a free pin.');
  });
});

describe('issueText Logic placement issues', () => {
  const logicIssue = (code: ComposeIssue['code'], logic?: number[]): ComposeIssue => ({
    code, signalId: null, nodeKey: 'N', detail: 'backend detail', ...(logic ? { logic } : {}),
  });

  it('names one Logic or several for a Function value the board does not define', () => {
    expect(issueText(logicIssue('logicUndefinedFunction', [3]), 'searchlightThreeLed', OUTPUTS)).toBe(
      'Logic 3 has a Function value this board does not define. Fix it on the board, or release it, before Bowties places signals here.',
    );
    expect(issueText(logicIssue('logicUndefinedFunction', [3, 5, 7]), 'searchlightThreeLed', OUTPUTS)).toBe(
      'Logic 3, 5 and 7 have a Function value this board does not define. Fix it on the board, or release it, before Bowties places signals here.',
    );
  });

  it('words a group with no end, and an unread Logic', () => {
    expect(issueText(logicIssue('logicUnterminatedGroup', [4, 5]), 'searchlightThreeLed', OUTPUTS)).toBe(
      'Logic 4 and 5 start a group that never ends with a Last (Single) Logic. Fix it on the board, or release it, before Bowties places signals here.',
    );
    expect(issueText(logicIssue('logicUnread', [2]), 'searchlightThreeLed', OUTPUTS)).toBe(
      'Logic 2 could not be read from this board. Check that the node is online, then try again.',
    );
  });

  it('falls back to the backend detail when the issue names no Logic', () => {
    expect(issueText(logicIssue('logicUnread'), 'searchlightThreeLed', OUTPUTS)).toBe('backend detail');
  });
});

describe('issueText two-block issues', () => {
  const issue = (code: ComposeIssue['code'], detail = 'backend detail'): ComposeIssue => ({
    code, signalId: 'sig-1', nodeKey: 'N', detail,
  });

  it('words a board with no free Track Circuit', () => {
    expect(issueText(issue('noFreeTrackCircuit'), 'searchlightThreeLed', OUTPUTS)).toBe('This Signal LCC has no free Track Circuit left for these signals. Choose another Signal LCC.');
  });

  it('keeps the backend detail for an unread Link Address, which names the next signal', () => {
    const detail = "The Link Address of Next signal's mast has not been read from the board.";
    expect(issueText(issue('linkAddressMissing', detail), 'searchlightThreeLed', OUTPUTS)).toBe(detail);
  });
});

describe('attentionText', () => {
  it('words each missing choice and defers an issue item to issueText', () => {
    expect(attentionText({ kind: 'missing', what: 'signalLcc' }, 'searchlightThreeLed', [])).toMatch(/Signal LCC/);
    expect(attentionText({ kind: 'missing', what: 'pins', lamps: ['stop'] }, 'searchlightThreeLed', [])).toBe('Head 1: choose a pin for the red lamp.');
    expect(attentionText({ kind: 'missing', what: 'pins', lamps: ['stop', 'clear'] }, 'searchlightThreeLed', [])).toBe('Head 1: choose pins for the red and green lamps.');
    expect(attentionText({ kind: 'missing', what: 'pins', lamps: ['stop', 'approach', 'clear'] }, 'searchlightThreeLed', [])).toBe(
      'Head 1: choose pins for the red, yellow and green lamps.',
    );
    const issue = conflict(10, 'Mast 1');
    expect(attentionText({ kind: 'issue', issue }, 'searchlightThreeLed', OUTPUTS)).toBe(issueText(issue, 'searchlightThreeLed', OUTPUTS));
  });
});

describe('lampOfWarning', () => {
  const mismatch = (role: Extract<FacilityWarning, { kind: 'mismatch' }>['role']): FacilityWarning => ({
    kind: 'mismatch', nodeKey: 'N', space: 253, address: 16, label: 'x', boardValue: '8', savedValue: '10',
    restorable: true, partName: null, partId: 'sig-1', role,
  });

  it('reads the lamp from the structured role, not from wording', () => {
    expect(lampOfWarning(mismatch({ kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' }))).toBe('stop');
    expect(lampOfWarning(mismatch({ kind: 'signalLamp', lamp: 'clear', lampIndex: 2, aspect: 'approach' }))).toBe('clear');
  });

  it('is null for an unused lamp, a panel lamp field, no role, or another warning kind', () => {
    expect(lampOfWarning(mismatch({ kind: 'signalLamp', lamp: 'unused', lampIndex: 3, aspect: 'clear' }))).toBeNull();
    expect(lampOfWarning(mismatch({ kind: 'panelLamp', field: 'pin' }))).toBeNull();
    expect(lampOfWarning(mismatch(null))).toBeNull();
    expect(lampOfWarning({ kind: 'unchecked', reason: 'signalWiringMissing', detail: 'd' })).toBeNull();
  });
});

describe('wording for any number of lamps', () => {
  const issue = (code: ComposeIssue['code'], extra: Partial<ComposeIssue> = {}): ComposeIssue =>
    ({ code, signalId: 'sig-1', nodeKey: 'N', detail: 'backend detail', ...extra });

  it('asks for the yellow lamp\'s pin', () => {
    expect(attentionText({ kind: 'missing', what: 'pins', lamps: ['approach'] }, 'searchlightThreeLed', [])).toBe('Head 1: choose a pin for the yellow lamp.');
  });

  it('does not say which colors a signal has when none is picked or the board cannot drive it', () => {
    expect(issueText(issue('wiringMissing'), 'searchlightThreeLed', [])).toBe('Choose a Signal LCC and a pin for each lamp of this signal.');
    expect(issueText(issue('styleUnsupported'), 'searchlightThreeLed', [])).toBe('This Signal LCC cannot drive this type of signal.');
  });

  it('names the two lamps that share a pin', () => {
    const shared = issue('outputDuplicate', {
      bindingIssue: { kind: 'duplicateSignalOutputs', signalId: 'sig-1', nodeKey: 'N', output: 3, lamps: ['approach', 'clear'] },
    });
    expect(issueText(shared, 'searchlightThreeLed', [])).toBe('The yellow and green lamps need different pins.');
  });

  it('asks for different pins without naming lamps when the issue names none', () => {
    expect(issueText(issue('outputDuplicate'), 'searchlightThreeLed', [])).toBe('Two lamps of this signal use the same pin. Give each lamp its own pin.');
  });

  it('reads the yellow lamp from a warning about it', () => {
    expect(lampOfWarning({
      kind: 'mismatch', nodeKey: 'N', space: 253, address: 16, label: 'x', boardValue: '8', savedValue: '10',
      restorable: true, partName: null, partId: 'sig-1', role: { kind: 'signalLamp', lamp: 'approach', lampIndex: 2, aspect: 'approach' },
    })).toBe('approach');
  });
});

describe('wording by signal type', () => {
  const shared: ComposeIssue = {
    code: 'outputDuplicate', signalId: 'sig-1', nodeKey: 'N', detail: 'x',
    bindingIssue: { kind: 'duplicateSignalOutputs', signalId: 'sig-1', nodeKey: 'N', output: 3, lamps: ['stop', 'approach'] },
  };

  it('asks for the pins of position light rows', () => {
    expect(attentionText({ kind: 'missing', what: 'pins', lamps: ['stop'] }, 'positionLight', [])).toBe('Head 1: choose a pin for the horizontal row.');
    expect(attentionText({ kind: 'missing', what: 'pins', lamps: ['stop', 'approach', 'clear'] }, 'positionLight', [])).toBe(
      'Head 1: choose pins for the horizontal, diagonal and vertical rows.',
    );
    expect(issueText(shared, 'positionLight', [])).toBe('The horizontal and diagonal rows need different pins.');
  });

  it('asks for the pins of color position light pairs', () => {
    expect(attentionText({ kind: 'missing', what: 'pins', lamps: ['stop'] }, 'colorPositionLight', [])).toBe('Head 1: choose a pin for the red pair.');
    expect(issueText(shared, 'colorPositionLight', [])).toBe('The red and yellow pairs need different pins.');
  });
});
