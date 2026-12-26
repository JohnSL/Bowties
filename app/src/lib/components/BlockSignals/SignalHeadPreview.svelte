<script lang="ts">
  /**
   * SignalHeadPreview — one signal head of a type with some lamps lit, drawn as
   * inline SVG (geometry and colors from the signaling storyboard). The caller
   * passes the lit lamps from the preview's lamp set.
   */
  import type { SignalLamp, SignalType } from '$lib/api/signaling';
  import { lampName, lampNamesText, lampsPhrase, signalTypeName } from '$lib/utils/signalTypes';

  let { signalType, lit }: { signalType: SignalType; lit: readonly SignalLamp[] } = $props();

  const OFF = '#39414a';
  const AMBER = '#ffdc7e';
  const COLORS: Record<SignalLamp, string> = { stop: '#ef5350', approach: '#ffcf44', clear: '#54c985' };
  const LAMPS: SignalLamp[] = ['stop', 'approach', 'clear'];
  /** Position and color position lights: the angle of a pair of points is the aspect. */
  const ROWS: Record<SignalLamp, Array<[number, number]>> = {
    stop: [[14, 29], [44, 29]],
    approach: [[18.4, 39.6], [39.6, 18.4]],
    clear: [[29, 14], [29, 44]],
  };
  const CAPSULE_Y: Record<SignalLamp, number> = { stop: 17, approach: 34, clear: 51 };

  const searchlight = $derived(signalType === 'searchlightTwoLed' || signalType === 'searchlightThreeLed');
  /** A searchlight lens lit by both its red and green LEDs looks yellow. */
  const lensLamp = $derived<SignalLamp | undefined>(lit.length > 1 ? 'approach' : lit[0]);
  const box = $derived(signalType === 'colorLight' ? [34, 68] : [58, 58]);
  const fill = (lamp: SignalLamp, color: string) => (lit.includes(lamp) ? color : OFF);

  const description = $derived.by(() => {
    if (searchlight) {
      if (!lensLamp) return 'lens off';
      const lens = `${lampName(signalType, lensLamp).toLowerCase()} lens`;
      const together = lit.length > 1 ? ` (${lampNamesText(signalType, lit)} together)` : '';
      return lens + together;
    }
    if (lit.length === 0) return 'all lamps off';
    const center = signalType === 'positionLight' ? ' and center' : '';
    return `${lampsPhrase(signalType, lit)}${center} lit`;
  });
</script>

<svg
  role="img"
  aria-label={`${signalTypeName(signalType)}: ${description}`}
  viewBox={`0 0 ${box[0]} ${box[1]}`}
  width={box[0] * 0.6}
  height={box[1] * 0.6}
>
  {#if signalType === 'colorLight'}
    <rect x="2" y="2" width="30" height="64" rx="15" class="back" />
    {#each LAMPS as lamp (lamp)}
      <circle data-lamp={lamp} cx="17" cy={CAPSULE_Y[lamp]} r="7.5" fill={fill(lamp, COLORS[lamp])} />
    {/each}
  {:else}
    <circle cx="29" cy="29" r="27" class="back" />
    {#if searchlight}
      <circle data-lamp="lens" cx="29" cy="29" r="10" fill={lensLamp ? COLORS[lensLamp] : OFF} />
    {:else}
      {#each LAMPS as lamp (lamp)}
        {#each ROWS[lamp] as [cx, cy]}
          <circle data-lamp={lamp} {cx} {cy} r={signalType === 'positionLight' ? 4.5 : 5.5} fill={fill(lamp, signalType === 'positionLight' ? AMBER : COLORS[lamp])} />
        {/each}
      {/each}
      {#if signalType === 'positionLight'}
        <circle data-lamp="center" cx="29" cy="29" r="4.5" fill={AMBER} />
      {/if}
    {/if}
  {/if}
</svg>

<style>
  svg { flex: none; }
  .back { fill: #15191f; stroke: #737b86; stroke-width: 1.5; }
</style>
