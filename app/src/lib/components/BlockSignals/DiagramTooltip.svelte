<script lang="ts">
  /**
   * DiagramTooltip — the one explanation bubble of a diagram, placed next to
   * the mark it explains. It belongs in a positioned, non-clipping parent
   * outside the diagram's scroller. It is hidden from assistive technology
   * because the mark's accessible name already carries the text. Escape and
   * scrolling dismiss it; the owner decides when to show and hide it.
   */
  import { clippingAncestor } from './popover';

  let {
    anchor,
    text,
    onDismiss,
    onEnter,
    onLeave,
  }: {
    anchor: Element | null;
    text: string | null;
    onDismiss: () => void;
    onEnter: () => void;
    onLeave: () => void;
  } = $props();

  const GAP = 4;

  let bubble = $state<HTMLElement | null>(null);
  let left = $state(0);
  let top = $state(0);

  $effect(() => {
    if (!bubble || !anchor || !text || !bubble.parentElement) return;
    const parent = bubble.parentElement.getBoundingClientRect();
    const mark = anchor.getBoundingClientRect();
    const size = bubble.getBoundingClientRect();
    const clip = clippingAncestor(bubble)?.getBoundingClientRect();
    const above =
      size.height > (clip?.bottom ?? window.innerHeight) - mark.bottom - GAP &&
      size.height <= mark.top - (clip?.top ?? 0) - GAP;
    const centred = mark.left + mark.width / 2 - parent.left - size.width / 2;
    left = Math.max(0, Math.min(centred, parent.width - size.width));
    top = above ? mark.top - parent.top - size.height - GAP : mark.bottom - parent.top + GAP;
  });

  $effect(() => {
    if (!anchor || !text) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation();
        onDismiss();
      }
    };
    document.addEventListener('keydown', onKey, true);
    // Focusing an off-screen mark scrolls it into view; that scroll must not dismiss.
    const frame = requestAnimationFrame(() => document.addEventListener('scroll', onDismiss, true));
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener('keydown', onKey, true);
      document.removeEventListener('scroll', onDismiss, true);
    };
  });
</script>

{#if anchor && text}
  <div
    bind:this={bubble}
    class="diagram-tooltip"
    aria-hidden="true"
    style:left={`${left}px`}
    style:top={`${top}px`}
    onpointerenter={onEnter}
    onpointerleave={onLeave}
  >{text}</div>
{/if}

<style>
  .diagram-tooltip {
    position: absolute;
    z-index: 30;
    width: max-content;
    max-width: 260px;
    box-sizing: border-box;
    padding: 4px 8px;
    border: 1px solid var(--fluent-neutralStroke1);
    border-radius: 6px;
    background: var(--fluent-neutralBackground1);
    box-shadow: 0 4px 14px rgba(0, 0, 0, .16);
    color: var(--fluent-neutralForeground2);
    font-size: 11px;
    line-height: 1.45;
  }
</style>
