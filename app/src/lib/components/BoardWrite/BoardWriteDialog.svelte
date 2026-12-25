<script lang="ts">
  /**
   * BoardWriteDialog — Write Layout to Boards (Spec 023).
   *
   * Renders `boardWriteStore.state` and emits intent to
   * `boardWriteOrchestrator`: compare, cancel a comparison, overwrite the boards
   * with the listed differences, and close. Boards are written only after the
   * overwrite button is pressed.
   */
  import { boardWriteOrchestrator } from '$lib/orchestration/boardWriteOrchestrator';
  import { boardWriteStore } from '$lib/stores/boardWrite.svelte';
  import { resolveNodeName } from '$lib/layout';
  import { formatDifferenceValue } from '$lib/utils/formatters';
  import type { BoardDto, BoardWriteDto } from '$lib/api/boardWrite';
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

  /** What the overwrite did to one board, e.g. `3 written, 1 failed, 2 not attempted`. */
  function writeLabel({ total, written, failures }: BoardWriteDto): string {
    if (written === total) return total === 1 ? '1 written' : `All ${total} written`;
    const counts: [number, string][] = [
      [written, 'written'],
      [failures.length, 'failed'],
      [total - written - failures.length, 'not attempted'],
    ];
    return counts
      .filter(([count]) => count > 0)
      .map(([count, what]) => `${count} ${what}`)
      .join(', ');
  }

  const fieldName = (path: string[]) => path.join(' › ');

  const overwriteCount = $derived(boardWriteStore.overwriteCount);

  /** The run whose Cancel was pressed; a new run is cancellable again. */
  let cancelledRunId = $state<string | null>(null);
  const cancelling = $derived(view.phase === 'comparing' && view.runId === cancelledRunId);

  function cancel() {
    if (view.phase !== 'comparing' || cancelling) return;
    cancelledRunId = view.runId;
    void boardWriteOrchestrator.cancel();
  }

  const progressRows = $derived(
    view.phase === 'comparing' || view.phase === 'writing'
      ? view.boards.map((board) => ({
          nodeId: board.nodeKey,
          name: resolveNodeName(board.nodeKey),
          percentage: board.percentage,
          status: board.status,
        }))
      : [],
  );

  /** Esc and × mean Cancel while comparing, and Close otherwise. A write takes neither. */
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
      <Button
        appearance="secondary"
        onclick={() => boardWriteOrchestrator.close()}
        disabled={view.phase === 'writing'}
      >
        Close
      </Button>
      {#if view.phase !== 'blocked' && view.phase !== 'writing'}
        <Button
          appearance={overwriteCount > 0 ? 'secondary' : 'primary'}
          onclick={() => void boardWriteOrchestrator.compareAgain()}
        >
          Compare again
        </Button>
      {/if}
      {#if overwriteCount > 0}
        <Button
          appearance="primary"
          intent="danger"
          onclick={() => void boardWriteOrchestrator.overwrite()}
        >
          Overwrite {overwriteCount} {overwriteCount === 1 ? 'board' : 'boards'}
        </Button>
      {/if}
    {/if}
  </DialogActions>
{/snippet}

{#snippet boardRow(nodeKey: string, detail: string | null, status: string)}
  <span class="bw-info">
    <span class="bw-name">{resolveNodeName(nodeKey)}</span>
    {#if detail}
      <span class="bw-reason">{detail}</span>
    {/if}
  </span>
  <span class="bw-status">{status}</span>
{/snippet}

<!-- A board that expands to a table of its fields, if it has rows. -->
{#snippet boardItem(
  nodeKey: string,
  detail: string | null,
  status: string,
  columns: string[],
  rows: string[][],
)}
  <li class="bw-item">
    {#if rows.length > 0}
      <details>
        <summary class="bw-row">{@render boardRow(nodeKey, detail, status)}</summary>
        <table class="bw-table">
          <thead>
            <tr>
              {#each columns as column}
                <th scope="col">{column}</th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each rows as [field, ...values]}
              <tr>
                <td>{field}</td>
                {#each values as value}
                  <td class="bw-value">{value}</td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </details>
    {:else}
      <div class="bw-row">{@render boardRow(nodeKey, detail, status)}</div>
    {/if}
  </li>
{/snippet}

{#if boardWriteStore.isOpen}
  <Dialog
    open
    width={720}
    closable={!cancelling && view.phase !== 'writing'}
    onCancel={dismiss}
    {actions}
  >
    {#snippet title()}
      <DialogTitle glyph="info">Write Layout to Boards</DialogTitle>
    {/snippet}

    {#if view.phase === 'blocked'}
      <p class="bw-message">{view.message}</p>
    {:else if view.phase === 'comparing' || view.phase === 'writing'}
      <p class="bw-message" role="status">
        {#if view.phase === 'writing'}
          Writing to boards…
        {:else}
          {progressRows.length > 0 ? 'Reading boards…' : 'Checking boards…'}
        {/if}
      </p>
      {#if progressRows.length > 0}
        <NodeProgressList nodes={progressRows} />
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
        {#if overwriteCount > 0}
          <p class="bw-message">
            Overwriting changes only the listed fields. Their current values on the boards will be lost.
          </p>
        {/if}
        <ul class="bw-list" aria-label="Boards">
          {#each view.boards as board (board.nodeKey)}
            {@render boardItem(
              board.nodeKey,
              note(board),
              statusLabel(board),
              ['Field', 'On the board', 'In the layout'],
              board.status === 'compared'
                ? board.differences.map((d) => [
                    fieldName(d.path),
                    formatDifferenceValue(d.boardValue, d.elementType),
                    formatDifferenceValue(d.layoutValue, d.elementType),
                  ])
                : [],
            )}
          {/each}
        </ul>
      {/if}
    {:else if view.phase === 'written'}
      <p class="bw-message">Layout: <strong>{layoutName}</strong></p>
      <p class="bw-message">Boards may be restarting. Wait a moment before comparing again.</p>
      <ul class="bw-list" aria-label="Boards">
        {#each view.boards as board (board.nodeKey)}
          {@render boardItem(
            board.nodeKey,
            board.updateCompleteError
              ? `The board was not told that its update is complete: ${board.updateCompleteError}`
              : null,
            writeLabel(board),
            ['Field', 'Problem'],
            board.failures.map((f) => [fieldName(f.path), f.message]),
          )}
        {/each}
      </ul>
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
