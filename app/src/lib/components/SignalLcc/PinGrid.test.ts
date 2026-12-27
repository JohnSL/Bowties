import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import PinGrid from './PinGrid.svelte';

const outputs = [
  { ordinal: 1, label: '#1 H1-R' },
  { ordinal: 2, label: '#2 H1-G' },
  { ordinal: 3, label: '#3 H2-R' },
];

const legend = [
  { state: 'free' as const, text: 'Free' },
  { state: 'sibling' as const, text: 'Another block' },
];

function renderGrid(overrides: Record<string, unknown> = {}) {
  const onPinClick = vi.fn();
  const pinView = vi.fn((ordinal: number) =>
    ordinal === 2
      ? { state: 'sibling' as const, who: 'North', ariaLabel: '#2 H1-G: Used by North', disabled: true }
      : { state: 'free' as const, who: 'Free', ariaLabel: `#${ordinal}: Free` },
  );
  render(PinGrid, { props: { outputs, pinView, onPinClick, legend, ariaLabel: 'Pins on Yard', ...overrides } });
  return { onPinClick, pinView };
}

describe('PinGrid', () => {
  it('lays pins out in one labelled group with a row header per head', () => {
    renderGrid();
    const group = screen.getByRole('group', { name: 'Pins on Yard' });
    expect(group.textContent).toContain('H1');
    expect(group.textContent).toContain('H2');
    expect(screen.getAllByRole('button')).toHaveLength(3);
  });

  it('shows each pin label and who line', () => {
    renderGrid();
    const north = screen.getByRole('button', { name: '#2 H1-G: Used by North' });
    expect(north).toHaveTextContent('#2 H1-G');
    expect(north).toHaveTextContent('North');
  });

  it('disables a pin the view marks disabled and reports clicks on the rest by ordinal', async () => {
    const { onPinClick } = renderGrid();
    expect(screen.getByRole('button', { name: '#2 H1-G: Used by North' })).toBeDisabled();
    await fireEvent.click(screen.getByRole('button', { name: '#3: Free' }));
    expect(onPinClick).toHaveBeenCalledWith(3);
  });

  it('draws a swatch and text for every legend entry', () => {
    renderGrid();
    const key = document.querySelector('.pin-key');
    expect(key?.textContent).toContain('Free');
    expect(key?.textContent).toContain('Another block');
    expect(key?.querySelector('i.free')).not.toBeNull();
    expect(key?.querySelector('i.sibling')).not.toBeNull();
  });

  it('exposes the owner for focus return', () => {
    renderGrid({
      pinView: () => ({ state: 'outside', who: 'Mast 1', ariaLabel: 'x', dataOwner: 'Mast 1', inspected: true }),
    });
    const button = screen.getAllByRole('button')[0];
    expect(button.dataset.owner).toBe('Mast 1');
    expect(button.classList.contains('inspected')).toBe(true);
  });
  it('draws a conflict pin as selected with a warning glyph and a visible sub-label, and keeps it clickable', async () => {
    const { onPinClick } = renderGrid({
      pinView: (ordinal: number) =>
        ordinal === 2
          ? { state: 'conflict' as const, who: 'This block', subLabel: 'Also used by signal mast 1 (Test)', ariaLabel: '#2 H1-G: This block, in conflict' }
          : { state: 'free' as const, who: 'Free', ariaLabel: `#${ordinal}: Free` },
      legend: [{ state: 'conflict' as const, text: 'Selected · in conflict' }],
    });
    const conflict = screen.getByRole('button', { name: '#2 H1-G: This block, in conflict' });
    expect(conflict).toBeEnabled();
    expect(conflict).toHaveTextContent('Also used by signal mast 1 (Test)');
    expect(conflict.querySelector('[data-testid="attention-mark"]')).not.toBeNull();
    expect(conflict.classList.contains('conflict')).toBe(true);
    expect(document.querySelector('.pin-key')?.textContent).toContain('Selected · in conflict');
    await fireEvent.click(conflict);
    expect(onPinClick).toHaveBeenCalledWith(2);
  });

  it('makes a row header a button when the caller gives it a view, and keeps a blocked one focusable with its reason', async () => {
    const onHeaderClick = vi.fn();
    const reason = "Head 1 can't go on H2: North uses R";
    renderGrid({
      headerView: (header: string) => ({
        ariaLabel: `Head 1 on ${header}`,
        pressed: header === 'H1',
        reason: header === 'H2' ? reason : null,
      }),
      onHeaderClick,
    });
    const free = screen.getByRole('button', { name: 'Head 1 on H1' });
    expect(free).toHaveTextContent('H1');
    expect(free).toHaveAttribute('aria-pressed', 'true');
    expect(free).not.toHaveAttribute('aria-disabled');
    await fireEvent.click(free);
    expect(onHeaderClick).toHaveBeenCalledExactlyOnceWith('H1');

    const blocked = screen.getByRole('button', { name: 'Head 1 on H2' });
    expect(blocked).toHaveAttribute('aria-pressed', 'false');
    expect(blocked).toHaveAttribute('aria-disabled', 'true');
    expect(blocked).toBeEnabled();
    expect(blocked).toHaveAccessibleDescription(reason);
    // A tooltip beside its header, not a line under the grid.
    expect(screen.getByRole('tooltip', { hidden: true })).toHaveTextContent(reason);
    expect(blocked.nextElementSibling).toHaveTextContent(reason);
    await fireEvent.click(blocked);
    expect(onHeaderClick).toHaveBeenCalledTimes(1);
  });

  it('keeps a row header as plain text without a header view, or when its view is null', () => {
    renderGrid({ headerView: (header: string) => (header === 'H1' ? { ariaLabel: 'Head 1 on H1', pressed: false } : null) });
    expect(screen.getByText('H2').tagName).toBe('SPAN');
    expect(screen.getAllByRole('button')).toHaveLength(4);
  });
});
