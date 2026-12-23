<script lang="ts" module>
  /** A message about one facility part. A blocking clash carries its pin so the matching clash warning is not repeated. */
  export interface PartMessage {
    severity: 'blocking' | 'warning';
    text: string;
    clashPin?: { nodeKey: string; output: number };
  }
</script>

<script lang="ts">
  /**
   * FacilityPartMessages — everything a facility editor says about the selected part, in one place
   * and one style: blocking messages first (danger, `role="alert"`), then warning messages, then the
   * part's own facility warnings (the same list the cards show, through FacilityEditorWarnings).
   * It owns the de-duplication: a blocking clash message hides the facility's pin-clash warning for
   * the same pin, so the clash is said once. Used by both wiring steps, under the part's controls.
   */
  import type { ComposedEdit } from '$lib/api/signaling';
  import type { FacilityWarning } from '$lib/layout';
  import { toCanonicalNodeKey } from '$lib/utils/nodeKey';
  import type { PartHolds } from '$lib/utils/facilityWarningParts';
  import AttentionMark from '$lib/components/Attention/AttentionMark.svelte';
  import FacilityEditorWarnings from './FacilityEditorWarnings.svelte';

  let { facilityId, edits, partId, messages = [], select, holds }: {
    facilityId: string;
    edits: ComposedEdit[];
    /** The selected part whose facility warnings to show. */
    partId: string;
    messages?: PartMessage[];
    /** Narrow the part's facility warnings (for example to the selected lamp). */
    select?: (warning: FacilityWarning) => boolean;
    /** Where the editor holds each part's output; see FacilityEditorWarnings. */
    holds?: PartHolds;
  } = $props();

  const blocking = $derived(messages.filter((message) => message.severity === 'blocking'));
  const warnings = $derived(messages.filter((message) => message.severity === 'warning'));
  const repeatsBlockingClash = (warning: FacilityWarning) =>
    warning.kind === 'pinClash' &&
    blocking.some(
      (message) =>
        message.clashPin?.output === warning.pin &&
        toCanonicalNodeKey(message.clashPin.nodeKey) === toCanonicalNodeKey(warning.nodeKey),
    );
</script>

{#each blocking as message (message.text)}
  <div class="part-message blocking" role="alert">{message.text}</div>
{/each}
{#each warnings as message (message.text)}
  <div class="part-message warning">{message.text}<AttentionMark /></div>
{/each}
<FacilityEditorWarnings
  {facilityId}
  {edits}
  show="part"
  {partId}
  {holds}
  select={(warning) => !repeatsBlockingClash(warning) && (select?.(warning) ?? true)}
/>

<style>
  .part-message {
    margin: 8px 0;
    padding: 8px 10px;
    border-left: 3px solid;
    border-radius: 3px;
    font-family: var(--fluent-fontFamily, inherit);
    font-size: var(--fluent-fontSizeBase200, 0.75rem);
  }
  .blocking {
    border-left-color: var(--fluent-dangerBackground, #c42b1c);
    background: #fdf3f2;
    color: var(--fluent-dangerBackgroundHover, #b10e1c);
  }
  .warning {
    border-left-color: var(--fluent-warningGlyph, #bc4b09);
    background: #fff7e6;
    color: var(--fluent-warningGlyph, #bc4b09);
  }
</style>
