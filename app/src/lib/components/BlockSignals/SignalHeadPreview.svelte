<script lang="ts">
  /**
   * SignalHeadPreview — one signal head of a type with some lamps lit, drawn as
   * inline SVG (the drawing is `SignalHeadShapes.svelte`). The caller
   * passes the lit lamps from the preview's lamp set.
   */
  import type { SignalLamp, SignalType } from '$lib/api/signaling';
  import SignalHeadShapes from './SignalHeadShapes.svelte';
  import { SIGNAL_HEAD_SIZE } from './trackGeometry';
  import { lampName, lampNamesText, lampsPhrase, signalTypeName } from '$lib/utils/signalTypes';

  let { signalType, lit }: { signalType: SignalType; lit: readonly SignalLamp[] } = $props();

  const box = $derived(SIGNAL_HEAD_SIZE[signalType]);
  const searchlight = $derived(signalType === 'searchlightTwoLed' || signalType === 'searchlightThreeLed');
  /** A searchlight lens lit by both its red and green LEDs looks yellow. */
  const lensLamp = $derived<SignalLamp | undefined>(lit.length > 1 ? 'approach' : lit[0]);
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
  <SignalHeadShapes {signalType} {lit} />
</svg>

<style>
  svg { flex: none; }
</style>
