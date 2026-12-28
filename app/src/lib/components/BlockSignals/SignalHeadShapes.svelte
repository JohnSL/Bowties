<script lang="ts">
  /**
   * SignalHeadShapes — the back and lamps of one signal head of a type, as an SVG
   * group for a caller's drawing, in the head's own coordinates (see
   * SIGNAL_HEAD_SIZE in trackGeometry.ts). `lit: null` means there is no appearance to show: nothing
   * is lit, not even the centre lamp of a position light.
   */
  import type { SignalLamp, SignalType } from '$lib/api/signaling';

  let { signalType, lit }: { signalType: SignalType; lit: readonly SignalLamp[] | null } = $props();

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
  const lensLamp = $derived<SignalLamp | undefined>((lit?.length ?? 0) > 1 ? 'approach' : lit?.[0]);
  const fill = (lamp: SignalLamp, color: string) => (lit?.includes(lamp) ? color : OFF);
</script>

<g>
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
        <circle data-lamp="center" cx="29" cy="29" r="4.5" fill={lit === null ? OFF : AMBER} />
      {/if}
    {/if}
  {/if}
</g>

<style>
  .back { fill: #15191f; stroke: #737b86; stroke-width: 1.5; }
</style>
