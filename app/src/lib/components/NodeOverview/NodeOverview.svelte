<script lang="ts">
  import { nodeInfoStore } from '$lib/stores/nodeInfo';
  import { effectiveNodeStore, resolveNodeParts } from '$lib/layout';
  import { nodeIdToDisplayHex } from '$lib/utils/nodeId';
  import { isPlaceholderInput, toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';

  interface Props {
    nodeId: NodeKeyInput;
  }

  let { nodeId }: Props = $props();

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

  .overview-fields dd {
    margin: 0;
    color: #1e293b;
  }
</style>
