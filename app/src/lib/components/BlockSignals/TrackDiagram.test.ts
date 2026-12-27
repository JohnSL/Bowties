import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import type { ListedBlock, SignalPreview } from '$lib/api/signaling';
import type { BlockOccupancyMap } from './occupancy';
import TrackDiagram from './TrackDiagram.svelte';
import type { TrackInput } from './trackGeometry';

const blocks: ListedBlock[] = [
  { blockId: 'a', name: 'Cedar Hill', joinedToPrevious: false, turnouts: [{ turnoutId: 't1', name: 'Switch 1' }] },
  { blockId: 'b', name: 'Mill curve', joinedToPrevious: true, turnouts: [] },
] as ListedBlock[];

const signal = {
  signalId: 's1', name: 'Cedar East', governs: 'eastward', run: 'withList', entranceBlockId: 'a',
  protectedBlockIds: ['a'], turnoutIds: [], settings: { aspects: 3, approachLighting: 'alwaysLit' },
  overridden: false, next: { kind: 'nothingBeyond' }, rules: [], observation: 'unavailable',
} as SignalPreview;

const input: TrackInput = {
  mode: 'summary', blocks, direction: 'eastward', movements: 'oneDirection',
  signals: [signal], shapes: {}, endLabels: { start: 'Plant', end: null },
};

describe('TrackDiagram summary mode', () => {
  it('draws the line read-only: names and occupancy, nothing to click or focus', () => {
    const { container } = render(TrackDiagram, {
      input,
      occupancy: new Map([
        ['a', { role: 'block-occupancy', state: 'occupied' }],
        ['b', { role: 'block-occupancy', state: 'clear' }],
      ]) as BlockOccupancyMap,
    });

    expect(screen.getByLabelText('Track and signals for eastward travel')).toBeTruthy();
    expect(screen.getByText('Cedar East')).toBeTruthy();
    expect(screen.getByText('Plant')).toBeTruthy();
    expect(container.querySelector('[role="button"]')).toBeNull();
    expect(container.querySelector('[tabindex]')).toBeNull();
    expect(container.querySelector('circle.occupancy.occupied')).not.toBeNull();
    expect(container.querySelector('circle.occupancy.clear')).not.toBeNull();
  });
});

describe('TrackDiagram summary mode warning marker', () => {
  it('marks a warned signal with a named, non-interactive warning, and leaves the others alone', () => {
    const other = { ...signal, signalId: 's2', name: 'Mill West' } as SignalPreview;
    const { container } = render(TrackDiagram, {
      input: { ...input, signals: [signal, other], warnedSignalIds: ['s1'] },
    });
    const marks = container.querySelectorAll('.signal-warning');
    expect(marks).toHaveLength(1);
    expect(marks[0].querySelector('[data-testid="attention-mark"]')).not.toBeNull();
    expect(marks[0].querySelector('title')?.textContent).toBe('Cedar East has a warning');
    expect(container.querySelector('[role="button"]')).toBeNull();
    expect(container.querySelector('[tabindex]')).toBeNull();
  });
});

describe('TrackDiagram signals mode warning marker', () => {
  const signalsInput = (over: Partial<TrackInput>): TrackInput => ({ ...input, mode: 'signals', ...over });

  it('draws a warning marker and names the warning on a warned signal, apart from the to-resolve count', () => {
    const { container } = render(TrackDiagram, { input: signalsInput({ warnedSignalIds: ['s1'], issueCounts: { s1: 2 } }) });
    const pick = screen.getByRole('button', { name: 'Configure Cedar East; protects Cedar Hill; 2 to resolve, has a warning' });
    expect(pick.querySelector('.signal-warning')).not.toBeNull();
    expect(pick.querySelector('[data-testid="attention-mark"]')).not.toBeNull();
    expect(screen.getByText('2 to resolve')).toBeTruthy();
    expect(container.querySelectorAll('.signal-warning')).toHaveLength(1);
  });

  it('draws no marker on a signal without a warning', () => {
    const { container } = render(TrackDiagram, { input: signalsInput({}) });
    expect(screen.getByRole('button', { name: 'Configure Cedar East; protects Cedar Hill' })).toBeTruthy();
    expect(container.querySelector('.signal-warning')).toBeNull();
  });
});

describe('TrackDiagram turned-off boundary', () => {
  it('labels each ghost signal only "off", without predicting a signal name', () => {
    render(TrackDiagram, { input: { ...input, mode: 'blocks', movements: 'bothDirections', signals: [] } });

    const ghost = screen.getByRole('button', { name: /Signals between Cedar Hill and Mill curve are off/ });
    expect([...ghost.querySelectorAll('text')].map((text) => text.textContent)).toEqual(['off', 'off']);
  });
});
