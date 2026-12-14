/**
 * T036: Vitest component tests for NodeEntry.svelte
 *
 * Verifies unsaved-changes badge behavior (FR-012a):
 * - When hasPendingEdits is true, a pending edits badge/indicator is visible
 * - When hasPendingEdits is false (default), no badge is shown
 */

import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import NodeEntry from './NodeEntry.svelte';

describe('NodeEntry.svelte – pending edits badge (T036)', () => {
  const baseProps = {
    nodeId: '05.01.01.01.03.00',
    nodeName: 'Test Node',
    nodeParts: { name: 'Test Node', model: 'Node-8', manufacturer: 'ACME', isUserNamed: true },
  };

  it('shows no pending edits badge by default', () => {
    render(NodeEntry, { props: baseProps });
    expect(screen.queryByTitle(/unsaved changes/i)).not.toBeInTheDocument();
  });

  it('shows pending edits indicator when hasPendingEdits is true', () => {
    render(NodeEntry, { props: { ...baseProps, hasPendingEdits: true } });
    expect(screen.getByTitle(/unsaved changes/i)).toBeInTheDocument();
  });

  it('does not show pending edits indicator when hasPendingEdits is false', () => {
    render(NodeEntry, { props: { ...baseProps, hasPendingEdits: false } });
    expect(screen.queryByTitle(/unsaved changes/i)).not.toBeInTheDocument();
  });

  it('shows pending edits badge alongside the node name', async () => {
    render(NodeEntry, { props: { ...baseProps, hasPendingEdits: true } });
    expect(screen.getByText('Test Node')).toBeInTheDocument();
    expect(screen.getByTitle(/unsaved changes/i)).toBeInTheDocument();
  });
});

describe('NodeEntry.svelte – emitted intent (spec 022 S1)', () => {
  const props = {
    nodeId: '05.01.01.01.03.00',
    nodeName: 'Test Node',
    nodeParts: { name: 'Test Node', model: 'Node-8', manufacturer: 'ACME', isUserNamed: true },
  };

  function setup(extra: Record<string, unknown> = {}) {
    const events: Record<string, any[]> = { select: [], toggle: [], collapse: [], expand: [], setExpanded: [], readConfig: [] };
    const listeners = Object.fromEntries(
      Object.keys(events).map((name) => [name, (e: CustomEvent) => events[name].push(e.detail)]),
    );
    render(NodeEntry, { props: { ...props, ...extra }, events: listeners } as any);
    return { events, row: screen.getByRole('treeitem') };
  }

  it('row click emits select and not toggle', async () => {
    const { events, row } = setup();
    await fireEvent.click(row, { detail: 1 });
    expect(events.select).toEqual([{ nodeId: props.nodeId }]);
    expect(events.toggle).toEqual([]);
  });

  it('chevron click emits toggle only, never select', async () => {
    const { events } = setup({ isExpanded: true });
    await fireEvent.click(screen.getByRole('button', { name: /collapse/i }));
    expect(events.toggle).toEqual([{ nodeId: props.nodeId }]);
    expect(events.select).toEqual([]);
  });

  it('chevron is labelled Expand when collapsed', () => {
    setup({ isExpanded: false });
    const chevron = screen.getByRole('button', { name: /expand/i });
    expect(chevron).toHaveAttribute('aria-expanded', 'false');
  });

  it('Enter selects the row', async () => {
    const { events, row } = setup();
    await fireEvent.keyDown(row, { key: 'Enter' });
    expect(events.select).toEqual([{ nodeId: props.nodeId }]);
  });

  it('ArrowLeft emits collapse and ArrowRight emits expand', async () => {
    const { events, row } = setup();
    await fireEvent.keyDown(row, { key: 'ArrowLeft' });
    await fireEvent.keyDown(row, { key: 'ArrowRight' });
    expect(events.collapse).toEqual([{ nodeId: props.nodeId }]);
    expect(events.expand).toEqual([{ nodeId: props.nodeId }]);
  });

  it('double-click on a collapsed row nets to expanded', async () => {
    const { events, row } = setup({ isExpanded: false });
    await fireEvent.click(row, { detail: 1 });
    await fireEvent.click(row, { detail: 2 });
    await fireEvent.dblClick(row);
    expect(events.setExpanded.at(-1)).toEqual({ nodeId: props.nodeId, expanded: true });
  });

  it('double-click on an expanded row nets to collapsed', async () => {
    const { events, row } = setup({ isExpanded: true });
    await fireEvent.click(row, { detail: 1 });
    await fireEvent.click(row, { detail: 2 });
    await fireEvent.dblClick(row);
    expect(events.setExpanded.at(-1)).toEqual({ nodeId: props.nodeId, expanded: false });
  });

  it('config-not-read badge click emits readConfig without selecting', async () => {
    const { events } = setup({ configNotRead: true });
    await fireEvent.click(screen.getByLabelText(/read configuration for/i));
    expect(events.select).toEqual([]);
    expect(events.readConfig).toEqual([{ nodeId: props.nodeId }]);
  });
});
