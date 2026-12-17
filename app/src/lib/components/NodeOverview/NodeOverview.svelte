<script lang="ts">
  import { nodeInfoStore } from '$lib/stores/nodeInfo';
  import { effectiveNodeStore, resolveNodeParts } from '$lib/layout';
  import { nodeIdToDisplayHex } from '$lib/utils/nodeId';
  import { isPlaceholderInput, toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';
  import type { NodeRereadSession } from '$lib/stores/nodeReread.svelte';
  import type { RereadFailure } from '$lib/api/reread';
  import Button from '$lib/components/Dialog/Button.svelte';

  interface Props {
    nodeId: NodeKeyInput;
    /** Re-read session for this node, if any (Spec 022). */
    rereadSession?: NodeRereadSession;
    /** Why Re-read Configuration is unavailable; null/undefined when it is available. */
    rereadDisabledReason?: string | null;
    onReread?: () => void;
    onCancel?: () => void;
    onRetry?: () => void;
  }

  let {
    nodeId,
    rereadSession,
    rereadDisabledReason = null,
    onReread,
    onCancel,
    onRetry,
  }: Props = $props();

  const FAILURE_MESSAGES: Record<RereadFailure, string> = {
    offline: 'Node is offline.',
    timeout: 'The node did not respond in time.',
    readError: 'The configuration could not be read.',
    cdiNotCached: 'The CDI has not been downloaded for this node.',
    notEligible: 'This node cannot be re-read.',
    busy: 'Another read is already running.',
    noLayout: 'Open a layout before re-reading.',
  };

  const failureMessage = $derived(
    rereadSession?.status === 'failed' && rereadSession.reason
      ? FAILURE_MESSAGES[rereadSession.reason]
      : null,
  );
  const summary = $derived.by(() => {
    const result = rereadSession?.status === 'succeeded' ? rereadSession.result : undefined;
    if (!result) return null;
    return result.kind === 'noChanges'
      ? `Read ${result.valuesRead} values · No changes`
      : `${result.count} changed on the node`;
  });

  const EMPTY = '—';

  const canonicalKey = $derived(toCanonicalNodeKey(nodeId));
  const isPlaceholder = $derived(isPlaceholderInput(canonicalKey));
  const name = $derived(resolveNodeParts(nodeId).name);
  const snip = $derived($nodeInfoStore.get(canonicalKey)?.snip_data);
  const lastRead = $derived.by(() => {
    const capturedAt = effectiveNodeStore.savedReadAt(nodeId);
    return capturedAt ? new Date(capturedAt).toLocaleString() : 'Not saved in this layout';
  });

  function valueOrDash(value: string | null | undefined): string {
    return value?.trim() ? value.trim() : EMPTY;
  }
</script>

<section class="node-overview" aria-label="Node overview">
  <h2 class="overview-title">{name}</h2>
  <dl class="overview-fields">
    <dt>Manufacturer</dt>
    <dd>{valueOrDash(snip?.manufacturer)}</dd>
    <dt>Model</dt>
    <dd>{valueOrDash(snip?.model)}</dd>
    <dt>Hardware version</dt>
    <dd>{valueOrDash(snip?.hardware_version)}</dd>
    <dt>Software version</dt>
    <dd>{valueOrDash(snip?.software_version)}</dd>
    {#if isPlaceholder}
      <dt>Type</dt>
      <dd>Placeholder board</dd>
    {:else}
      <dt>Node ID</dt>
      <dd>{nodeIdToDisplayHex(canonicalKey)}</dd>
    {/if}
    <dt>Last read</dt>
    <dd>{lastRead}</dd>
  </dl>

  <div class="reread">
    <div class="reread-actions">
      <Button
        appearance="primary"
        disabled={!!rereadDisabledReason}
        title={rereadDisabledReason ?? undefined}
        onclick={() => { if (!rereadDisabledReason) onReread?.(); }}
      >Re-read Configuration</Button>
      {#if rereadSession?.status === 'reading'}
        <span
          class="reread-progress"
          role="progressbar"
          aria-label="Re-reading configuration"
          aria-valuemin="0"
          aria-valuemax="100"
          aria-valuenow={rereadSession.percentage}
        ><span class="reread-bar" style="width: {rereadSession.percentage}%"></span></span>
        <Button appearance="secondary" onclick={() => onCancel?.()}>Cancel</Button>
      {/if}
    </div>
    {#if summary}
      <p class="reread-result">{summary}</p>
    {:else if failureMessage}
      <p class="reread-result reread-error" role="alert">{failureMessage}</p>
      <Button appearance="secondary" onclick={() => onRetry?.()}>Retry</Button>
    {:else if rereadSession?.status === 'cancelled'}
      <p class="reread-result">Re-read cancelled</p>
      <Button appearance="secondary" onclick={() => onRetry?.()}>Retry</Button>
    {/if}
  </div>
</section>

<style>
  .node-overview {
    padding: 24px 32px;
  }

  .overview-title {
    margin: 0 0 16px;
    font-size: 20px;
    font-weight: 600;
    color: #1e293b;
  }

  .overview-fields {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 8px 24px;
    margin: 0;
    font-size: 14px;
  }

  .overview-fields dt {
    color: #64748b;
  }

  .reread {
    margin-top: 20px;
    font-size: 14px;
  }

  .reread-actions {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .reread-progress {
    width: 160px;
    height: 6px;
    background: rgba(0, 120, 212, 0.15);
    border-radius: 3px;
    overflow: hidden;
  }

  .reread-bar {
    display: block;
    height: 100%;
    background: #0078d4;
    transition: width 0.15s;
  }

  .reread-result {
    margin: 10px 0 6px;
    color: #1e293b;
  }

  .reread-error {
    color: #b91c1c;
  }

  .overview-fields dd {
    margin: 0;
    color: #1e293b;
  }
</style>
