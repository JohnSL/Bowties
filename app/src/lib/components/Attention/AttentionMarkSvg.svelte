<script lang="ts">
  /**
   * AttentionMarkSvg — the SVG counterpart of AttentionMark, drawn centred at (cx, cy).
   * Same circle, colour and "!" so the mark looks one way everywhere. A `title` names it
   * for assistive tech and as a tooltip; without one the mark is decorative.
   */
  let { cx, cy, r = 7, title }: { cx: number; cy: number; r?: number; title?: string } = $props();
</script>

<g class="attention-mark-svg" data-testid="attention-mark" aria-hidden={title ? undefined : 'true'}>
  {#if title}<title>{title}</title>{/if}
  <circle {cx} {cy} {r} fill="#d97706" />
  <text x={cx} y={cy + r * 0.38} font-size={r * 1.4} font-weight="700" text-anchor="middle" fill="#fff">!</text>
</g>
