<script lang="ts">
  /**
   * BoardWriteDialog — Write Layout to Boards (Spec 023).
   *
   * Renders `boardWriteStore.state` and emits intent to
   * `boardWriteOrchestrator`. Nothing here writes to a board.
   */
  import { boardWriteOrchestrator } from '$lib/orchestration/boardWriteOrchestrator';
  import { boardWriteStore } from '$lib/stores/boardWrite.svelte';
  import { resolveNodeName } from '$lib/layout';
  import { formatDifferenceValue } from '$lib/utils/formatters';
  import type { BoardDto } from '$lib/api/boardWrite';
  import Dialog from '../Dialog/Dialog.svelte';
  import DialogTitle from '../Dialog/DialogTitle.svelte';
  import DialogActions from '../Dialog/DialogActions.svelte';
  import Button from '../Dialog/Button.svelte';
  import NodeProgressList from '../NodeProgressList.svelte';

  interface Props {
    layoutName: string;
  }

  let { layoutName }: Props = $props();

  const view = $derived(boardWriteStore.state);

  function statusLabel(board: BoardDto): string {
    if (board.status === 'skipped') return 'Skipped';
    if (board.status === 'notRead') return 'Not read';
    const count = board.differences.length;
    if (count === 0) return board.notComparableCount === 0 ? 'Matches' : 'No differences';
    return count === 1 ? '1 difference' : `${count} differences`;
  }

  /** The line under the board name, if there is something to explain. */
  function note(board: BoardDto): string | null {
    if (board.status !== 'compared') return board.reason;
    const count = board.notComparableCount;
    if (count === 0) return null;
    return `${count} ${count === 1 ? 'field' : 'fields'} could not be compared`;
  }

  /** A statement about the layout as a whole, when one can be made. */
  function summary(boards: BoardDto[]): string | null {
    const compared = boards.filter((b) => b.status === 'compared');
    if (compared.length === 0) return 'No board could be compared.';
    if (compared.some((b) => b.differences.length > 0)) return null;
    return compared.some((b) => b.notComparableCount > 0)
      ? 'No differences were found, but some fields could not be compared.'
      : 'Every compared board matches the layout.';
  }

  /** The run whose Cancel was pressed; a new run is cancellable again. */
  let cancelledRunId = $state<string | null>(null);
  const cancelling = $derived(view.phase === 'comparing' && view.runId === cancelledRunId);

  function cancel() {
    if (view.phase !== 'comparing' || cancelling) return;
    cancelledRunId = view.runId;
    void boardWriteOrchestrator.cancel();
  }

  const reading = $derived(
    view.phase === 'comparing'
      ? view.boards.map((board) => ({
          nodeId: board.nodeKey,
          name: resolveNodeName(board.nodeKey),
          percentage: board.percentage,
          status: board.status,
        }))
      : [],
  );

  /** Esc and × mean Cancel while comparing, and Close otherwise. */
  function dismiss() {
    if (view.phase === 'comparing') cancel();
    else boardWriteOrchestrator.close();
  }
</script>

{#snippet actions()}
  <DialogActions>
    {#if view.phase === 'comparing'}
      <Button appearance="secondary" onclick={cancel} disabled={cancelling}>
        {cancelling ? 'Cancelling…' : 'Cancel'}
      </Button>
    {:else}
      <Button appearance="secondary" onclick={() => boardWriteOrchestrator.close()}>Close</Button>
      {#if view.phase !== 'blocked'}
        <Button appearance="primary" onclick={() => void boardWriteOrchestrator.compareAgain()}>
          Compare again
        </Button>
      {/if}
    {/if}
  </DialogActions>
{/snippet}

{#snippet boardRow(board: BoardDto)}
  <span class="bw-info">
    <span class="bw-name">{resolveNodeName(board.nodeKey)}</span>
    {#if note(board)}
      <span class="bw-reason">{note(board)}</span>
    {/if}
  </span>
  <span class="bw-status">{statusLabel(board)}</span>
{/snippet}

{#if boardWriteStore.isOpen}
  <Dialog open width={720} closable={!cancelling} onCancel={dismiss} {actions}>
    {#snippet title()}
      <DialogTitle glyph="info">Write Layout to Boards</DialogTitle>
    {/snippet}

    {#if view.phase === 'blocked'}
      <p class="bw-message">{view.message}</p>
    {:else if view.phase === 'comparing'}
      <p class="bw-message" role="status">
        {reading.length > 0 ? 'Reading boards…' : 'Checking boards…'}
      </p>
      {#if reading.length > 0}
        <NodeProgressList nodes={reading} />
      {/if}
    {:else if view.phase === 'failed'}
      <p class="bw-message bw-error" role="alert">{view.message}</p>
    {:else if view.phase === 'compared'}
      <p class="bw-message">Layout: <strong>{layoutName}</strong></p>
      {#if view.boards.length === 0}
        <p class="bw-message">This layout has no boards.</p>
      {:else}
        {@const overall = summary(view.boards)}
        {#if overall}
          <p class="bw-message">{overall}</p>
        {/if}
        <ul class="bw-list" aria-label="Boards">
          {#each view.boards as board (board.nodeKey)}
            <li class="bw-item">
              {#if board.status === 'compared' && board.differences.length > 0}
                <details>
                  <summary class="bw-row">{@render boardRow(board)}</summary>
                  <table class="bw-table">
                    <thead>
                      <tr>
                        <th scope="col">Field</th>
                        <th scope="col">On the board</th>
                        <th scope="col">In the layout</th>
                      </tr>
                    </thead>
                    <tbody>
                      {#each board.differences as difference}
                        <tr>
                          <td>{difference.path.join(' › ')}</td>
                          <td class="bw-value">{formatDifferenceValue(difference.boardValue, difference.elementType)}</td>
                          <td class="bw-value">{formatDifferenceValue(difference.layoutValue, difference.elementType)}</td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </details>
              {:else}
                <div class="bw-row">{@render boardRow(board)}</div>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </Dialog>
{/if}

<style>
  .bw-message {
    margin: 0 0 8px 0;
    color: var(--fluent-neutralForeground1);
  }
  .bw-error {
    color: var(--fluent-dangerBackground);
  }
  .bw-list {
    margin: 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--fluent-neutralStroke1);
    border-radius: 4px;
  }
  .bw-row {
    display: flex;
    align-items: center;
    padding: 6px 10px;
    gap: 8px;
  }
  /* A flex summary drops the native marker; this one also reserves its space. */
  .bw-row::before {
    content: '';
    width: 12px;
    flex-shrink: 0;
  }
  summary.bw-row {
    cursor: pointer;
  }
  summary.bw-row::before {
    content: '▸';
  }
  details[open] > summary.bw-row::before {
    content: '▾';
  }
  summary.bw-row:focus-visible {
    outline: 2px solid var(--fluent-strokeFocus2);
    outline-offset: -2px;
  }
  .bw-item + .bw-item {
    border-top: 1px solid var(--fluent-neutralStroke1);
  }
  .bw-info {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }
  .bw-name {
    font-weight: var(--fluent-fontWeightSemibold);
    color: var(--fluent-neutralForeground1);
  }
  .bw-reason {
    font-size: var(--fluent-fontSizeBase200);
    color: var(--fluent-neutralForeground3);
  }
  .bw-status {
    flex-shrink: 0;
  }
  .bw-table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
  }
  .bw-table th,
  .bw-table td {
    padding: 4px 10px;
    border-top: 1px solid var(--fluent-neutralStroke1);
    text-align: left;
    vertical-align: top;
    overflow-wrap: anywhere;
  }
  .bw-value {
    white-space: pre-wrap;
  }
</style>
