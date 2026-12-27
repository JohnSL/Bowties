import { describe, expect, it } from 'vitest';
import type { PinClaimant } from '$lib/api/signaling';
import { PIN_LEGEND, pinLegend, pinView, type PinHold, type PinViewContext } from './pinView';

const OWN = { facilityId: 'f-own', name: 'Mine' };
const OTHER = { facilityId: 'f-other', name: 'Test' };
const PANEL = { facilityId: 'p-1', name: 'Test Panel' };

const otherMast: PinClaimant = { kind: 'mast', mast: 1, facility: OTHER, partId: 's1', lamp: 'stop' };
const otherLamp: PinClaimant = { kind: 'directLamp', row: 4, facility: PANEL, partId: 'e1' };
const outside: PinClaimant = { kind: 'directLamp', row: 5, description: 'Yard lamp' };
const ownMast: PinClaimant = { kind: 'mast', mast: 2, facility: OWN, partId: 'own-sig', lamp: 'clear' };

const partNames: Record<string, string> = { s1: 'B3 East', e1: 'B4', 'own-sig': 'Own signal' };
const partName = (claimant: PinClaimant) => (claimant.partId ? (partNames[claimant.partId] ?? null) : null);

const pin = (claimants: PinClaimant[]) => ({ output: 8, label: '#8 H2-L', claimants });
const ctx = (over: Partial<PinViewContext> = {}): PinViewContext => ({ facilityId: 'f-own', partNoun: 'signal', partName, signalType: () => 'searchlightTwoLed', ...over });
const held = (hold: PinHold | null) => ({ held: () => hold });

describe('pinView for an ABS signal', () => {
  it('shows a pin nobody claims as free', () => {
    expect(pinView(pin([]), ctx())).toEqual({ state: 'free', who: 'Free', ariaLabel: '#8 H2-L: Free', disabled: false });
  });

  it('shows the selected lamp, and its other lamp as this signal', () => {
    expect(pinView(pin([]), ctx(held({ kind: 'selected', who: 'Red' })))).toMatchObject({
      state: 'selected', who: 'Red', ariaLabel: '#8 H2-L: This signal', disabled: false,
    });
    expect(pinView(pin([]), ctx(held({ kind: 'ownOther', who: 'Green' })))).toMatchObject({
      state: 'mine', who: 'Green', ariaLabel: '#8 H2-L: This signal',
    });
  });

  it("shows the signal's other lamp in its own conflict state when another user, including one outside Bowties, holds its pin", () => {
    expect(pinView(pin([ownMast, outside]), ctx(held({ kind: 'ownOther', who: 'Green' })))).toMatchObject({
      state: 'mineConflict', who: 'Green',
      subLabel: 'Also used by Outside Bowties · “Yard lamp”',
      ariaLabel: '#8 H2-L: Green, in conflict: also used by Outside Bowties · “Yard lamp”',
    });
  });

  it('shows the selected lamp in conflict, naming the other users', () => {
    expect(pinView(pin([ownMast, otherLamp, outside]), ctx(held({ kind: 'selected', who: 'Red' })))).toMatchObject({
      state: 'conflict',
      who: 'Red',
      subLabel: 'Also used by B4 (Test Panel) and Outside Bowties · “Yard lamp”',
      ariaLabel: '#8 H2-L: Red, in conflict: also used by B4 (Test Panel) and Outside Bowties · “Yard lamp”',
      disabled: false,
    });
  });

  it("shows a mixed lamp's board pin as on the board with its aspects, not selected, and still clickable", () => {
    expect(pinView(pin([]), ctx(held({ kind: 'onBoard', who: 'Red', aspects: ['Approach', 'Clear'] })))).toEqual({
      state: 'onBoard', who: 'Red on board · Approach and Clear', ariaLabel: '#8 H2-L: Red on board in Approach and Clear', disabled: false,
    });
  });

  it("shows the selected mixed lamp's board pins as the strong on-board state, who line 'Red · Stop', conflict kept", () => {
    expect(pinView(pin([]), ctx(held({ kind: 'onBoard', who: 'Red', aspects: ['Stop'], selectedLamp: true })))).toEqual({
      state: 'onBoardSelected', who: 'Red · Stop', ariaLabel: '#8 H2-L: Red on board in Stop', disabled: false,
    });
    expect(pinView(pin([ownMast, otherLamp]), ctx(held({ kind: 'onBoard', who: 'Red', aspects: ['Stop'], selectedLamp: true })))).toMatchObject({
      state: 'onBoardSelected', who: 'Red · Stop', subLabel: 'Also used by B4 (Test Panel)',
    });
  });

  it("keeps a mixed lamp's board pin as on the board when another user holds it, naming that user", () => {
    expect(pinView(pin([ownMast, otherLamp]), ctx(held({ kind: 'onBoard', who: 'Red', aspects: ['Stop'] })))).toMatchObject({
      state: 'onBoard', who: 'Red on board · Stop', subLabel: 'Also used by B4 (Test Panel)',
      ariaLabel: '#8 H2-L: Red on board in Stop, in conflict: also used by B4 (Test Panel)',
    });
  });

  it('shows a pin another signal of the edit holds as used by that signal, disabled', () => {
    expect(pinView(pin([]), ctx(held({ kind: 'sibling', who: 'B3 West · Red' })))).toEqual({
      state: 'sibling', who: 'B3 West · Red', ariaLabel: '#8 H2-L: Used by B3 West · Red', disabled: true,
    });
  });

  it('shows a pin only this facility claims as free, naming the own signal the editor supplies', () => {
    expect(pinView(pin([ownMast]), ctx())).toMatchObject({ state: 'free', who: 'Free' });
    const nameOwn = (claimant: PinClaimant) => (claimant === ownMast ? 'Own signal' : null);
    expect(pinView(pin([ownMast]), ctx({ nameOwn }))).toMatchObject({
      state: 'free', who: 'Own signal · Green, until Done', ariaLabel: '#8 H2-L: Own signal · Green, until Done (this facility)', disabled: false,
    });
  });

  it('shows a pin another facility claims as used by that facility\'s part, disabled', () => {
    expect(pinView(pin([otherMast]), ctx())).toEqual({
      state: 'facility', who: 'B3 East · Red (Test)', ariaLabel: '#8 H2-L: Used by B3 East · Red (Test)', disabled: true,
    });
    expect(pinView(pin([otherMast, otherLamp]), ctx())).toMatchObject({
      state: 'facility', who: 'B3 East · Red (Test) and B4 (Test Panel)',
    });
  });

  it('names this facility\'s own claim the edit no longer holds as "until Done", after the other users, which alone decide the state', () => {
    const nameOwn = (claimant: PinClaimant) => (claimant === ownMast ? 'Own signal' : null);
    expect(pinView(pin([ownMast, otherLamp]), ctx({ nameOwn }))).toMatchObject({
      state: 'facility', who: 'B4 (Test Panel) and Own signal · Green, until Done',
      ariaLabel: '#8 H2-L: Used by B4 (Test Panel) and Own signal · Green, until Done', disabled: true,
    });
    expect(pinView(pin([ownMast, outside]), ctx({ nameOwn }))).toMatchObject({
      state: 'outside', who: 'Outside Bowties · “Yard lamp” and Own signal · Green, until Done',
    });
  });

  it('shows a pin used by another facility and also by an outside lamp as used by a facility, not selectable', () => {
    expect(pinView(pin([otherMast, outside]), ctx())).toMatchObject({ state: 'facility', disabled: true });
  });

  it('shows a pin held outside Bowties as outside, selectable', () => {
    expect(pinView(pin([outside]), ctx())).toEqual({
      state: 'outside', who: 'Outside Bowties · “Yard lamp”', ariaLabel: '#8 H2-L: Outside Bowties · “Yard lamp”', disabled: false,
    });
  });
});

describe('pinView for a Panel block', () => {
  const panel = (over: Partial<PinViewContext> = {}) => ctx({ facilityId: 'p-own', partNoun: 'block', ...over });
  const ownLamp: PinClaimant = { kind: 'directLamp', row: 1, facility: { facilityId: 'p-own', name: 'My Panel' }, partId: 'own-entry' };

  it('shows the selected block\'s pin, in conflict when another claimant has it', () => {
    expect(pinView(pin([ownLamp]), panel(held({ kind: 'selected', who: 'This block' })))).toMatchObject({
      state: 'selected', who: 'This block', ariaLabel: '#8 H2-L: This block',
    });
    expect(pinView(pin([ownLamp, otherMast]), panel(held({ kind: 'selected', who: 'This block' })))).toMatchObject({
      state: 'conflict', who: 'This block', subLabel: 'Also used by B3 East · Red (Test)',
      ariaLabel: '#8 H2-L: This block, in conflict: also used by B3 East · Red (Test)',
    });
  });

  it('shows a pin another block holds in the edit as used by that block', () => {
    expect(pinView(pin([ownLamp]), panel(held({ kind: 'sibling', who: 'Main 1' })))).toMatchObject({
      state: 'sibling', who: 'Main 1', ariaLabel: '#8 H2-L: Used by Main 1', disabled: true,
    });
  });

  it('shows this panel\'s own claim that no block holds in the edit as free', () => {
    expect(pinView(pin([ownLamp]), panel())).toMatchObject({ state: 'free', who: 'Free', disabled: false });
  });

  it('shows another facility\'s claim as used by it, and an outside lamp as outside', () => {
    expect(pinView(pin([otherMast]), panel())).toMatchObject({ state: 'facility', disabled: true });
    expect(pinView(pin([outside]), panel())).toMatchObject({ state: 'outside', who: 'Outside Bowties · “Yard lamp”' });
  });
});

describe('legend', () => {
  it('has one table in one order', () => {
    expect(PIN_LEGEND.map((entry) => entry.state)).toEqual(['selected', 'conflict', 'mine', 'mineConflict', 'onBoardSelected', 'onBoard', 'sibling', 'facility', 'outside', 'free']);
  });

  it('words an ABS legend with the signal\'s other lamp', () => {
    expect(pinLegend('signal', true)).toEqual([
      { state: 'selected', text: 'Selected lamp' },
      { state: 'conflict', text: 'Selected · in conflict' },
      { state: 'mine', text: 'Another lamp of this signal' },
      { state: 'mineConflict', text: 'Another lamp of this signal · in conflict' },
      { state: 'onBoardSelected', text: 'On the board, selected lamp (choose one)' },
      { state: 'onBoard', text: 'On the board (lamp not chosen yet)' },
      { state: 'sibling', text: 'Used by another signal in this facility' },
      { state: 'facility', text: 'Used by another facility' },
      { state: 'outside', text: 'Used outside Bowties' },
      { state: 'free', text: 'Free' },
    ]);
  });

  it('words a Panel legend without the other-lamp entry', () => {
    const legend = pinLegend('block', false);
    expect(legend.map((entry) => entry.state)).toEqual(['selected', 'conflict', 'sibling', 'facility', 'outside', 'free']);
    expect(legend.find((entry) => entry.state === 'sibling')?.text).toBe('Used by another block in this facility');
  });
});
