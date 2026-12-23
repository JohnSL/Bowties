<script lang="ts">
  /**
   * FacilityAttentionSummary — the card's one line about a facility's warnings. The full
   * wording lives in the editors and the board overview; the card says how many and where to look.
   */
  import AttentionMark from '$lib/components/Attention/AttentionMark.svelte';
  import { attentionSummaryText } from '$lib/utils/facilityAttention';

  let { count }: { count: number } = $props();
</script>

{#if count > 0}
  <p class="attention-summary" data-testid="attention-summary"><AttentionMark />{' '}{attentionSummaryText(count)}</p>
{/if}

<style>
  .attention-summary {
    margin: 0;
    font-family: var(--fluent-fontFamily, inherit);
    font-size: var(--fluent-fontSizeBase200, 0.75rem);
    color: var(--fluent-warningGlyph, #bc4b09);
  }
</style>
