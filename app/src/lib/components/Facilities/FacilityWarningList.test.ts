import { describe, expect, it } from 'vitest';
import { render, screen, within } from '@testing-library/svelte';
import FacilityWarningList from './FacilityWarningList.svelte';
import type { BoardOutcome, FacilityWarning } from '$lib/layout';

const mismatch = (over: Partial<Extract<FacilityWarning, { kind: 'mismatch' }>> = {}): FacilityWarning => ({
  kind: 'mismatch', nodeKey: '050101010101', space: 253, address: 16, label: 'Mast.Lamp Selection',
  boardValue: '#8', savedValue: '#10', restorable: true, partName: 'B3 East', partId: 'sig-a', role: null, ...over,
});
const clash: FacilityWarning = { kind: 'pinClash', entryId: 'e1', nodeKey: '050101010101', pin: 8, pinLabel: '#8', claimant: { kind: 'mast', mast: 1, facility: { facilityId: 'f-1', name: 'Test' }, partId: 's1', lamp: 'stop' }, claimantPartName: 'B3 East', claimantSignalType: 'searchlightTwoLed' };
const unchecked: FacilityWarning = { kind: 'unchecked', reason: 'signalWiringMissing', detail: 'no signal wiring saved' };

describe('FacilityWarningList', () => {
  it('renders nothing when there is nothing to report', () => {
    const { container } = render(FacilityWarningList, { warnings: [] });
    expect(container.querySelector('li')).toBeNull();
  });

  it('writes each warning in the card wording', () => {
    render(FacilityWarningList, { warnings: [mismatch(), clash, unchecked] });
    expect(screen.getByText("On the board, B3 East's Mast.Lamp Selection is #8; the saved setting is #10.")).toBeInTheDocument();
    expect(screen.getByText('Pin #8 is also used by B3 East · Red (Test)')).toBeInTheDocument();
    expect(screen.getByText("Can't check: no signal wiring saved")).toBeInTheDocument();
  });

  it('adds what Done does in the editor form, and lists the values Done changes back', () => {
    const outcomes = (w: FacilityWarning): BoardOutcome | undefined => (w.kind === 'mismatch' ? { kind: 'putsBack' } : undefined);
    render(FacilityWarningList, { warnings: [mismatch(), clash], outcomes, editor: true });
    expect(screen.getByText("On the board, B3 East's Mast.Lamp Selection is #8; the saved setting is #10. Done puts back #10.")).toBeInTheDocument();
    const list = screen.getByRole('list', { name: 'Done changes these board values back' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(1);
  });

  it('has no Done list when Done changes nothing back', () => {
    render(FacilityWarningList, { warnings: [clash, unchecked], editor: true });
    expect(screen.queryByRole('list', { name: 'Done changes these board values back' })).toBeNull();
    expect(screen.getByText(/Done writes the facility's settings to the board/)).toBeInTheDocument();
  });

  it('says what Done changes the board value to when it is not the saved setting', () => {
    render(FacilityWarningList, { warnings: [mismatch()], outcomes: () => ({ kind: 'changesTo', value: '#12' }), editor: true });
    expect(screen.getAllByText(/Done changes it to #12/).length).toBeGreaterThan(0);
  });

  it('shows only the warnings, or only the Done list, when asked for one section', () => {
    const outcomes = () => ({ kind: 'putsBack' } as BoardOutcome);
    const { unmount } = render(FacilityWarningList, { warnings: [mismatch()], outcomes, editor: true, section: 'warnings' });
    expect(screen.getByText(/the saved setting is #10/)).toBeInTheDocument();
    expect(screen.queryByRole('list', { name: 'Done changes these board values back' })).toBeNull();
    unmount();
    render(FacilityWarningList, { warnings: [mismatch()], outcomes, editor: true, section: 'doneChanges' });
    expect(screen.getByRole('list', { name: 'Done changes these board values back' })).toBeInTheDocument();
    expect(screen.queryByTestId('facility-warnings')).toBeNull();
  });
});
