import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import type { ListedBlock, SignalPreview } from '$lib/api/signaling';
import type { BlockOccupancyMap } from './occupancy';
import type { SignalDrawing } from './signalDrawing';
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
    expect(container.querySelector('.signal-warning[tabindex], .signal-warning [tabindex]')).toBeNull();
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

describe('TrackDiagram summary mode with signal drawings', () => {
  const against = {
    ...signal, signalId: 's2', name: 'Mill West', run: 'againstList', governs: 'westward', entranceBlockId: 'b',
  } as SignalPreview;
  const both: TrackInput = { ...input, movements: 'bothDirections', signals: [signal, against] };
  const signals = new Map<string, SignalDrawing>([
    ['s1', { kind: 'current', signalType: 'colorLight', label: 'Clear', lit: ['clear'], note: null, spoken: 'Clear selected' }],
    ['s2', { kind: 'unknown', signalType: 'positionLight', label: 'Unknown', note: 'No reading yet', spoken: 'Unknown. No reading yet' }],
  ]);
  const lit = (el: Element) => [...el.querySelectorAll('circle[data-lamp]')]
    .filter((c) => c.getAttribute('fill') !== '#39414a')
    .map((c) => c.getAttribute('data-lamp'));
  const turn = (el: Element) => /rotate\((-?\d+)\)/.exec(el.querySelector('.signal-head')!.getAttribute('transform')!)![1];

  it('draws each signal as its type of head with the lamps for its aspect, named beside it', () => {
    const { container } = render(TrackDiagram, { input: both, signals });

    const clear = screen.getByRole('img', { name: 'Cedar East: Clear selected' });
    expect(lit(clear)).toEqual(['clear']);
    expect([...clear.querySelectorAll('text')].map((t) => t.textContent)).toEqual(['Cedar East', 'Clear']);
    expect(clear.querySelector('.no-aspect')).toBeNull();

    const unknown = screen.getByRole('img', { name: 'Mill West: Unknown. No reading yet' });
    expect(unknown.querySelectorAll('circle[data-lamp]').length).toBeGreaterThan(0);
    expect(lit(unknown)).toEqual([]);
    expect([...unknown.querySelectorAll('text')].map((t) => t.textContent)).toEqual(['Mill West', 'Unknown']);
    expect(unknown.querySelector('.signal-head.no-aspect')).not.toBeNull();

    expect(screen.getByRole('group', {
      name: 'Track and signals for eastward travel; aspects shown are those selected by the Signal LCC',
    })).toBeTruthy();
    expect(container.querySelector('[role="button"]')).toBeNull();
    expect(clear.getAttribute('tabindex')).toBeNull();
    expect(unknown.getAttribute('tabindex')).toBe('0');
  });

  it('lights nothing for an aspect whose appearance is not current', () => {
    render(TrackDiagram, {
      input,
      signals: new Map<string, SignalDrawing>([['s1', {
        kind: 'notCurrent', signalType: 'colorLight', label: 'Stop',
        note: 'Lamps not shown: changes not yet written', spoken: 'Stop selected. Lamps not shown: changes not yet written',
      }]]),
    });
    const head = screen.getByRole('img', { name: /^Cedar East: Stop selected/ });
    expect(lit(head)).toEqual([]);
    expect(head.querySelector('.signal-head.no-aspect')).not.toBeNull();
  });

  it('turns the top of each head toward the head end of its mast, mirrored for a westward list', () => {
    const turns = (direction: 'eastward' | 'westward') => {
      const { unmount } = render(TrackDiagram, { input: { ...both, direction }, signals });
      const result = [turn(screen.getByRole('img', { name: /^Cedar East/ })), turn(screen.getByRole('img', { name: /^Mill West/ }))];
      unmount();
      return result;
    };
    expect(turns('eastward')).toEqual(['90', '-90']);
    expect(turns('westward')).toEqual(['-90', '90']);
  });

  it('keeps the warning mark outside the signal image, under its own name', () => {
    const { container } = render(TrackDiagram, { input: { ...input, warnedSignalIds: ['s1'] }, signals });
    expect(container.querySelector('[role="img"] .signal-warning')).toBeNull();
    expect(container.querySelector('.signal-warning title')?.textContent).toBe('Cedar East has a warning');
  });

  it('leaves the editor drawings with plain signals', () => {
    for (const mode of ['blocks', 'signals'] as const) {
      const { container, unmount } = render(TrackDiagram, { input: { ...input, mode }, signals });
      expect(container.querySelector('.signal-head')).toBeNull();
      expect(screen.queryByRole('img')).toBeNull();
      unmount();
    }
  });
});

describe('TrackDiagram summary mode signal explanations', () => {
  const note = 'Board offline';
  const signals = new Map<string, SignalDrawing>([
    ['s1', { kind: 'unknown', signalType: 'colorLight', label: 'Unknown', note, spoken: `Unknown. ${note}` }],
  ]);
  const tooltip = () => document.querySelector('.diagram-tooltip');

  afterEach(() => vi.useRealTimers());

  it('shows the reason in one unclipped tooltip on hover and focus, and dismisses it', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'requestAnimationFrame', 'cancelAnimationFrame'] });
    const { container } = render(TrackDiagram, { input, signals });
    const mark = screen.getByRole('img', { name: `Cedar East: Unknown. ${note}` });
    const settle = () => vi.advanceTimersByTimeAsync(200);
    expect(tooltip()).toBeNull();
    expect(mark.querySelector('title')).toBeNull();

    await fireEvent.pointerEnter(mark);
    expect(tooltip()?.textContent).toBe(note);
    expect(tooltip()?.getAttribute('aria-hidden')).toBe('true');
    expect(container.querySelector('.track-diagram-wrap .diagram-tooltip')).toBeNull();

    // the pointer can move from the mark onto the tooltip
    await fireEvent.pointerLeave(mark);
    await fireEvent.pointerEnter(tooltip()!);
    await settle();
    expect(tooltip()).not.toBeNull();
    await fireEvent.pointerLeave(tooltip()!);
    await settle();
    expect(tooltip()).toBeNull();

    await fireEvent.focus(mark);
    expect(tooltip()?.textContent).toBe(note);
    await fireEvent.blur(mark);
    expect(tooltip()).toBeNull();

    await fireEvent.focus(mark);
    await fireEvent.keyDown(document, { key: 'Escape' });
    expect(tooltip()).toBeNull();

    await fireEvent.focus(mark);
    await settle();
    await fireEvent.scroll(container.querySelector('.track-diagram-wrap')!);
    expect(tooltip()).toBeNull();
  });
});

describe('TrackDiagram block dot explanations', () => {
  const offline = new Map([['a', { kind: 'unavailable', reason: 'boardOffline' }]]) as BlockOccupancyMap;

  it('explains a block without occupancy through the same tooltip and focus rule', async () => {
    const { container } = render(TrackDiagram, { input, occupancy: offline });
    const known = screen.getByRole('img', { name: 'Cedar Hill: Board offline' });
    const unread = screen.getByRole('img', { name: 'Mill curve: Unknown. No reading yet' });

    for (const [dot, reason] of [[known, 'Board offline'], [unread, 'No reading yet']] as const) {
      expect(dot.getAttribute('tabindex')).toBe('0');
      expect(dot.querySelector('title')).toBeNull();
      await fireEvent.focus(dot);
      expect(document.querySelector('.diagram-tooltip')?.textContent).toBe(reason);
      await fireEvent.blur(dot);
      await fireEvent.pointerEnter(dot);
      expect(document.querySelector('.diagram-tooltip')?.textContent).toBe(reason);
      await fireEvent.blur(dot);
    }
    expect(container.querySelector('[role="button"]')).toBeNull();
  });

  it('leaves the editor dots with their hover titles and no tab stop', () => {
    const { container } = render(TrackDiagram, { input: { ...input, mode: 'signals' }, occupancy: offline });
    const dots = [...container.querySelectorAll('circle.occupancy')];
    expect(dots.map((dot) => dot.querySelector('title')?.textContent)).toEqual(['Cedar Hill: Board offline', 'Mill curve: Unknown']);
    expect(dots.some((dot) => dot.hasAttribute('tabindex'))).toBe(false);
  });
});
