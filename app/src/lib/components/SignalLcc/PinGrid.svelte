<script lang="ts" module>
  export type PinGridState =
    | 'selected' | 'conflict' | 'mine' | 'mineConflict' | 'onBoardSelected' | 'onBoard' | 'sibling' | 'facility' | 'outside' | 'free';

  export interface PinGridPinView {
    state: PinGridState;
    /** The line under the pin label: its lamp, its holder, or Free. */
    who: string;
    ariaLabel: string;
    disabled?: boolean;
    /** A conflicting pin only: a visible line naming the other user(s) of the pin. */
    subLabel?: string;
    inspected?: boolean;
    /** Exposed as `data-owner` so a caller can return focus to a pin. */
    dataOwner?: string;
  }

  /** A row header the caller offers as a button. */
  export interface PinGridHeaderView {
    ariaLabel: string;
    pressed: boolean;
    /** Why the header cannot be picked: the button stays focusable, does nothing and shows this in a tooltip. */
    reason?: string | null;
  }
</script>

<script lang="ts">
  /**
   * PinGrid — the Signal LCC pin chooser shared by the Automatic Block Signals
   * and Panel Wiring steps: one row per head, one button per pin, with a
   * swatch legend. Purely presentational: the editor decides what each pin
   * means (`pinView`) and what a click does (`onPinClick`). A caller may also
   * make row headers buttons (`headerView`, `onHeaderClick`).
   */
  import AttentionMark from '$lib/components/Attention/AttentionMark.svelte';
  import { signalOutputRows } from '$lib/utils/signalOutputLabels';

  let {
    outputs,
    pinView,
    onPinClick,
    legend,
    ariaLabel,
    element = $bindable(null),
    headerView,
    onHeaderClick,
  }: {
    outputs: Array<{ ordinal: number; label: string }>;
    pinView: (ordinal: number) => PinGridPinView;
    onPinClick: (ordinal: number) => void;
    legend: Array<{ state: PinGridState; text: string }>;
    ariaLabel: string;
    element?: HTMLElement | null;
    headerView?: (header: string) => PinGridHeaderView | null;
    onHeaderClick?: (header: string) => void;
  } = $props();

  const uid = $props.id();
  const reasonId = (header: string) => `${uid}-${header}-reason`;

  const rows = $derived(signalOutputRows(outputs));
  const columns = $derived(Math.max(1, ...rows.map((row) => row.cells.length)));
  const headerViews = $derived(new Map(rows.map((row) => [row.header, headerView?.(row.header) ?? null])));
</script>

<div class="pin-grid" role="group" aria-label={ariaLabel} style:--pin-columns={columns} bind:this={element}>
  {#each rows as row (row.header)}
    {@const head = headerViews.get(row.header)}
    {#if head}
      <span class="pin-header-slot">
        <button
          type="button"
          class="pin-header"
          aria-label={head.ariaLabel}
          aria-pressed={head.pressed}
          aria-disabled={head.reason ? 'true' : undefined}
          aria-describedby={head.reason ? reasonId(row.header) : undefined}
          onclick={() => { if (!head.reason) onHeaderClick?.(row.header); }}
        >{row.header}</button>
        {#if head.reason}
          <span class="header-reason" role="tooltip" id={reasonId(row.header)}>{head.reason}</span>
        {/if}
      </span>
    {:else}
      <span class="pin-header">{row.header}</span>
    {/if}
    {#each row.cells as output (output.ordinal)}
      {@const view = pinView(output.ordinal)}
      <button
        type="button"
        class={`pin ${view.state}`}
        class:inspected={view.inspected}
        class:has-conflict={!!view.subLabel}
        disabled={view.disabled}
        aria-label={view.ariaLabel}
        data-owner={view.dataOwner}
        onclick={() => onPinClick(output.ordinal)}
      >
        <span class="pin-label">{output.label}</span>
        <span class="pin-who">{view.who}</span>
        {#if view.subLabel}
          <span class="pin-conflict">{view.subLabel}<AttentionMark size={12} /></span>
        {/if}
      </button>
    {/each}
  {/each}
</div>
<div class="pin-key" aria-hidden="true">
  {#each legend as entry (entry.state)}
    <span><i class={entry.state}></i>{entry.text}</span>
  {/each}
</div>

<style>
  .pin-grid { display: grid; grid-template-columns: auto repeat(var(--pin-columns, 4), minmax(0, 1fr)); gap: 4px; align-items: stretch; margin-top: 8px; font-size: 12px; }
  .pin-header { display: flex; align-items: center; padding: 0 8px; color: var(--abs-brand, var(--pe-brand, #0f6cbd)); font-size: 12px; font-weight: 700; }
  .pin-header-slot { position: relative; display: flex; }
  button.pin-header {
    flex: 1; justify-content: center; border: 1px solid var(--abs-border, var(--pe-border, #d1d1d1)); border-radius: 4px; background: #fff;
    font: inherit; font-size: 12px; font-weight: 700; cursor: pointer;
  }
  button.pin-header:hover:not([aria-disabled='true']) { border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); }
  button.pin-header[aria-pressed='true'] { border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); background: var(--abs-selected, var(--pe-selected, #ebf3fc)); }
  button.pin-header[aria-disabled='true'] { color: var(--abs-muted, var(--pe-muted, #616161)); cursor: not-allowed; }
  /* Hidden until its header is pointed at or keyboard-focused; still read as the header's description. */
  .header-reason {
    position: absolute; top: 100%; left: 0; z-index: 2; visibility: hidden; width: max-content; max-width: 320px; padding: 4px 8px;
    border-radius: 4px; background: #242424; color: #fff; font-size: 11px; font-weight: 400; box-shadow: 0 2px 8px rgba(0, 0, 0, 0.25);
  }
  button.pin-header:hover + .header-reason, button.pin-header:focus-visible + .header-reason, .header-reason:hover { visibility: visible; }
  .pin {
    display: flex; flex-direction: column; align-items: center; gap: 1px; min-width: 0; padding: 4px 2px;
    border: 1px solid var(--abs-border, var(--pe-border, #d1d1d1)); border-radius: 4px; background: #fff; color: var(--abs-text, var(--pe-text, #242424));
    font: inherit; font-size: 11px; line-height: 1.2; cursor: pointer;
  }
  .pin .pin-label { font-weight: 650; white-space: nowrap; }
  .pin .pin-who { max-width: 100%; overflow: hidden; color: var(--abs-muted, var(--pe-muted, #616161)); font-size: 10px; text-overflow: ellipsis; white-space: nowrap; }
  .pin.free:hover { border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); }
  .pin.mine, .pin.mineConflict { border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); background: var(--abs-selected, var(--pe-selected, #ebf3fc)); }
  .pin.mineConflict { border: 2px solid var(--fluent-warningGlyph, #bc4b09); }
  .pin.onBoard { border-style: dashed; border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); background: #fff; }
  .pin.onBoardSelected { border-style: dashed; border-width: 2px; padding: 3px 1px; border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); background: var(--abs-selected, var(--pe-selected, #ebf3fc)); }
  .pin.onBoardSelected .pin-who { color: var(--abs-brand-hover, var(--pe-brand-hover, #115ea3)); font-weight: 650; }
  .pin.onBoard.has-conflict, .pin.onBoardSelected.has-conflict { border: 2px dashed var(--fluent-warningGlyph, #bc4b09); }
  .pin.onBoard .pin-who { color: var(--abs-brand-hover, var(--pe-brand-hover, #115ea3)); }
  .pin.mine .pin-who, .pin.mineConflict .pin-who { color: var(--abs-brand-hover, var(--pe-brand-hover, #115ea3)); font-weight: 650; }
  .pin.selected { border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); background: var(--abs-brand, var(--pe-brand, #0f6cbd)); color: #fff; box-shadow: 0 0 0 2px var(--abs-selected, var(--pe-selected, #ebf3fc)); }
  .pin.selected .pin-who, .pin.conflict .pin-who { color: #fff; }
  .pin.conflict { border: 2px solid var(--fluent-warningGlyph, #bc4b09); background: var(--abs-brand, var(--pe-brand, #0f6cbd)); color: #fff; box-shadow: 0 0 0 2px var(--abs-selected, var(--pe-selected, #ebf3fc)); }
  .pin .pin-conflict { max-width: 100%; padding: 0 3px; border-radius: 2px; background: #fff; color: #242424; font-size: 10px; font-weight: 650; white-space: normal; text-align: center; }
  .pin.facility, .pin.sibling { background: #eef1f5; color: var(--abs-muted, var(--pe-muted, #616161)); }
  .pin.outside { border-style: dashed; border-color: #b07a00; background: #fff8e6; color: var(--abs-text-secondary, var(--pe-text, #424242)); }
  .pin.outside:hover, .pin.outside.inspected { border-style: solid; box-shadow: 0 0 0 2px #f3dca0; }
  .pin:disabled { cursor: not-allowed; }
  .pin-key { display: flex; flex-wrap: wrap; gap: 4px 12px; margin-top: 8px; font-size: 11px; color: var(--abs-muted, var(--pe-muted, #616161)); }
  .pin-key span { display: inline-flex; align-items: center; gap: 4px; }
  .pin-key i { display: inline-block; width: 12px; height: 12px; border: 1px solid var(--abs-border, var(--pe-border, #d1d1d1)); border-radius: 3px; background: #fff; }
  .pin-key i.selected { border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); background: var(--abs-brand, var(--pe-brand, #0f6cbd)); }
  .pin-key i.conflict { border: 2px solid var(--fluent-warningGlyph, #bc4b09); background: var(--abs-brand, var(--pe-brand, #0f6cbd)); }
  .pin-key i.mine { border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); background: var(--abs-selected, var(--pe-selected, #ebf3fc)); }
  .pin-key i.mineConflict { border: 2px solid var(--fluent-warningGlyph, #bc4b09); background: var(--abs-selected, var(--pe-selected, #ebf3fc)); }
  .pin-key i.onBoardSelected { border-style: dashed; border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); background: var(--abs-selected, var(--pe-selected, #ebf3fc)); }
  .pin-key i.onBoard { border-style: dashed; border-color: var(--abs-brand, var(--pe-brand, #0f6cbd)); background: #fff; }
  .pin-key i.facility, .pin-key i.sibling { background: #eef1f5; }
  .pin-key i.outside { border-style: dashed; border-color: #b07a00; background: #fff8e6; }
</style>
