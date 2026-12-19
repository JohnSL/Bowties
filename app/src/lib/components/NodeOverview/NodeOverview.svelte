<script lang="ts">
  import { nodeInfoStore } from '$lib/stores/nodeInfo';
  import { effectiveNodeStore, resolveNodeParts, describeChangedField } from '$lib/layout';
  import ElementLink from '$lib/components/ElementLink.svelte';
  import { nodeIdToDisplayHex } from '$lib/utils/nodeId';
  import { isPlaceholderInput, toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';
  import type { NodeRereadChange, NodeRereadSession } from '$lib/stores/nodeReread.svelte';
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
  const rereadResult = $derived(rereadSession?.status === 'succeeded' ? rereadSession.result : undefined);
  const summary = $derived.by(() => {
    if (!rereadResult) return null;
    return rereadResult.kind === 'noChanges'
      ? `Read ${rereadResult.valuesRead} values · No changes`
      : `${rereadResult.count} changed on the node`;
  });
  const changedResult = $derived(rereadResult?.kind === 'changed' ? rereadResult : null);

  const CHANGE_CAP = 10;
  let showAll = $state(false);
  const rows = $derived.by(() => {
    if (!changedResult) return [];
    const all = changedResult.changes.map((change) => {
      const described = describeChangedField(nodeId, change.treePath, change.oldValue, change.newValue);
      return {
        key: change.path,
        treePath: change.treePath,
        link: described !== null,
        label: described?.label ?? change.elementPath[change.elementPath.length - 1] ?? change.path,
        was: described?.was ?? shown(change.oldValue),
        now: described?.now ?? shown(change.newValue),
      };
    });
    return showAll ? all : all.slice(0, CHANGE_CAP);
  });

  function shown(value: string | null): string {
    return value === null || value === '' ? '—' : value;
  }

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
      {#if changedResult}
        <p class="reread-result">Read {changedResult.valuesRead} values</p>
        <table class="reread-changes">
          <thead>
            <tr><th>Field</th><th>Was</th><th>Now</th></tr>
          </thead>
          <tbody>
            {#each rows as row (row.key)}
              <tr>
                <td class="change-field">
                  {#if row.link}
                    <ElementLink nodeKey={canonicalKey} elementPath={row.treePath} label={row.label} />
                  {:else}
                    {row.label}
                  {/if}
                </td>
                <td class="change-values">{row.was}</td>
                <td class="change-values">{row.now}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if !showAll && changedResult.changes.length > CHANGE_CAP}
          <Button appearance="subtle" onclick={() => (showAll = true)}>Show all {changedResult.changes.length}</Button>
        {/if}
      {/if}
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

  .reread-changes {
    border-collapse: collapse;
    margin: 0 0 6px;
  }

  .reread-changes th {
    text-align: left;
    font-weight: var(--fluent-fontWeightSemibold, 600);
    color: var(--fluent-neutralForeground2, #424242);
    padding: 4px 16px 4px 0;
    border-bottom: 1px solid var(--fluent-neutralStroke2, #e0e0e0);
  }

  .reread-changes td {
    padding: 4px 16px 4px 0;
    vertical-align: top;
  }

  .change-field {
    color: var(--fluent-neutralForeground1, #242424);
  }

  .change-values {
    color: var(--fluent-neutralForeground2, #424242);
  }

  .overview-fields dd {
    margin: 0;
    color: #1e293b;
  }
</style>
