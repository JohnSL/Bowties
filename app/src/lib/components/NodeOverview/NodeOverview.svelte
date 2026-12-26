<script lang="ts">
  import { nodeInfoStore } from '$lib/stores/nodeInfo';
  import { effectiveLayoutStore, effectiveNodeStore, resolveNodeParts, describeChangedField } from '$lib/layout';
  import ElementLink from '$lib/components/ElementLink.svelte';
  import { nodeIdToDisplayHex } from '$lib/utils/nodeId';
  import { isPlaceholderInput, toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';
  import type { NodeRereadChange, NodeRereadSession } from '$lib/stores/nodeReread.svelte';
  import type { RereadFailure } from '$lib/api/reread';
  import { REREAD_IN_PROGRESS_MESSAGE } from '$lib/utils/rereadEligibility';
  import { formatSnapshotValue } from '$lib/utils/formatters';
  import Button from '$lib/components/Dialog/Button.svelte';
  import type { MismatchDto, ManagedFieldSummaryDto } from '$lib/layout';
  import type { UncheckedFacilityDto } from '$lib/api/reread';

  interface Props {
    nodeId: NodeKeyInput;
    /** Re-read session for this node, if any (Spec 022). */
    rereadSession?: NodeRereadSession;
    /** Why Re-read Configuration is unavailable; null/undefined when it is available. */
    rereadDisabledReason?: string | null;
    onReread?: () => void;
    onCancel?: () => void;
    /** Stage the mismatch's expected value as an unsaved edit; the route owns the workflow. */
    onRestore?: (mismatch: MismatchDto) => void;
    /** Open the editor of the facility that owns a mismatch; the route owns the workflow. */
    onEditFacility?: (facilityId: string) => void;
    /** True while any node re-read runs; Restore is unavailable then. */
    anyReading?: boolean;
    /** Managed fields on this node whose value breaks their owner's rule (Spec 022 / S6). */
    mismatches?: MismatchDto[];
    /** The node's managed fields by owner; undefined while loading. */
    managedFields?: ManagedFieldSummaryDto;
    /** Facilities on this node that Bowties cannot check, with why (Spec 022 / S8). */
    unchecked?: UncheckedFacilityDto[];
  }

  let {
    nodeId,
    rereadSession,
    rereadDisabledReason = null,
    onReread,
    onCancel,
    onRestore,
    onEditFacility,
    anyReading = false,
    mismatches = [],
    managedFields,
    unchecked = [],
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
      ? 'No changes'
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

  /** Raw value of a field that is not in the live tree, so its type is unknown. */
  function shown(value: string | null): string {
    return formatSnapshotValue(value, 'string');
  }

  const mismatchRows = $derived(
    mismatches.map((m) => {
      const described = m.elementPath
        ? describeChangedField(nodeId, m.elementPath, m.effectiveValue, m.restoreValue)
        : null;
      return {
        key: `${m.path}`,
        treePath: m.elementPath ?? [],
        link: described !== null,
        label: effectiveLayoutStore.mismatchFieldLabel(m, managedFields),
        actual: described?.was ?? shown(m.effectiveValue),
        expected: described?.now ?? shown(m.restoreValue ?? expectedFromRule(m)),
        ownerName: m.owner.name,
        explanations: m.explanations,
        canRestore: m.resolutions.includes('restore'),
        showDaughterboardHint: m.owner.kind === 'channel' && m.resolutions.includes('changeSetup'),
        editFacilityId:
          m.owner.kind === 'facility' && m.resolutions.includes('changeSetup') ? m.owner.facilityId : null,
        mismatch: m,
      };
    }),
  );

  function expectedFromRule(m: MismatchDto): string {
    if (m.rule.kind === 'fixed') return m.rule.value;
    if (m.rule.kind === 'restricted') return m.rule.allowed.join(' or ');
    return `not ${m.rule.denied.join(', ')}`;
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
    {/if}
  </div>

  {#if mismatchRows.length > 0}
    <section class="mismatches" aria-label="Doesn't match the board">
      <h3 class="section-title mismatch-title">Doesn't match the board</h3>
      <table class="reread-changes">
        <thead>
          <tr><th>Field</th><th>On the node</th><th>Expected</th><th></th></tr>
        </thead>
        <tbody>
          {#each mismatchRows as row (row.key)}
            <tr>
              <td class="change-field">
                {#if row.link}
                  <ElementLink nodeKey={canonicalKey} elementPath={row.treePath} label={row.label} />
                {:else}
                  {row.label}
                {/if}
                <div class="mismatch-owner">{row.ownerName}</div>
                {#each row.explanations as explanation}
                  <div class="mismatch-explanation">{explanation}</div>
                {/each}
                {#if row.showDaughterboardHint}
                  <div class="mismatch-explanation">To change the setup, select a different daughterboard for this connector.</div>
                {/if}
                {#if row.editFacilityId}
                  <Button appearance="subtle" onclick={() => onEditFacility?.(row.editFacilityId!)}>Edit facility</Button>
                {/if}
              </td>
              <td class="change-values">{row.actual}</td>
              <td class="change-values">{row.expected}</td>
              <td class="mismatch-action">
                {#if row.canRestore}
                  <Button
                    appearance="secondary"
                    disabled={anyReading}
                    title={anyReading ? REREAD_IN_PROGRESS_MESSAGE : undefined}
                    onclick={() => { if (!anyReading) onRestore?.(row.mismatch); }}
                  >Restore</Button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}

  {#if unchecked.length > 0}
    <section class="unchecked" aria-label="Can't check">
      {#each unchecked as item (item.facilityId)}
        <p class="unchecked-notice">Bowties can't check {item.name}: {item.detail}</p>
      {/each}
    </section>
  {/if}

  {#if managedFields}
    <section class="managed" aria-label="Managed by Bowties">
      <h3 class="section-title">Managed by Bowties</h3>
      {#if managedFields.owners.length === 0}
        <p class="managed-empty">Nothing on this node is managed by Bowties</p>
      {:else}
        <ul class="managed-owners">
          {#each managedFields.owners as entry}
            <li>
              <span class="managed-owner">{entry.owner.name}</span>
              <span class="managed-kind">{entry.owner.kind === 'channel' ? 'Channel' : 'Facility'}</span>
              <span class="managed-count">{entry.fields.length === 1 ? '1 field' : `${entry.fields.length} fields`}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}
</section>

<style>
  .section-title {
    margin: 20px 0 8px;
    font-size: var(--fluent-fontSizeBase300, 14px);
    font-weight: var(--fluent-fontWeightSemibold, 600);
    color: var(--fluent-neutralForeground1, #242424);
  }

  .mismatch-title {
    color: var(--fluent-warningGlyph, #bc4b09);
  }

  .mismatch-explanation {
    font-size: var(--fluent-fontSizeBase200, 12px);
    color: var(--fluent-neutralForeground3, #616161);
  }

  .mismatch-owner {
    font-size: var(--fluent-fontSizeBase200, 12px);
    color: var(--fluent-neutralForeground3, #616161);
  }

  .unchecked {
    margin-top: 20px;
  }

  .unchecked-notice {
    margin: 0 0 4px;
    color: var(--fluent-warningGlyph, #bc4b09);
  }

  .managed-empty {
    margin: 0;
    color: var(--fluent-neutralForeground3, #616161);
  }

  .managed-owners {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .managed-kind,
  .managed-count {
    margin-left: 8px;
    color: var(--fluent-neutralForeground3, #616161);
  }

  .node-overview {
    padding: 24px 32px;
    font-size: var(--fluent-fontSizeBase300, 14px);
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
  }

  .overview-fields dt {
    color: #64748b;
  }

  .reread {
    margin-top: 20px;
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
