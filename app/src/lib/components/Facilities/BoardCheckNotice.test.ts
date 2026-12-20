import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import BoardCheckNotice from './BoardCheckNotice.svelte';
import type { MismatchDto, UncheckedFacilityDto } from '$lib/api/reread';

const mismatch = (explanation: string) => ({ explanations: [explanation] }) as unknown as MismatchDto;
const notice = (detail: string) =>
  ({ facilityId: 'f-1', name: 'Mainline', nodeKeys: [], reason: 'signalWiringMissing', detail }) as unknown as UncheckedFacilityDto;

describe('BoardCheckNotice', () => {
  it('counts mismatched fields and explains them in the tooltip', () => {
    render(BoardCheckNotice, { mismatches: [mismatch('A'), mismatch('B')], unchecked: [] });
    expect(screen.getByText("Doesn't match the board (2 fields)")).toHaveAttribute('title', 'A\nB');
  });

  it('uses the singular for one field', () => {
    render(BoardCheckNotice, { mismatches: [mismatch('A')], unchecked: [] });
    expect(screen.getByText("Doesn't match the board (1 field)")).toBeInTheDocument();
  });

  it("shows why it can't be checked, without a mismatch chip", () => {
    render(BoardCheckNotice, { mismatches: [], unchecked: [notice('no signal wiring saved')] });
    expect(screen.getByText("Can't check: no signal wiring saved")).toBeInTheDocument();
    expect(screen.queryByText(/Doesn't match the board/)).toBeNull();
  });

  it('renders nothing when there is nothing to report', () => {
    const { container } = render(BoardCheckNotice, { mismatches: [], unchecked: [] });
    expect(container.querySelector('p')).toBeNull();
  });
});
