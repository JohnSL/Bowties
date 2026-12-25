import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import NodeProgressList from './NodeProgressList.svelte';
import type { NodeReadState } from '$lib/api/types';

const NODES: NodeReadState[] = [
  { nodeId: '01', name: 'East Panel', percentage: 0, status: 'waiting' },
  { nodeId: '02', name: 'West Panel', percentage: 40, status: 'reading' },
  { nodeId: '03', name: 'Yard', percentage: 70, status: 'complete' },
  { nodeId: '04', name: 'Depot', percentage: 10, status: 'failed' },
  { nodeId: '05', name: 'Booster', percentage: 0, status: 'no-cdi' },
];

describe('NodeProgressList', () => {
  it('shows each node with its state and a named progress bar', () => {
    render(NodeProgressList, { props: { nodes: NODES } });

    for (const [name, state, now] of [
      ['East Panel', 'Waiting', '0'],
      ['West Panel', '40%', '40'],
      ['Yard', '✓', '100'],
      ['Depot', 'Failed', '0'],
      ['Booster', 'No CDI', '0'],
    ]) {
      const bar = screen.getByRole('progressbar', { name });
      expect(bar).toHaveAttribute('aria-valuemin', '0');
      expect(bar).toHaveAttribute('aria-valuemax', '100');
      expect(bar).toHaveAttribute('aria-valuenow', now);
      expect((bar.firstElementChild as HTMLElement).style.width).toBe(`${now}%`);
      expect(bar.parentElement!.textContent!.replace(/\s+/g, ' ').trim()).toBe(`${name} ${state}`);
    }
  });
});
