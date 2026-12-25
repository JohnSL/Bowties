/**
 * Integration tests for BoardWriteDialog (Spec 023): the real store and
 * orchestrator, with only the IPC boundary mocked.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import BoardWriteDialog from './BoardWriteDialog.svelte';
import { boardWriteOrchestrator, BoardWriteOrchestrator } from '$lib/orchestration/boardWriteOrchestrator';
import { boardWriteStore } from '$lib/stores/boardWrite.svelte';
import { nodeInfoStore } from '$lib/stores/nodeInfo';
import type {
  BoardDto,
  BoardWriteProgress,
  CompareResult,
  FieldDifferenceDto,
  WriteResult,
} from '$lib/api/boardWrite';

const { invokeMock, listenMock } = vi.hoisted(() => ({ invokeMock: vi.fn(), listenMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

const BOARDS: BoardDto[] = [
  { nodeKey: '050101010101', status: 'compared', differences: [], notComparableCount: 0 },
  { nodeKey: '050101010102', status: 'skipped', reason: 'The board is offline.' },
  { nodeKey: '050101010103', status: 'notRead', reason: 'The identity could not be read.' },
];

/** Answers each comparison only when the test says so. */
let answers: Array<(result: CompareResult) => void>;
/** Answers each overwrite only when the test says so. */
let writeAnswers: Array<(result: WriteResult) => void>;
/** The backend's `board-write-progress` emitter. */
let emit: (event: { payload: BoardWriteProgress }) => void;

function compareCalls() {
  return invokeMock.mock.calls.filter(([command]) => command === 'compare_layout_to_boards');
}

function writeCalls() {
  return invokeMock.mock.calls.filter(([command]) => command === 'write_layout_to_boards');
}

beforeEach(() => {
  answers = [];
  writeAnswers = [];
  invokeMock.mockReset();
  invokeMock.mockImplementation((command: string) => {
    if (command === 'compare_layout_to_boards') {
      return new Promise<CompareResult>((resolve) => answers.push(resolve));
    }
    if (command === 'write_layout_to_boards') {
      return new Promise<WriteResult>((resolve) => writeAnswers.push(resolve));
    }
    return Promise.resolve();
  });
  listenMock.mockReset();
  listenMock.mockImplementation(async (_event: string, cb: typeof emit) => {
    emit = cb;
    return () => {};
  });
  boardWriteStore.resetForNewLayout();
  nodeInfoStore.set(
    new Map([['050101010101', { snip_data: { user_name: 'East Panel' } } as never]]),
  );
});

async function openDialog() {
  render(BoardWriteDialog, { props: { layoutName: 'Club Layout' } });
  void boardWriteOrchestrator.start();
  await waitFor(() => expect(compareCalls()).toHaveLength(1));
  await tick();
}

type ProgressEvent = BoardWriteProgress extends infer E
  ? E extends BoardWriteProgress
    ? Omit<E, 'runId' | 'stage'>
    : never
  : never;

async function progress(event: ProgressEvent) {
  const runId = compareCalls().at(-1)![1].runId;
  emit({ payload: { runId, stage: 'reading', ...event } as BoardWriteProgress });
  await tick();
}

async function answer(result: CompareResult) {
  answers[answers.length - 1](result);
  await waitFor(() => expect(screen.queryByText(/(checking|reading) boards/i)).not.toBeInTheDocument());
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
    expect(within(rows[0]).getByText('Matches')).toBeInTheDocument();
    expect(rows[1]).toHaveTextContent('Skipped');
    expect(rows[1]).toHaveTextContent('The board is offline.');
    expect(rows[2]).toHaveTextContent('Not read');
    expect(rows[2]).toHaveTextContent('The identity could not be read.');

    await fireEvent.click(footerClose());
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('lists every board being read with its own progress, until the results replace the list', async () => {
    const EAST = '050101010101';
    const WEST = '050101010102';
    await openDialog();
    expect(screen.getByRole('status')).toHaveTextContent('Checking boards…');
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();

    await progress({ kind: 'started', nodeKeys: [EAST, WEST] });

    expect(screen.getByRole('status')).toHaveTextContent('Reading boards…');
    const bars = () => screen.getAllByRole('progressbar');
    const rows = () => bars().map((bar) => bar.parentElement!.textContent!.replace(/\s+/g, ' ').trim());
    expect(bars()).toHaveLength(2);
    const west = bars()[1].getAttribute('aria-label')!;
    expect(rows()).toEqual(['East Panel Waiting', `${west} Waiting`]);
    // Only the text line is announced; the bars tick silently.
    expect(bars()[0].closest('[aria-live], [role="status"], [role="alert"]')).toBeNull();

    await progress({ kind: 'advanced', nodeKey: EAST, done: 5, total: 20 });
    expect(rows()).toEqual(['East Panel 25%', `${west} Waiting`]);
    expect(screen.getByRole('progressbar', { name: 'East Panel' })).toHaveAttribute('aria-valuenow', '25');

    await progress({ kind: 'finished', nodeKey: EAST, succeeded: false });
    await progress({ kind: 'advanced', nodeKey: WEST, done: 1, total: 2 });
    expect(rows()).toEqual(['East Panel Failed', `${west} 50%`]);

    await progress({ kind: 'finished', nodeKey: WEST, succeeded: true });
    expect(rows()).toEqual(['East Panel Failed', `${west} ✓`]);

    await fireEvent.click(button('Cancel'));
    expect(button('Cancelling…')).toBeDisabled();
    expect(bars()).toHaveLength(2);

    await answer({ kind: 'complete', boards: BOARDS });
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
    expect(screen.getAllByRole('listitem')).toHaveLength(3);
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
    await waitFor(() => expect(compareCalls()).toHaveLength(2));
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
      writeLayoutToBoards: vi.fn(),
      cancelConfigReading: vi.fn(),
      listenBoardWriteProgress: vi.fn(),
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

describe('BoardWriteDialog differences', () => {
  const EAST = '050101010101';
  const differences: FieldDifferenceDto[] = [
    {
      path: ['Port I/O', 'Line 1', 'Description'], space: 253, offset: '0x00000010',
      elementType: 'string', boardValue: 'Yard  lamp ', layoutValue: '',
    },
    {
      path: ['Port I/O', 'Line 1', 'Delay'], space: 253, offset: '0x00000050',
      elementType: 'float', boardValue: '1.001', layoutValue: '1.004',
    },
  ];
  const compared = (nodeKey: string, diffs: FieldDifferenceDto[], notComparableCount = 0): BoardDto => ({
    nodeKey, status: 'compared', differences: diffs, notComparableCount,
  });

  async function show(boards: BoardDto[]) {
    await openDialog();
    await progress({ kind: 'started', nodeKeys: [EAST] });
    await answer({ kind: 'complete', boards });
    await waitFor(() => expect(screen.queryByRole('progressbar')).not.toBeInTheDocument());
  }

  it('expands a board to exactly its changed fields with both values', async () => {
    await show([compared(EAST, differences)]);

    const row = screen.getByRole('listitem');
    expect(row).toHaveTextContent('2 differences');
    const details = row.querySelector('details')!;
    expect(details.open).toBe(false);
    expect(within(row).getByRole('table', { hidden: true })).not.toBeVisible();

    await fireEvent.click(row.querySelector('summary')!);
    expect(details.open).toBe(true);
    const table = within(row).getByRole('table');
    expect(table).toBeVisible();
    expect(within(table).getAllByRole('columnheader').map((c) => c.textContent)).toEqual([
      'Field', 'On the board', 'In the layout',
    ]);
    const cells = within(table)
      .getAllByRole('row')
      .slice(1)
      .map((r) => within(r).getAllByRole('cell').map((c) => c.textContent));
    expect(cells).toEqual([
      ['Port I/O › Line 1 › Description', 'Yard  lamp ', '(empty)'],
      ['Port I/O › Line 1 › Delay', '1.001', '1.004'],
    ]);
    expect(screen.queryByText(/every compared board matches/i)).not.toBeInTheDocument();
  });

  it('counts one difference in the singular, and only boards with differences expand', async () => {
    await show([compared(EAST, [differences[0]]), compared('050101010102', [])]);
    const [changed, same] = screen.getAllByRole('listitem');
    expect(within(changed).getByText('1 difference')).toBeInTheDocument();
    expect(changed.querySelector('details')).not.toBeNull();
    expect(within(same).getByText('Matches')).toBeInTheDocument();
    expect(same.querySelector('details')).toBeNull();
  });

  it.each([
    [1, 0, '1 field could not be compared'],
    [3, 2, '3 fields could not be compared'],
  ])('notes %i field(s) that could not be compared, with %i differences', async (count, diffs, line) => {
    await show([compared(EAST, differences.slice(0, diffs), count)]);
    expect(within(screen.getByRole('listitem')).getByText(line)).toBeInTheDocument();
  });

  it('says every compared board matches when none differs, even if others were skipped', async () => {
    await show([compared(EAST, []), { nodeKey: '050101010102', status: 'skipped', reason: 'Offline.' }]);
    expect(screen.getByText('Every compared board matches the layout.')).toBeInTheDocument();
    expect(screen.queryByText('No board could be compared.')).not.toBeInTheDocument();
  });

  it('does not claim a match when some fields could not be compared', async () => {
    await show([compared(EAST, [], 2), compared('050101010102', [])]);
    expect(screen.queryByText(/every compared board matches/i)).not.toBeInTheDocument();
    expect(
      screen.getByText('No differences were found, but some fields could not be compared.'),
    ).toBeInTheDocument();
    const [partly, same] = screen.getAllByRole('listitem');
    expect(within(partly).getByText('No differences')).toBeInTheDocument();
    expect(within(same).getByText('Matches')).toBeInTheDocument();
  });

  it('says so when no board could be compared', async () => {
    await show([{ nodeKey: EAST, status: 'notRead', reason: 'No answer.' }]);
    expect(screen.getByText('No board could be compared.')).toBeInTheDocument();
    expect(screen.queryByText(/every compared board matches/i)).not.toBeInTheDocument();
  });

  it('is wide enough for the table', async () => {
    await show([compared(EAST, differences)]);
    expect(screen.getByRole('dialog').style.width).toBe('720px');
  });
});

describe('BoardWriteDialog overwrite', () => {
  const EAST = '050101010101';
  const WEST = '050101010102';
  const WARNING = 'Overwriting changes only the listed fields. Their current values on the boards will be lost.';
  const difference: FieldDifferenceDto = {
    path: ['Port I/O', 'Delay'], space: 253, offset: '0x00000050',
    elementType: 'int', boardValue: '1', layoutValue: '2',
  };
  const compared = (nodeKey: string, count = 1): BoardDto => ({
    nodeKey, status: 'compared', differences: Array(count).fill(difference), notComparableCount: 0,
  });

  async function show(boards: BoardDto[]) {
    await openDialog();
    await answer({ kind: 'complete', boards });
  }

  async function overwrite() {
    await fireEvent.click(button(/^Overwrite/));
    await waitFor(() => expect(writeCalls()).toHaveLength(1));
    await tick();
  }

  async function written(result: WriteResult) {
    writeAnswers[0](result);
    await waitFor(() => expect(screen.queryByText('Writing to boards…')).not.toBeInTheDocument());
  }

  it.each([
    ['1 board', [compared(EAST), compared(WEST, 0)]],
    ['3 boards', [compared(EAST), compared(WEST, 2), compared('050101010103'), compared('050101010104', 0)]],
  ])('warns and offers to overwrite %s, writing nothing until asked', async (count, boards) => {
    await show(boards);
    expect(screen.getByText(WARNING)).toBeInTheDocument();
    expect(button(`Overwrite ${count}`)).toHaveClass('fluent-btn--primary');
    expect(button('Compare again')).toHaveClass('fluent-btn--secondary');
    expect(writeCalls()).toHaveLength(0);
  });

  it('offers no overwrite when no board differs', async () => {
    await show([compared(EAST, 0)]);
    expect(screen.queryByText(WARNING)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /overwrite/i })).not.toBeInTheDocument();
    expect(button('Compare again')).toHaveClass('fluent-btn--primary');
  });

  it('shows the writing progress and cannot be dismissed while writing', async () => {
    await show([compared(EAST)]);
    await overwrite();

    expect(screen.getByRole('status')).toHaveTextContent('Writing to boards…');
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
    const runId = writeCalls()[0][1].runId;
    emit({ payload: { runId, stage: 'writing', kind: 'started', nodeKeys: [EAST] } });
    emit({ payload: { runId, stage: 'writing', kind: 'advanced', nodeKey: EAST, done: 1, total: 4 } });
    await tick();
    expect(screen.getByRole('progressbar', { name: 'East Panel' })).toHaveAttribute('aria-valuenow', '25');

    expect(screen.queryByRole('button', { name: /cancel/i })).not.toBeInTheDocument();
    // The footer Close is the only one: the header × is gone.
    expect(button('Close')).toBeDisabled();
    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });

  it('shows what was written to each board, then compares again', async () => {
    const boards = [EAST, WEST, '050101010103', '050101010104'];
    await show(boards.map((key) => compared(key)));
    await overwrite();
    await written({
      kind: 'finished',
      boards: [
        { nodeKey: EAST, total: 5, written: 5, failures: [] },
        { nodeKey: WEST, total: 6, written: 3, failures: [{ path: ['Port I/O', 'Delay'], message: 'Read-only.' }] },
        { nodeKey: boards[2], total: 1, written: 1, failures: [], updateCompleteError: 'No answer.' },
        { nodeKey: boards[3], total: 2, written: 0, failures: [] },
      ],
    });

    expect(screen.getByRole('dialog')).toHaveTextContent('Layout: Club Layout');
    expect(
      screen.getByText('Boards may be restarting. Wait a moment before comparing again.'),
    ).toBeInTheDocument();
    const rows = screen.getAllByRole('listitem');
    expect(rows).toHaveLength(4);
    expect(within(rows[0]).getByText('East Panel')).toBeInTheDocument();
    expect(within(rows[0]).getByText('All 5 written')).toBeInTheDocument();
    expect(within(rows[1]).getByText('3 written, 1 failed, 2 not attempted')).toBeInTheDocument();
    expect(within(rows[2]).getByText('1 written')).toBeInTheDocument();
    expect(rows[2]).toHaveTextContent('The board was not told that its update is complete: No answer.');
    expect(within(rows[3]).getByText('2 not attempted')).toBeInTheDocument();

    expect(rows[0].querySelector('details')).toBeNull();
    await fireEvent.click(rows[1].querySelector('summary')!);
    const table = within(rows[1]).getByRole('table');
    expect(within(table).getAllByRole('columnheader').map((c) => c.textContent)).toEqual(['Field', 'Problem']);
    expect(within(table).getAllByRole('cell').map((c) => c.textContent)).toEqual([
      'Port I/O › Delay', 'Read-only.',
    ]);

    expect(footerClose()).toHaveClass('fluent-btn--secondary');
    expect(screen.queryByRole('button', { name: /overwrite/i })).not.toBeInTheDocument();
    expect(button('Compare again')).toHaveClass('fluent-btn--primary');
    await fireEvent.click(button('Compare again'));
    await waitFor(() => expect(compareCalls()).toHaveLength(2));
    expect(screen.getByText('Checking boards…')).toBeInTheDocument();
  });

  it('shows a failed write as an alert', async () => {
    await show([compared(EAST)]);
    await overwrite();
    await written({ kind: 'failed', message: 'A different layout is open.' });
    expect(screen.getByRole('alert')).toHaveTextContent('A different layout is open.');
    expect(button('Compare again')).toBeInTheDocument();
  });
});
