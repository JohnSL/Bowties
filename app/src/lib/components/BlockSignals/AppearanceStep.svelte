<script lang="ts">
  /**
   * AppearanceStep — page 3 of the Automatic Block Signals editor: what the
   * signals look like. A new facility chooses its signal type; the other
   * settings are shown disabled. Beside them is the head the chosen type shows
   * for each indication.
   */
  import type { SignalType } from '$lib/api/signaling';
  import type { BlockSignalsEditorActions } from '$lib/orchestration/blockSignalsEditorOrchestrator';
  import type { BlockSignalsEditorView } from '$lib/stores/blockSignalsEditor.svelte';
  import { CENTER_LAMP_NOTE, lampNamesLabel, signalTypeName } from '$lib/utils/signalTypes';
  import { INDICATION_LABEL, indicationTone } from './aspectText';
  import SignalHeadPreview from './SignalHeadPreview.svelte';

  let { view, actions }: { view: BlockSignalsEditorView; actions: BlockSignalsEditorActions } = $props();

  const SIGNAL_TYPES: Array<{ type: SignalType; description: string }> = [
    { type: 'searchlightTwoLed', description: 'Red and green LEDs. Approach lights both together.' },
    { type: 'searchlightThreeLed', description: 'Red, yellow and green LEDs, one lit at a time.' },
    { type: 'colorLight', description: 'Separate red, yellow, and green lamps.' },
    { type: 'positionLight', description: 'Rows of lamps; the angle of the row is the aspect.' },
    { type: 'colorPositionLight', description: 'Pairs of colored lamps; color and angle both carry the aspect.' },
  ];
  const LIGHTING: Array<[string, boolean]> = [
    ['Always lit', true],
    ['Lit when a train approaches', false],
  ];
  const signal = $derived(view.preview?.signals[0]);
  /** The chosen type's head in a sentence: "searchlight", "color light". */
  const headName = $derived(signalTypeName(view.settings.signalType).split(',')[0].toLowerCase());
</script>

<div class="step-body">
  <div class="columns appearance-columns">
    <section class="panel subtle" aria-label="Signal type">
      <h3>Settings for all signals</h3>
      <fieldset class="choices">
        <legend class="field-label">Signal type</legend>
        {#each SIGNAL_TYPES as { type, description } (type)}
          {@const chosen = view.settings.signalType === type}
          {@const enabled = view.canChangeSignalType}
          <label class="radio-choice" class:selected={chosen} class:unavailable={!enabled && !chosen}>
            <input type="radio" name="abs-signal-type" checked={chosen} disabled={!enabled} onchange={() => actions.setSignalType(type)} />
            <span><span class="radio-title">{signalTypeName(type)}</span><span class="radio-desc">{description}</span></span>
          </label>
        {/each}
        {#if !view.canChangeSignalType}
          <p class="muted small type-fixed">The signal type is chosen when a facility is created and can't be changed.</p>
        {/if}
      </fieldset>

      <fieldset class="choices">
        <legend class="field-label">Approach lighting</legend>
        <div class="segmented">
          {#each LIGHTING as [label, available]}
            <label class="segment" class:selected={available} class:unavailable={!available}>
              <input type="radio" name="abs-appearance-lighting" checked={available} disabled />{label}
            </label>
          {/each}
        </div>
      </fieldset>

      <div class="overrides">
        <h3>Selected signal only{signal ? ` · ${signal.name}` : ''}</h3>
        <label class="radio-choice unavailable">
          <input type="checkbox" disabled />
          <span><span class="radio-title">Override for this signal</span><span class="radio-desc">For example, a leftover color light among searchlights.</span></span>
        </label>
      </div>
    </section>

    <section class="panel" aria-label="Appearance for each indication">
      <h3>Appearance for each indication{signal ? ` · ${signal.name}` : ''}</h3>
      <p class="muted small">One {headName} head, always lit.</p>
      {#if view.settings.signalType === 'positionLight'}
        <p class="muted small">{CENTER_LAMP_NOTE}</p>
      {/if}
      {#if view.lampSet}
        <table class="abs-table">
          <thead><tr><th scope="col">Indication</th><th scope="col">Mast</th></tr></thead>
          <tbody>
            {#each view.lampSet.appearances as row (row.indication)}
              <tr>
                <td class={`aspect ${indicationTone(row.indication)}`}>{INDICATION_LABEL[row.indication]}</td>
                <td>
                  <span class="mast">
                    <SignalHeadPreview signalType={view.settings.signalType} lit={row.lit} /><span>{lampNamesLabel(view.settings.signalType, row.lit)}</span>
                  </span>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </section>
  </div>
</div>

<style>
  .appearance-columns { grid-template-columns: minmax(300px, .9fr) minmax(0, 1.25fr); margin-top: 0; }
  .overrides { margin-top: 18px; padding-top: 12px; border-top: 1px solid var(--abs-border); }
  .panel > p + table { margin-top: 10px; }
  /* Fixed widths, so the columns stay put when the signal type changes. */
  .abs-table { table-layout: fixed; }
  .abs-table th:first-child { width: 36%; }
  .type-fixed { margin-top: 8px; }
  .mast { display: flex; align-items: center; gap: 10px; }
  .aspect { font-weight: 600; }
  .aspect.stop { color: #c50f1f; }
  .aspect.approach { color: #8a5a00; }
  .aspect.clear { color: #107c10; }
</style>
