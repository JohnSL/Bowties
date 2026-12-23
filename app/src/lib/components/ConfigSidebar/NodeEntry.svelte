<script lang="ts">
  import { createEventDispatcher } from 'svelte';
  import NodeLabel from '$lib/components/NodeLabel.svelte';
  import type { NodeDisplayParts } from '$lib/utils/nodeDisplayName';
  import type { NodeRereadSession } from '$lib/stores/nodeReread.svelte';

  export let nodeId: string;
  export let nodeName: string;
  /** Structured parts for NodeLabel rendering (model · manufacturer context). */
  export let nodeParts: NodeDisplayParts;
  /** Full node details for the hover tooltip */
  export let nodeTooltip: string | null = null;
  export let isExpanded: boolean = false;
  export let isOffline: boolean = false;
  export let isLoading: boolean = false;
  /** Whether this node's config values have NOT been read yet */
  export let configNotRead: boolean = false;
  /** Whether this node has unsaved pending edits (FR-012a) */
  export let hasPendingEdits: boolean = false;
  /** Whether this node has saved pending changes still pending apply to device */
  export let hasPendingApply: boolean = false;
  /**
   * S8: this node is visible to the frontend but has NOT yet been persisted
   * into the saved layout roster. Saving the layout will promote it.
   */
  export let isUnsavedNew: boolean = false;
  /**
   * Spec 014 / S8: this entry is a placeholder board (no live LCC node
   * behind it). Shown with a "placeholder" badge so the user can tell
   * placeholders apart from discovered nodes at a glance.
   */
  export let isPlaceholder: boolean = false;
  /** Whether this node is selected (node-level selection, no segment) */
  export let isSelected: boolean = false;
  /**
   * Spec 022: this node's re-read session. While reading, or while a result is
   * flashing (or the read failed), the row's second line shows
   * the session status in place of the model text.
   */
  export let rereadSession: NodeRereadSession | undefined = undefined;
  /** Spec 022 / S6: managed fields on this node that do not match the board. A persistent marker, independent of the re-read flash. */
  export let mismatchCount: number = 0;
  /** True when a facility on this node cannot be checked (Spec 022 / S8). */
  export let hasUncheckedFacility: boolean = false;

  $: statusText = rereadStatusText(rereadSession);
  $: mismatchText = rereadMismatchText(rereadSession);
  $: showProgress = rereadSession?.status === 'reading';
  $: labelParts = statusText !== null || showProgress
    ? { ...nodeParts, model: null, manufacturer: null, isUserNamed: true }
    : nodeParts;

  function rereadStatusText(session: NodeRereadSession | undefined): string | null {
    if (!session) return null;
    switch (session.status) {
      case 'failed':
        return 'Read failed';
      case 'succeeded':
        if (session.flashUntil === undefined || !session.result) return null;
        return session.result.kind === 'noChanges' ? 'No changes' : `${session.result.count} changed`;
      default:
        return null;
    }
  }

  function rereadMismatchText(session: NodeRereadSession | undefined): string | null {
    if (session?.status !== 'succeeded' || session.flashUntil === undefined) return null;
    const result = session.result;
    if (result?.kind !== 'changed' || !result.mismatchCount) return null;
    return result.mismatchCount === 1 ? '1 mismatch' : `${result.mismatchCount} mismatches`;
  }

  const dispatch = createEventDispatcher<{
    /** Row activated: select this node (parent also expands a collapsed node). */
    select: { nodeId: string };
    /** Chevron activated: toggle expansion only. */
    toggle: { nodeId: string };
    collapse: { nodeId: string };
    expand: { nodeId: string };
    /** Double-click: set expansion to the opposite of its state before the gesture. */
    setExpanded: { nodeId: string; expanded: boolean };
    readConfig: { nodeId: string };
  }>();

  /** Expansion state captured at the first click of a click gesture. */
  let expandedAtGestureStart: boolean | null = null;

  function handleRowClick(event: MouseEvent) {
    if (event.detail <= 1) expandedAtGestureStart = isExpanded;
    dispatch('select', { nodeId });
  }

  function handleRowDoubleClick() {
    const was = expandedAtGestureStart ?? isExpanded;
    expandedAtGestureStart = null;
    dispatch('setExpanded', { nodeId, expanded: !was });
  }

  function handleRowKeydown(event: KeyboardEvent) {
    if (event.target !== event.currentTarget) return;
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      dispatch('select', { nodeId });
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      dispatch('collapse', { nodeId });
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      dispatch('expand', { nodeId });
    }
  }

  function handleChevronClick(event: Event) {
    event.stopPropagation();
    dispatch('toggle', { nodeId });
  }

  function handleReadConfig(event: Event) {
    event.stopPropagation();
    dispatch('readConfig', { nodeId });
  }
</script>

<div
  class="node-entry"
  class:expanded={isExpanded}
  class:offline={isOffline}
  class:selected={isSelected}
  role="treeitem"
  tabindex="0"
  aria-selected={isSelected}
  aria-expanded={isExpanded}
  on:click={handleRowClick}
  on:dblclick={handleRowDoubleClick}
  on:keydown={handleRowKeydown}
  title={nodeTooltip ?? undefined}
>
  <button
    type="button"
    class="expand-icon"
    tabindex="-1"
    aria-label={isExpanded ? 'Collapse' : 'Expand'}
    aria-expanded={isExpanded}
    on:click={handleChevronClick}
    on:dblclick|stopPropagation
  >{isExpanded ? '▾' : '▸'}</button>

  <span class="node-info">
    <NodeLabel parts={labelParts} orientation="compact" />
    {#if showProgress}
      <span
        class="reread-status"
        role="progressbar"
        aria-label="Re-reading configuration"
        aria-valuemin="0"
        aria-valuemax="100"
        aria-valuenow={rereadSession?.percentage ?? 0}
      >
        <span class="reread-bar" style="width: {rereadSession?.percentage ?? 0}%"></span>
      </span>
    {:else if statusText !== null}
      <span class="reread-status reread-text">{statusText}</span>
      {#if mismatchText !== null}
        <span class="reread-status reread-text reread-mismatch">{mismatchText}</span>
      {/if}
    {/if}
  </span>

  {#if isOffline}
    <span class="offline-indicator" title="Offline" aria-label="offline">⚠</span>
  {/if}

  {#if mismatchCount > 0}
    <span
      class="mismatch-marker"
      title="Doesn't match the board ({mismatchCount})"
      aria-label="Doesn't match the board ({mismatchCount})"
    >⚠</span>
  {:else if hasUncheckedFacility}
    <span
      class="mismatch-marker"
      title="Bowties can't check a facility on this node"
      aria-label="Bowties can't check a facility on this node"
    >⚠</span>
  {/if}

  {#if hasPendingEdits}
    <span
      class="pending-edits-dot"
      title="Unsaved changes"
      aria-label="Unsaved changes"
    ></span>
  {/if}

  {#if hasPendingApply}
    <span
      class="pending-apply-dot"
      title="Saved in layout, pending apply to node"
      aria-label="Saved in layout, pending apply to node"
    ></span>
  {/if}

  {#if isUnsavedNew}
    <span
      class="unsaved-new-badge"
      title="Discovered node — not yet in saved layout. Save to add."
      aria-label="Unsaved new node"
    >new</span>
  {/if}

  {#if isPlaceholder}
    <span
      class="placeholder-badge"
      title="Placeholder board — no live LCC node behind this entry."
      aria-label="Placeholder board"
    >placeholder</span>
  {/if}

  {#if isLoading}
    <span role="status" class="loading" aria-label="Loading segments…">
      <span class="spinner" aria-hidden="true">⋯</span>
    </span>
  {/if}

  {#if configNotRead && !isOffline}
    <span
      class="config-not-read"
      role="button"
      tabindex="-1"
      on:click={handleReadConfig}
      on:keydown={(e) => { if (e.key === 'Enter' || e.key === ' ') handleReadConfig(e); }}
      title="Configuration not yet read — click to read"
      aria-label="Read configuration for {nodeName}"
    >
      <span class="not-read-dot" aria-hidden="true"></span>
    </span>
  {/if}
</div>

<style>
  .node-entry {
    display: flex;
    align-items: center;
    box-sizing: border-box;
    width: 100%;
    padding: 8px 12px;
    background: none;
    border: none;
    cursor: pointer;
    text-align: left;
    gap: 6px;
    font-size: 13px;
    color: var(--text-primary, #333);
    border-bottom: 1px solid var(--border-color, #eee);
    border-left: 3px solid transparent;
    transition: background-color 0.1s, border-left-color 0.1s;
  }

  .node-entry:hover {
    background-color: var(--hover-bg, #f5f5f5);
  }

  .node-entry.selected {
    border-left-color: #0078d4;
    background-color: rgba(0, 120, 212, 0.06);
  }

  .node-entry.offline {
    opacity: 0.7;
  }

  .expand-icon {
    padding: 0;
    background: none;
    border: none;
    cursor: pointer;
    text-align: left;
    flex-shrink: 0;
    width: 18px;
    font-size: 22px;
    line-height: 1;
    color: var(--text-secondary, #666);
  }

  .node-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  /* Same box as the model line (0.85em text) so the row height is unchanged. */
  .reread-status {
    display: flex;
    align-items: center;
    height: 1.2em;
    font-size: 0.85em;
  }

  .reread-text {
    color: var(--fluent-neutralForeground3, #616161);
  }

  .reread-status[role='progressbar'] {
    width: 100%;
    background: rgba(0, 120, 212, 0.15);
    border-radius: 2px;
    height: 4px;
    margin: 4px 0;
    overflow: hidden;
  }

  .reread-bar {
    display: block;
    height: 100%;
    background: #0078d4;
    transition: width 0.15s;
  }

  .offline-indicator {
    flex-shrink: 0;
    color: var(--warning-color, #f59e0b);
    font-size: 12px;
  }

  .loading {
    flex-shrink: 0;
    color: var(--text-secondary, #666);
    font-size: 11px;
  }

  .spinner {
    display: inline-block;
    animation: pulse 1.2s ease-in-out infinite;
  }

  @keyframes pulse {
    0%, 100% { opacity: 0.4; }
    50% { opacity: 1; }
  }

  .config-not-read {
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    padding: 0;
    margin: 0;
    background: none;
    border: none;
    cursor: pointer;
    border-radius: 50%;
    transition: background-color 0.15s;
  }

  .config-not-read:hover {
    background-color: rgba(0, 0, 0, 0.08);
  }

  .not-read-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background-color: var(--warning-color, #f59e0b);
    border: 1.5px solid #fff;
    box-shadow: 0 0 0 1px rgba(245, 158, 11, 0.3);
  }

  .reread-mismatch {
    color: var(--fluent-warningGlyph, #bc4b09);
  }

  .mismatch-marker {
    flex-shrink: 0;
    font-size: 12px;
    line-height: 1;
    color: var(--fluent-warningGlyph, #bc4b09);
  }

  .pending-edits-dot {
    flex-shrink: 0;
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background-color: #ca8500;                     /* amber — unsaved changes (distinct from selection blue) */
    border: 1.5px solid #fff;
    box-shadow: 0 0 0 1px rgba(202, 133, 0, 0.35);
  }

  .pending-apply-dot {
    flex-shrink: 0;
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background-color: #0f766e;
    border: 1.5px solid #fff;
    box-shadow: 0 0 0 1px rgba(15, 118, 110, 0.35);
  }

  .unsaved-new-badge {
    flex-shrink: 0;
    display: inline-block;
    padding: 1px 6px;
    border-radius: 8px;
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    background-color: #d97706;                     /* amber — promotion-pending */
    color: #fff;
    line-height: 1.3;
  }

  .placeholder-badge {
    flex-shrink: 0;
    display: inline-block;
    padding: 1px 6px;
    border-radius: 8px;
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    background-color: #6b7280;                     /* slate — non-live entry */
    color: #fff;
    line-height: 1.3;
  }
</style>
