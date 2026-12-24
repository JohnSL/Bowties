/**
 * Integration tests for BoardWriteDialog (Spec 023 / S1): the real store and
 * orchestrator, with only the IPC boundary mocked.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import BoardWriteDialog from './BoardWriteDialog.svelte';
import { boardWriteOrchestrator, BoardWriteOrchestrator } from '$lib/orchestration/boardWriteOrchestrator';
import { boardWriteStore } from '$lib/stores/boardWrite.svelte';
import { nodeInfoStore } from '$lib/stores/nodeInfo';
import type { BoardDto, CompareResult } from '$lib/api/boardWrite';

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

const BOARDS: BoardDto[] = [
  { nodeKey: '050101010101', status: 'ready' },
  { nodeKey: '050101010102', status: 'skipped', reason: 'The board is offline.' },
  { nodeKey: '050101010103', status: 'notRead', reason: 'The identity could not be read.' },
];

/** Answers each comparison only when the test says so. */
let answers: Array<(result: CompareResult) => void>;

function compareCalls() {
  return invokeMock.mock.calls.filter(([command]) => command === 'compare_layout_to_boards');
}

beforeEach(() => {
  answers = [];
  invokeMock.mockReset();
  invokeMock.mockImplementation((command: string) =>
    command === 'compare_layout_to_boards'
      ? new Promise<CompareResult>((resolve) => answers.push(resolve))
      : Promise.resolve(),
  );
  boardWriteStore.resetForNewLayout();
  nodeInfoStore.set(
    new Map([['050101010101', { snip_data: { user_name: 'East Panel' } } as never]]),
  );
});

async function openDialog() {
  render(BoardWriteDialog, { props: { layoutName: 'Club Layout' } });
  void boardWriteOrchestrator.start();
  await tick();
}

async function answer(result: CompareResult) {
  answers[answers.length - 1](result);
  await waitFor(() => expect(screen.queryByText(/checking boards/i)).not.toBeInTheDocument());
}

const button = (name: RegExp | string) => screen.getByRole('button', { name });
/** The footer Close button, not the header's ×. */
const footerClose = () => screen.getByText('Close', { selector: 'button' });

describe('BoardWriteDialog', () => {
  it('renders nothing while the store is closed', () => {
    render(BoardWriteDialog, { props: { layoutName: 'Club Layout' } });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('shows progress, then every board by name with its status and reason, until Close', async () => {
    await openDialog();
    expect(screen.getByRole('dialog')).toHaveTextContent('Write Layout to Boards');
    expect(screen.getByText('Checking boards…')).toBeInTheDocument();
    expect(button('Cancel')).toBeEnabled();

    await answer({ kind: 'complete', boards: BOARDS });

    expect(screen.getByRole('dialog')).toHaveTextContent('Club Layout');
    const rows = screen.getAllByRole('listitem');
    expect(rows).toHaveLength(3);
    expect(within(rows[0]).getByText('East Panel')).toBeInTheDocument();
    expect(within(rows[0]).getByText('Ready')).toBeInTheDocument();
    expect(rows[1]).toHaveTextContent('Skipped');
    expect(rows[1]).toHaveTextContent('The board is offline.');
    expect(rows[2]).toHaveTextContent('Not read');
    expect(rows[2]).toHaveTextContent('The identity could not be read.');

    await fireEvent.click(footerClose());
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('says so when the layout has no boards', async () => {
    await openDialog();
    await answer({ kind: 'complete', boards: [] });
    expect(screen.getByText('This layout has no boards.')).toBeInTheDocument();
  });

  it('closes on Esc once the results are shown', async () => {
    await openDialog();
    await answer({ kind: 'complete', boards: BOARDS });
    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('compares again from the results', async () => {
    await openDialog();
    await answer({ kind: 'complete', boards: BOARDS });
    await fireEvent.click(button('Compare again'));
    expect(screen.getByText('Checking boards…')).toBeInTheDocument();
    expect(compareCalls()).toHaveLength(2);
    expect(button('Cancel')).toBeEnabled();
  });

  it.each([
    ['the Cancel button', () => fireEvent.click(button('Cancel'))],
    ['Esc', () => fireEvent.keyDown(window, { key: 'Escape' })],
    ['the header close button', () => fireEvent.click(button('Close'))],
  ])('cancels the run from %s and stays open until it ends', async (_name, act) => {
    await openDialog();
    const runId = compareCalls()[0][1].runId;

    await act();

    expect(invokeMock).toHaveBeenCalledWith('cancel_config_reading', { readId: runId });
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(button(/cancel/i)).toBeDisabled();
    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(invokeMock.mock.calls.filter(([c]) => c === 'cancel_config_reading')).toHaveLength(1);

    await answer({ kind: 'cancelled' });
    expect(screen.getByRole('alert')).toHaveTextContent('The comparison was cancelled.');

    await fireEvent.click(button('Compare again'));
    expect(button('Cancel')).toBeEnabled();
  });

  it('shows a failure as an alert, with Close and Compare again', async () => {
    await openDialog();
    await answer({ kind: 'failed', message: 'The connection was lost.' });
    expect(screen.getByRole('alert')).toHaveTextContent('The connection was lost.');
    expect(button('Compare again')).toBeInTheDocument();
    await fireEvent.click(footerClose());
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('shows only the message and Close when the command is blocked', async () => {
    render(BoardWriteDialog, { props: { layoutName: 'Club Layout' } });
    await new BoardWriteOrchestrator({
      compareLayoutToBoards: vi.fn(),
      cancelConfigReading: vi.fn(),
      hasUnsavedChanges: () => true,
      newRunId: () => 'unused',
    }).start();
    await tick();

    expect(screen.getByRole('dialog')).toHaveTextContent('Save or discard the unsaved changes');
    expect(screen.queryByRole('button', { name: 'Compare again' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Cancel' })).not.toBeInTheDocument();
    await fireEvent.click(footerClose());
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });
});
