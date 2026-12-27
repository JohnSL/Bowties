<script lang="ts">
  /**
   * The aspect (or why there is none) of each signal, as text under the track diagram.
   * An aspect is what the Signal LCC has selected, not proof of what the lamps show (FR-015).
   */
  import { channelStateLabel, type ChannelState } from '$lib/utils/channelState';

  const TITLE = 'Aspects selected by the Signal LCC';

  let {
    signals,
  }: {
    signals: ReadonlyArray<{ signalId: string; name: string; state: ChannelState }>;
  } = $props();
</script>

<div class="signal-aspects">
  <span class="title">{TITLE}</span>
  <ul aria-label={TITLE}>
    {#each signals as signal (signal.signalId)}
      <li>{signal.name}: {channelStateLabel(signal.state)}</li>
    {/each}
  </ul>
</div>

<style>
  .signal-aspects {
    font-size: 0.75rem;
    color: var(--text-primary, #242424);
  }
  .title {
    font-size: 0.6875rem;
    color: var(--text-muted, #616161);
  }
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 0.125rem 1rem;
    margin: 0.125rem 0 0;
    padding: 0;
    list-style: none;
  }
</style>
