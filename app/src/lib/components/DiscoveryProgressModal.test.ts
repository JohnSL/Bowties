/** The per-node list of the first-connect dialog. */
import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import DiscoveryProgressModal from './DiscoveryProgressModal.svelte';
import type { NodeReadState } from '$lib/api/types';

const NODES: NodeReadState[] = [
  { nodeId: '01', name: 'East Panel', percentage: 0, status: 'waiting' },
  { nodeId: '02', name: 'West Panel', percentage: 40, status: 'reading' },
  { nodeId: '03', name: 'Yard', percentage: 100, status: 'complete' },
  { nodeId: '04', name: 'Depot', percentage: 10, status: 'failed' },
  { nodeId: '05', name: 'Booster', percentage: 0, status: 'no-cdi' },
];

/** Each row's text, with whitespace collapsed. */
function expectRows() {
  for (const [name, state] of [
    ['East Panel', 'Waiting'],
    ['West Panel', '40%'],
    ['Yard', '✓'],
    ['Depot', 'Failed'],
    ['Booster', 'No CDI'],
  ]) {
    const row = screen.getByText(name).parentElement!;
    expect(row.textContent!.replace(/\s+/g, ' ').trim()).toBe(`${name} ${state}`);
  }
}

describe('DiscoveryProgressModal node list', () => {
  it('lists each node with its state while reading', () => {
    render(DiscoveryProgressModal, { props: { visible: true, phase: 'reading', nodeReadStates: NODES } });
    expectRows();
    expect(screen.getByText('East Panel')).toHaveAttribute('title', '01');
  });

  it('keeps the list while building the event catalog', () => {
    render(DiscoveryProgressModal, {
      props: { visible: true, phase: 'building-catalog', nodeReadStates: NODES },
    });
    expectRows();
    expect(screen.getByText('Identifying event roles and building catalog…')).toBeInTheDocument();
  });
});
