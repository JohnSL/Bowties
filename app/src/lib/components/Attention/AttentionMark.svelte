<script lang="ts">
  /**
   * AttentionMark — the one "needs attention" mark: a white bold "!" in an orange circle.
   * It owns its own spacing (a left margin), so callers place it straight after text.
   * The mark is hidden from assistive tech; a `label` adds the visually-hidden words
   * (for example ", needs attention") that carry the meaning.
   */
  let { size = 14, label, title }: {
    /** Circle diameter in px. */
    size?: number;
    /** Visually-hidden text read in place of the mark. */
    label?: string;
    /** Tooltip for sighted users. */
    title?: string;
  } = $props();
</script>

<!-- The outer box keeps the surrounding text's font, so its em offset centres the circle on the
     capitals (about 0.43em above the baseline, tuned by eye); overflow:hidden makes its bottom edge the baseline. -->
<span
  class="attention-mark"
  data-testid="attention-mark"
  aria-hidden="true"
  {title}
  style:width="{size}px"
  style:height="{size}px"
  style:vertical-align="calc(0.43em - {size / 2}px)"><span
    class="glyph"
    style:line-height="{size}px"
    style:font-size="{Math.round(size * 0.72)}px">!</span></span>{#if label}<span class="attention-label">{label}</span>{/if}

<style>
  .attention-mark {
    display: inline-block;
    margin-left: 6px;
    border-radius: 50%;
    background: var(--fluent-warningGlyph, #d97706);
    color: #fff;
    font-weight: 700;
    text-align: center;
    overflow: hidden;
    flex: none;
  }
  .glyph { display: block; }
  .attention-label { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
</style>
