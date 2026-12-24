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
  import type { BoardDto } from '$lib/api/boardWrite';
  import Dialog from '../Dialog/Dialog.svelte';
  import DialogTitle from '../Dialog/DialogTitle.svelte';
  import DialogActions from '../Dialog/DialogActions.svelte';
  import Button from '../Dialog/Button.svelte';

  interface Props {
    layoutName: string;
  }

  let { layoutName }: Props = $props();

  const STATUS_LABELS: Record<BoardDto['status'], string> = {
    ready: 'Ready',
    skipped: 'Skipped',
    notRead: 'Not read',
  };

  const view = $derived(boardWriteStore.state);

  /** The run whose Cancel was pressed; a new run is cancellable again. */
  let cancelledRunId = $state<string | null>(null);
  const cancelling = $derived(view.phase === 'comparing' && view.runId === cancelledRunId);

  function cancel() {
    if (view.phase !== 'comparing' || cancelling) return;
    cancelledRunId = view.runId;
    void boardWriteOrchestrator.cancel();
  }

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

{#if boardWriteStore.isOpen}
  <Dialog open closable={!cancelling} onCancel={dismiss} {actions}>
    {#snippet title()}
      <DialogTitle glyph="info">Write Layout to Boards</DialogTitle>
    {/snippet}

    {#if view.phase === 'blocked'}
      <p class="bw-message">{view.message}</p>
    {:else if view.phase === 'comparing'}
      <p class="bw-message" role="status">Checking boards…</p>
    {:else if view.phase === 'failed'}
      <p class="bw-message bw-error" role="alert">{view.message}</p>
    {:else if view.phase === 'compared'}
      <p class="bw-message">Layout: <strong>{layoutName}</strong></p>
      {#if view.boards.length === 0}
        <p class="bw-message">This layout has no boards.</p>
      {:else}
        <ul class="bw-list" aria-label="Boards">
          {#each view.boards as board (board.nodeKey)}
            <li class="bw-item">
              <div class="bw-info">
                <span class="bw-name">{resolveNodeName(board.nodeKey)}</span>
                {#if board.status !== 'ready'}
                  <span class="bw-reason">{board.reason}</span>
                {/if}
              </div>
              <span class="bw-status">{STATUS_LABELS[board.status]}</span>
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
  .bw-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    gap: 8px;
  }
  .bw-item + .bw-item {
    border-top: 1px solid var(--fluent-neutralStroke1);
  }
  .bw-info {
    display: flex;
    flex-direction: column;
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
</style>
