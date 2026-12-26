import { describe, expect, it } from 'vitest';
import type { ComposeIssue, PinClaimant } from '$lib/api/signaling';
import { outputInUseText, pinOwnedElsewhereText, signalLampMixedText } from './wiringIssueText';

const TEST = { facilityId: 'f-1', name: 'Test' };
const PANEL = { facilityId: 'p-1', name: 'Test Panel' };
const naming = { partName: (c: PinClaimant) => (c.partId === 's1' ? 'B3 East' : c.partId === 'e1' ? 'B4' : null), signalType: () => 'searchlightTwoLed' as const };

const mast: PinClaimant = { kind: 'mast', mast: 1, facility: TEST, partId: 's1', lamp: 'stop' };
const lamp: PinClaimant = { kind: 'directLamp', row: 4, facility: PANEL, partId: 'e1' };
const outside: PinClaimant = { kind: 'mast', mast: 3 };

const OUTPUTS = [
  { ordinal: 8, label: '#8 H2-L', owner: 'Mast 1', claimants: [mast, lamp] },
  { ordinal: 9, label: '#9 H2-R', owner: 'Mast 3', claimants: [outside] },
  { ordinal: 10, label: '#10 H3-Y', owner: 'Mast 5' },
];

const conflict = (output: number, owner: string): ComposeIssue => ({
  code: 'outputInUse', signalId: 'sig-1', nodeKey: 'N', detail: 'x',
  bindingIssue: { kind: 'signalOutputConflict', signalId: 'sig-1', nodeKey: 'N', output, owner },
}) as ComposeIssue;

describe('outputInUseText (ABS)', () => {
  it('names every user of the pin in the shared wording', () => {
    expect(outputInUseText(conflict(8, 'Mast 1'), OUTPUTS, naming)).toBe('#8 H2-L is used by B3 East · Red (Test) and B4 (Test Panel).');
  });

  it('names an owner outside Bowties', () => {
    expect(outputInUseText(conflict(9, 'Mast 3'), OUTPUTS, naming)).toBe('#9 H2-R is used by Outside Bowties · Mast 3.');
  });

  it('falls back to the board owner text when the pin lists no claimants, and to the pin number when it is not listed', () => {
    expect(outputInUseText(conflict(10, 'Mast 5'), OUTPUTS, naming)).toBe('#10 H3-Y is used by Mast 5, configured outside Bowties.');
    expect(outputInUseText(conflict(12, 'Mast 4'), OUTPUTS, naming)).toBe('#12 is used by Mast 4, configured outside Bowties.');
  });

  it('names a signal of the same edit that holds the pin', () => {
    const held = { code: 'outputInUse', signalId: 's', nodeKey: 'N', detail: 'x', bindingIssue: { kind: 'signalOutputHeldBySignal', output: 8, holderName: 'B3 West' } } as unknown as ComposeIssue;
    expect(outputInUseText(held, OUTPUTS, naming)).toBe('#8 H2-L is already used by B3 West. Choose a free pin.');
  });

  it('says nothing without a binding issue', () => {
    expect(outputInUseText({ code: 'outputInUse', signalId: 's', nodeKey: 'N', detail: 'x' } as ComposeIssue, OUTPUTS, naming)).toBeNull();
  });
});

describe('pinOwnedElsewhereText (Panel)', () => {
  it('names the other users of the lamp\'s pin, not the panel\'s own claims', () => {
    const own: PinClaimant = { kind: 'directLamp', row: 1, facility: { facilityId: 'p-own', name: 'Mine' }, partId: 'own' };
    expect(pinOwnedElsewhereText('#8 H2-L', [own, mast], { ...naming, facilityId: 'p-own' }, 'core detail'))
      .toBe('#8 H2-L is used by B3 East · Red (Test).');
  });

  it('keeps the core detail when the board names no other user', () => {
    expect(pinOwnedElsewhereText('#8 H2-L', [], { ...naming, facilityId: 'p-own' }, 'Pin 8 is used by Main ABS.')).toBe('Pin 8 is used by Main ABS.');
  });
});

describe('a lamp that follows the board', () => {
  const pins = [
    { ordinal: 8, label: '#8 H2-L', owner: null },
    { ordinal: 10, label: '#10 H3-Y', owner: null },
    { ordinal: 11, label: '#11 H3-L', owner: null },
  ];

  it('words a mixed lamp by pin, grouping each pin\'s aspects', () => {
    expect(signalLampMixedText('searchlightThreeLed', 'stop', [{ pin: 8, aspects: ['stop'] }, { pin: 10, aspects: ['approach', 'clear'] }], pins)).toBe(
      'Red is set to two different pins on the board: #8 H2-L for Stop and #10 H3-Y for Approach and Clear. Choose one pin for Red.',
    );
  });

  it('words three pins as a list and falls back to the pin number for an unknown pin', () => {
    expect(
      signalLampMixedText('searchlightThreeLed', 'clear', [{ pin: 8, aspects: ['stop'] }, { pin: 10, aspects: ['approach'] }, { pin: 99, aspects: ['clear'] }], pins),
    ).toBe('Green is set to several different pins on the board: #8 H2-L for Stop, #10 H3-Y for Approach and #99 for Clear. Choose one pin for Green.');
  });
});

describe('a mixed Approach lamp', () => {
  it('is called yellow', () => {
    expect(signalLampMixedText('searchlightThreeLed', 'approach', [{ pin: 8, aspects: ['approach'] }, { pin: 10, aspects: ['approach'] }], [])).toBe(
      'Yellow is set to two different pins on the board: #8 for Approach and #10 for Approach. Choose one pin for Yellow.',
    );
  });
});

describe('signalLampMixedText for a position light', () => {
  it('names the row', () => {
    expect(signalLampMixedText('positionLight', 'stop', [{ pin: 8, aspects: ['stop'] }, { pin: 10, aspects: ['approach'] }], [])).toBe(
      'Horizontal row is set to two different pins on the board: #8 for Stop and #10 for Approach. Choose one pin for Horizontal row.',
    );
  });
});
