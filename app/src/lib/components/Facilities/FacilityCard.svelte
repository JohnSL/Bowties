<script lang="ts">
  import type { Facility, FacilityStatus } from '$lib/api/facilities';
  import type { BehaviorTemplate } from '$lib/api/behaviorTemplates';
  import type { ChannelState } from '$lib/utils/channelState';
  import { effectiveLayoutStore } from '$lib/layout/effectiveLayoutStore.svelte';
  import { warnedPartIds } from '$lib/utils/facilityWarningParts';
  import TrackDiagram from '$lib/components/BlockSignals/TrackDiagram.svelte';
  import { signalDrawings } from '$lib/components/BlockSignals/signalDrawing';
  import { trackInputFor } from '$lib/components/BlockSignals/trackInput';
  import type { BlockOccupancyMap } from '$lib/components/BlockSignals/occupancy';
  import type { FacilityDiagramEntry } from '$lib/stores/facilityDiagrams.svelte';
  import WriteOutcomeList from './WriteOutcomeList.svelte';
  import StatusBadge from './StatusBadge.svelte';
  import FacilityAttentionSummary from './FacilityAttentionSummary.svelte';
  import { withAttentionStatus } from '$lib/utils/facilityAttention';

  let {
    facility,
    template,
    onRename,
    onEdit,
    onDelete,
    diagram,
    occupancy,
    signalAspects,
  }: {
    facility: Facility;
    template?: BehaviorTemplate;
    onRename?: (facilityId: string, newName: string) => void;
    onEdit?: (facilityId: string) => void;
    onDelete?: (facilityId: string) => void;
    /** Backend preview state for an Automatic Block Signals card's track diagram. */
    diagram?: FacilityDiagramEntry;
    occupancy?: BlockOccupancyMap;
    /** Signal channel id → its aspect or why it has none. */
    signalAspects?: ReadonlyMap<string, ChannelState>;
  } = $props();

  // Spec 018 / S6 (D5): status is derived by the effectiveLayoutStore facade
  // per ADR-0004 (single-owner derivation). FacilityCard renders the pill
  // from the facade call — no local slot-fullness check.
  let status = $derived<FacilityStatus>(
    effectiveLayoutStore.facilityStatus(facility.facilityId),
  );

  // Spec 020 / E5-T4: per-board write outcome from the Pending Change rows this
  // facility staged. While any are waiting the card is not shown as complete.
  const writeOutcome = $derived(effectiveLayoutStore.facilityWriteOutcome(facility.facilityId));

  // Spec 022 / S8c: every board warning, shown beside the status and never folded into it.
  const warnings = $derived(effectiveLayoutStore.facilityWarnings(facility.facilityId));
  const chip = $derived(
    withAttentionStatus({ text: status, tone: status === 'Wired' ? 'wired' : 'incomplete' }, warnings.length),
  );
  // The diagram marks every signal that has any warning (a mixed lamp, a mismatch).
  const warnedSignalIds = $derived(
    warnedPartIds(warnings, facility.blockSignals?.signals.map((signal) => signal.signalId) ?? []),
  );

  // Spec 020: the Automatic Block Signals editor creates and owns the facility's
  // signals, so its card draws them read-only as a track diagram (edited via the same editor).
  const isAutomaticBlockSignals = $derived(
    (template?.templateId ?? facility.templateId) === 'automatic-block-signals',
  );

  // What each signal shows, once the record and the preview say its type and lamps;
  // until then the diagram draws plain signals.
  const drawnSignals = $derived.by(() => {
    const record = facility.blockSignals;
    const signalType = record?.settings?.signalType;
    const preview = diagram?.preview;
    if (!record || !signalType || !preview?.lampSets) return undefined;
    return signalDrawings({
      signalType,
      lampSets: preview.lampSets,
      signalIds: preview.signals.map((signal) => signal.signalId),
      savedSignals: record.signals,
      aspects: signalAspects ?? new Map(),
    });
  });

  let isEditingName = $state(false);
  let nameEditValue = $state('');

  function startRename() {
    nameEditValue = facility.name;
    isEditingName = true;
  }
  function commitRename() {
    isEditingName = false;
    const trimmed = nameEditValue.trim();
    if (trimmed.length === 0) return;
    if (trimmed === facility.name) return;
    onRename?.(facility.facilityId, trimmed);
  }
  function handleNameKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter') commitRename();
    if (e.key === 'Escape') { isEditingName = false; }
  }
  function focusInput(node: HTMLInputElement) {
    node.focus();
    node.select();
  }
  function handleDelete() {
    onDelete?.(facility.facilityId);
  }

</script>

<article class="facility-card" data-testid="facility-card" data-facility-id={facility.facilityId}>
  <header class="facility-header">
    <div class="facility-title">
      {#if isEditingName}
        <input
          class="facility-name-input"
          type="text"
          bind:value={nameEditValue}
          onblur={commitRename}
          onkeydown={handleNameKeydown}
          use:focusInput
          aria-label="Edit facility name"
        />
      {:else}
        <button type="button" class="facility-name" onclick={startRename} title="Click to rename">
          {facility.name}
        </button>
      {/if}
      <span class="template-label">{template?.displayName ?? facility.templateId}</span>
      {#if writeOutcome.hasWaiting}
        <StatusBadge tone="incomplete" text="Waiting" />
      {:else}
        <StatusBadge tone={chip.tone} text={chip.text} />
      {/if}
    </div>
    <div class="actions">
      {#if isAutomaticBlockSignals}
        <button type="button" class="btn-link" onclick={() => onEdit?.(facility.facilityId)} aria-label="Edit facility">Edit</button>
      {/if}
      <button type="button" class="btn-link" onclick={startRename} aria-label="Rename facility">Rename</button>
      <button type="button" class="btn-link danger" onclick={handleDelete} aria-label="Delete facility">Delete</button>
    </div>
  </header>

  <FacilityAttentionSummary count={warnings.length} />

  {#if writeOutcome.hasWaiting}
    <WriteOutcomeList boards={writeOutcome.boards} />
  {/if}

  {#if isAutomaticBlockSignals}
    {#if diagram?.status === 'ready' && diagram.preview}
      <TrackDiagram input={trackInputFor(diagram.preview, 'summary', { warnedSignalIds })} {occupancy} signals={drawnSignals} />
    {:else if diagram?.status === 'failed'}
      <p class="diagram-note">The track diagram couldn't be drawn. {diagram.error}</p>
    {:else}
      <p class="diagram-note">Drawing the track…</p>
    {/if}
  {/if}
</article>

<style>
  .facility-card {
    display: flex;
    flex-direction: column;
    gap: 0.625rem;
    padding: 0.75rem 0.875rem;
    border: 1px solid var(--border-color, #d1d1d1);
    border-radius: 6px;
    background: var(--surface-color, #fff);
  }
  .facility-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }
  .facility-title {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    flex-wrap: wrap;
    min-width: 0;
  }
  .facility-name,
  .facility-name-input {
    background: transparent;
    border: none;
    font-size: 0.875rem;
    font-weight: 600;
    color: var(--text-primary, #242424);
    padding: 0;
    cursor: text;
    font-family: inherit;
  }
  .facility-name:hover {
    text-decoration: underline;
  }
  .facility-name-input {
    border-bottom: 1px solid var(--accent-color, #0f6cbd);
    outline: none;
  }
  .template-label {
    font-size: 0.6875rem;
    color: var(--text-muted, #616161);
  }
  .actions {
    display: flex;
    gap: 0.25rem;
  }
  .btn-link {
    background: none;
    border: none;
    color: var(--accent-color, #0f6cbd);
    padding: 0.125rem 0.25rem;
    cursor: pointer;
    font-size: 0.75rem;
    line-height: 1.4;
    font-family: inherit;
  }
  .btn-link:hover {
    text-decoration: underline;
  }
  .btn-link.danger {
    color: #b91c1c;
  }
  .diagram-note {
    margin: 0;
    font-size: 0.75rem;
    color: var(--text-muted, #616161);
  }
</style>
