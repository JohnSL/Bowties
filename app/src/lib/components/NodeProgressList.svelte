<script lang="ts">
  /** NodeProgressList — one row per node with its configuration read progress. */
  import type { NodeReadState } from '$lib/api/types';

  let { nodes }: { nodes: NodeReadState[] } = $props();

  function shownPercentage(node: NodeReadState): number {
    if (node.status === 'complete') return 100;
    return node.status === 'reading' ? node.percentage : 0;
  }
</script>

<div class="dm-node-list">
  {#each nodes as nodeState}
    <div class="dm-node-row">
      <span class="dm-node-name" title={nodeState.nodeId}>{nodeState.name}</span>
      <div
        class="dm-node-bar-track"
        role="progressbar"
        aria-label={nodeState.name}
        aria-valuemin="0"
        aria-valuemax="100"
        aria-valuenow={shownPercentage(nodeState)}
      >
        <div
          class="dm-node-bar"
          class:dm-node-bar-waiting={nodeState.status === 'waiting' || nodeState.status === 'no-cdi'}
          class:dm-node-bar-reading={nodeState.status === 'reading'}
          class:dm-node-bar-complete={nodeState.status === 'complete'}
          class:dm-node-bar-failed={nodeState.status === 'failed'}
          style="width: {shownPercentage(nodeState)}%"
        ></div>
      </div>
      <span
        class="dm-node-badge"
        class:dm-badge-complete={nodeState.status === 'complete'}
        class:dm-badge-reading={nodeState.status === 'reading'}
        class:dm-badge-failed={nodeState.status === 'failed'}
        class:dm-badge-nocdi={nodeState.status === 'no-cdi'}
      >
        {#if nodeState.status === 'waiting'}
          Waiting
        {:else if nodeState.status === 'reading'}
          {nodeState.percentage}%
        {:else if nodeState.status === 'complete'}
          ✓
        {:else if nodeState.status === 'failed'}
          Failed
        {:else if nodeState.status === 'no-cdi'}
          No CDI
        {/if}
      </span>
    </div>
  {/each}
</div>

<style>
  .dm-node-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 320px;
    overflow-y: auto;
  }

  .dm-node-row {
    display: grid;
    grid-template-columns: 1fr 100px 44px;
    align-items: center;
    gap: 8px;
  }

  .dm-node-name {
    font-size: 13px;
    color: #334155;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .dm-node-bar-track {
    width: 100%;
    height: 6px;
    background: #e2e8f0;
    border-radius: 3px;
    overflow: hidden;
  }

  .dm-node-bar {
    height: 100%;
    border-radius: 3px;
    transition: width 0.3s ease-out;
  }

  .dm-node-bar-waiting  { background: #cbd5e1; }
  .dm-node-bar-reading  { background: #2563eb; }
  .dm-node-bar-complete { background: #16a34a; }
  .dm-node-bar-failed   { background: #dc2626; }

  .dm-node-badge {
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    text-align: right;
    color: #94a3b8;
  }

  .dm-badge-complete { color: #16a34a; font-weight: 600; }
  .dm-badge-reading  { color: #2563eb; }
  .dm-badge-failed   { color: #dc2626; }
  .dm-badge-nocdi    { color: #94a3b8; font-style: italic; }
</style>
