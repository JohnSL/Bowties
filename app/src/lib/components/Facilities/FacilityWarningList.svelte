<script lang="ts">
  /**
   * FacilityWarningList — every warning about one facility (a field that
   * differs from the board, a pin clash, a facility that cannot be checked),
   * worded by `facilityWarningText`. The facility cards show the card form; the
   * editors pass `editor` (and each mismatch's Done outcome) for the editor form,
   * which also lists the board values Done changes. Display-only.
   */
  import type { BoardOutcome, FacilityWarning } from '$lib/layout';
  import AttentionMark from '$lib/components/Attention/AttentionMark.svelte';
  import { boardChangeText, facilityWarningText } from '$lib/utils/facilityWarningText';

  let { warnings, outcomes, editor = false, compact = false, section = 'both' }: {
    warnings: FacilityWarning[];
    outcomes?: (warning: FacilityWarning) => BoardOutcome | undefined;
    editor?: boolean;
    compact?: boolean;
    /** The editors draw the warnings at their part and the Done list beside Done, so each asks for one. */
    section?: 'both' | 'warnings' | 'doneChanges';
  } = $props();

  const outcomeOf = (warning: FacilityWarning) => outcomes?.(warning);
  const textOf = (warning: FacilityWarning) =>
    facilityWarningText(warning, editor ? { outcome: outcomeOf(warning) } : undefined);
  const doneChanges = $derived(
    editor && section !== 'warnings' ? warnings.flatMap((warning) => boardChangeText(warning, outcomeOf(warning)) ?? []) : [],
  );
</script>

{#if warnings.length > 0 && section !== 'doneChanges'}
  <ul class="facility-warnings" class:compact data-testid="facility-warnings">
    {#each warnings as warning, index (index)}
      <li>{textOf(warning)}{#if editor}<AttentionMark />{/if}</li>
    {/each}
  </ul>
{/if}
{#if doneChanges.length > 0}
  <div class="done-changes">
    <p class="done-changes-title">Done changes these board values back</p>
    <ul aria-label="Done changes these board values back">
      {#each doneChanges as line (line)}
        <li>{line}</li>
      {/each}
    </ul>
  </div>
{/if}

<style>
  .facility-warnings,
  .done-changes ul {
    margin: 0;
    padding: 0 0 0 1rem;
    font-family: var(--fluent-fontFamily, inherit);
    font-size: var(--fluent-fontSizeBase200, 0.75rem);
    color: var(--fluent-warningGlyph, #bc4b09);
  }
  .facility-warnings.compact {
    font-size: var(--fluent-fontSizeBase100, 0.6875rem);
  }
  .done-changes {
    font-family: var(--fluent-fontFamily, inherit);
    font-size: var(--fluent-fontSizeBase200, 0.75rem);
  }
  .done-changes-title {
    margin: 0.25rem 0 0;
    font-weight: 600;
  }
</style>
