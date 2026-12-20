<script lang="ts">
  /**
   * BoardCheckNotice — the board-check lines on a facility card: a "Doesn't match the board"
   * chip when saved settings disagree with what is on the board, and one "Can't check" line
   * per reason the facility could not be compared. Display-only; the lists come from the
   * effectiveLayoutStore facade.
   */
  import type { MismatchDto, UncheckedFacilityDto } from '$lib/api/reread';

  let { mismatches, unchecked }: {
    mismatches: MismatchDto[];
    unchecked: UncheckedFacilityDto[];
  } = $props();

  const tooltip = $derived(mismatches.flatMap((m) => m.explanations).join('\n'));
</script>

{#if mismatches.length > 0}
  <p class="board-check" title={tooltip}>Doesn't match the board ({mismatches.length} {mismatches.length === 1 ? 'field' : 'fields'})</p>
{/if}

{#each unchecked as notice (notice.reason)}
  <p class="board-check">Can't check: {notice.detail}</p>
{/each}

<style>
  .board-check {
    margin: 0;
    font-size: 0.75rem;
    color: var(--fluent-warningGlyph, #bc4b09);
  }
</style>
