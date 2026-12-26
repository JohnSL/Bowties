import { describe, it, expect } from 'vitest';
import { facilityWarningText, fieldRoleText, type FacilityWarning } from './facilityWarningText';

const mismatch = (over: Partial<Extract<FacilityWarning, { kind: 'mismatch' }>> = {}): FacilityWarning => ({
  kind: 'mismatch', nodeKey: '020157000001', space: 253, address: 16, label: 'Lamp Selection',
  boardValue: '#8 H2-L', savedValue: '#10 H3-Y', restorable: true, partName: 'B3 East', partId: 'sig-a', role: null, ...over,
});

describe('facilityWarningText', () => {
  it('words a mismatch for the card, naming the part when known', () => {
    expect(facilityWarningText(mismatch())).toBe(
      "On the board, B3 East's Lamp Selection is #8 H2-L; the saved setting is #10 H3-Y.",
    );
    expect(facilityWarningText(mismatch({ partName: null }))).toBe(
      'On the board, Lamp Selection is #8 H2-L; the saved setting is #10 H3-Y.',
    );
  });

  it('adds what Done does in the editor form', () => {
    expect(facilityWarningText(mismatch(), { outcome: { kind: 'putsBack' } })).toBe(
      "On the board, B3 East's Lamp Selection is #8 H2-L; the saved setting is #10 H3-Y. Done puts back #10 H3-Y.",
    );
    expect(facilityWarningText(mismatch(), { outcome: { kind: 'changesTo', value: '#12 H4-G' } })).toBe(
      "On the board, B3 East's Lamp Selection is #8 H2-L; the saved setting is #10 H3-Y. Done changes it to #12 H4-G.",
    );
    expect(facilityWarningText(mismatch(), {})).toBe(facilityWarningText(mismatch()));
  });

  it('words a pin clash the same in both forms', () => {
    const clash: FacilityWarning = {
      kind: 'pinClash', entryId: 'e1', nodeKey: '020157000001', pin: 8, pinLabel: '#8 H2-L',
      claimant: { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Test' }, partId: 's1', lamp: 'stop' }, claimantPartName: 'B3 East', claimantSignalType: 'searchlightTwoLed',
    };
    expect(facilityWarningText(clash)).toBe('Pin #8 H2-L is also used by B3 East · Red (Test)');
    expect(facilityWarningText(clash, {})).toBe('Pin #8 H2-L is also used by B3 East · Red (Test)');
  });

  it('words an unchecked facility for the card and the editor', () => {
    const unchecked: FacilityWarning = { kind: 'unchecked', reason: 'signalWiringMissing', detail: 'Main 1 has no wiring.' };
    expect(facilityWarningText(unchecked)).toBe("Can't check: Main 1 has no wiring.");
    expect(facilityWarningText(unchecked, {})).toBe(
      "Bowties couldn't check this facility against the board. Done writes the facility's settings to the board, replacing any changes made outside Bowties.",
    );
  });

  it('words a mixed lamp on the card by its signal and lamp, and sends the user to Edit', () => {
    const mixed: FacilityWarning = {
      kind: 'unchecked', reason: 'signalLampMixed', detail: 'The red lamp of B3 East is not on a single output pin of its board.',
      partId: 'sig-a', partName: 'B3 East', lamp: 'stop', signalType: 'searchlightTwoLed',
    };
    expect(facilityWarningText(mixed)).toBe("B3 East's red lamp is set to two different pins on the board. Open Edit to choose one.");
    const unnamed: FacilityWarning = { ...mixed, partName: null };
    expect(facilityWarningText(unnamed)).toBe("A signal's red lamp is set to two different pins on the board. Open Edit to choose one.");
  });
});

describe('fieldRoleText', () => {
  it('words a signal lamp by its colour and aspect, and an unused slot by its number', () => {
    expect(fieldRoleText({ kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' }, 'searchlightThreeLed')).toBe('Red lamp · Stop');
    expect(fieldRoleText({ kind: 'signalLamp', lamp: 'clear', lampIndex: 1, aspect: 'clear' }, 'searchlightThreeLed')).toBe('Green lamp · Clear');
    expect(fieldRoleText({ kind: 'signalLamp', lamp: 'unused', lampIndex: 3, aspect: 'approach' }, 'searchlightThreeLed')).toBe('Unused lamp 3 · Approach');
  });

  it('words each panel lamp field', () => {
    const words = (field: 'pin' | 'onEvent' | 'offEvent' | 'description') => fieldRoleText({ kind: 'panelLamp', field }, null);
    expect([words('pin'), words('onEvent'), words('offEvent'), words('description')]).toEqual([
      'Lamp pin', 'Lamp On event', 'Lamp Off event', 'Lamp description',
    ]);
  });
});

describe('the Approach lamp in warnings', () => {
  it('is called yellow', () => {
    expect(fieldRoleText({ kind: 'signalLamp', lamp: 'approach', lampIndex: 2, aspect: 'approach' }, 'searchlightThreeLed')).toBe('Yellow lamp · Approach');
    expect(facilityWarningText({ kind: 'unchecked', reason: 'signalLampMixed', detail: 'd', partName: 'East', lamp: 'approach', signalType: 'searchlightThreeLed' }))
      .toBe("East's yellow lamp is set to two different pins on the board. Open Edit to choose one.");
  });
});

describe('warnings about position and color position lights', () => {
  it('words the field role by row or pair', () => {
    expect(fieldRoleText({ kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' }, 'positionLight')).toBe('Horizontal row · Stop');
    expect(fieldRoleText({ kind: 'signalLamp', lamp: 'stop', lampIndex: 1, aspect: 'stop' }, 'colorPositionLight')).toBe('Red pair · Stop');
  });

  it("names the claimant's lamp and the mixed lamp by row or pair", () => {
    expect(facilityWarningText({
      kind: 'pinClash', entryId: 'e1', nodeKey: 'N', pin: 8, pinLabel: '#8 H2-L',
      claimant: { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'East Signals' }, partId: 's1', lamp: 'stop' },
      claimantPartName: 'B1 East', claimantSignalType: 'positionLight',
    })).toBe('Pin #8 H2-L is also used by B1 East · Horizontal row (East Signals)');
    expect(facilityWarningText({
      kind: 'unchecked', reason: 'signalLampMixed', detail: 'd', partName: 'East', lamp: 'stop', signalType: 'colorPositionLight',
    })).toBe("East's red pair is set to two different pins on the board. Open Edit to choose one.");
  });
});

describe('a lamp that cannot be checked', () => {
  const unchecked: FacilityWarning = {
    kind: 'unchecked', reason: 'signalWiringMissing', detail: 'A lamp of B1 East is not on a single output pin of its board.',
    partId: 'sig-a', partName: 'B1 East', lamp: 'stop', signalType: 'positionLight',
  };

  it("is worded on the card from the signal type and the lamp", () => {
    expect(facilityWarningText(unchecked)).toBe("Can't check: B1 East's horizontal row is not on a single output pin of its board.");
    expect(facilityWarningText({ ...unchecked, signalType: 'searchlightTwoLed' })).toBe(
      "Can't check: B1 East's red lamp is not on a single output pin of its board.",
    );
  });

  it('keeps the editor form', () => {
    expect(facilityWarningText(unchecked, {})).toMatch(/^Bowties couldn't check this facility/);
  });
});
