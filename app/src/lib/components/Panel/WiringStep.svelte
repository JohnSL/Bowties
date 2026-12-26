<script lang="ts">
  /**
   * WiringStep — page 2 of the Panel editor: pick a block, then its lamp's
   * board and pin. Pin meaning (free / this block / other block / outside /
   * facility) is mapped here onto the shared PinGrid states; what a click does
   * is decided by the orchestrator.
   */
  import AttentionMark from '$lib/components/Attention/AttentionMark.svelte';
  import type { PanelEditorView } from './panelEditorView';
  import type { PanelEditorActions } from '$lib/orchestration/panelEditorOrchestrator';
  import { pinLegend, pinView, type PinHold, type PinViewContext } from '$lib/utils/pinView';
  import { pinOwnedElsewhereText } from '$lib/utils/wiringIssueText';
  import { effectiveLayoutStore } from '$lib/layout';
  import { warnedPartIds, withoutResolvedByEdit, type PartHolds } from '$lib/utils/facilityWarningParts';
  import { toCanonicalNodeKey } from '$lib/utils/nodeKey';
  import FacilityPartMessages, { type PartMessage } from '$lib/components/Facilities/FacilityPartMessages.svelte';
  import { signalLccName as boardName } from '$lib/components/SignalLcc/signalLccLabel';
  import SignalLccPicker from '$lib/components/SignalLcc/SignalLccPicker.svelte';
  import OutsideOwnerRelease from '$lib/components/SignalLcc/OutsideOwnerRelease.svelte';
  import PinGrid, { type PinGridPinView } from '$lib/components/SignalLcc/PinGrid.svelte';

  let { view, actions }: { view: PanelEditorView; actions: PanelEditorActions } = $props();

  const selected = $derived(view.entries.find((entry) => entry.entryId === view.selectedEntryId));
  const board = $derived(view.boards.find((candidate) => candidate.nodeKey === view.boardNodeKey));
  const wiredCount = $derived(view.entries.filter((entry) => entry.lamp).length);
  const pinLabel = (nodeKey: string, output: number) =>
    view.boards.find((candidate) => candidate.nodeKey === nodeKey)?.pins.find((pin) => pin.output === output)?.label ?? '';

  /** The facility's warnings (one list, read through the facade), and the blocks that have any. */
  const holds = $derived<PartHolds>(
    new Map(view.entries.flatMap((entry) => (entry.lamp ? [[entry.entryId, entry.lamp] as const] : []))),
  );
  const warnings = $derived(withoutResolvedByEdit(effectiveLayoutStore.facilityWarnings(view.facilityId), holds));
  const warnedEntryIds = $derived(new Set(warnedPartIds(warnings, view.entries.map((entry) => entry.entryId))));
  const PIN_LEGEND = pinLegend('block', false);

  /** What the edit holds on a pin: this block's own, or another block's. */
  function heldBy(output: number): PinHold | null {
    const holder = board ? view.entryHolding(board.nodeKey, output) : undefined;
    if (!holder) return null;
    return holder.entryId === selected?.entryId ? { kind: 'selected', who: 'This block' } : { kind: 'sibling', who: holder.blockName };
  }

  const pinContext = $derived<PinViewContext>({
    facilityId: view.facilityId,
    partNoun: 'block',
    partName: (claimant) => effectiveLayoutStore.claimantPartName(claimant),
    signalType: (claimant) => effectiveLayoutStore.claimantSignalType(claimant),
    held: heldBy,
  });

  /**
   * A lamp's blocking message. A pin owned elsewhere names the other users the board reports, in the
   * shared wording, in place of the core's generic "another facility or mast" text.
   */
  function issueText(issue: { code: string; entryId: string; nodeKey: string; output: number; detail: string }): string {
    if (issue.code !== 'pinOwnedElsewhere') return issue.detail;
    const pin = view.boards
      .find((candidate) => toCanonicalNodeKey(candidate.nodeKey) === toCanonicalNodeKey(issue.nodeKey))
      ?.pins.find((candidate) => candidate.output === issue.output);
    return pinOwnedElsewhereText(pin?.label ?? `#${issue.output}`, pin?.claimants ?? [], pinContext, issue.detail);
  }
  /** The selected block's blocking messages: its check issues (a clash carries its pin) and the release issues. */
  const partMessages = $derived<PartMessage[]>([
    ...(selected ? view.issuesFor(selected.entryId) : []).map((issue): PartMessage => ({
      severity: 'blocking',
      text: issueText(issue),
      clashPin: issue.code === 'pinOwnedElsewhere' ? { nodeKey: issue.nodeKey, output: issue.output } : undefined,
    })),
    ...view.releaseIssues.map((issue): PartMessage => ({ severity: 'blocking', text: issue.detail })),
  ]);
  const pending = $derived(view.pendingRelease);
  const pendingPinLabel = $derived(pending ? pinLabel(pending.nodeKey, pending.output) : '');

  function pinViewOf(output: number): PinGridPinView {
    const pin = board?.pins.find((candidate) => candidate.output === output);
    if (!pin) return { state: 'free', who: '', ariaLabel: `#${output}`, disabled: true };
    return pinView(pin, pinContext);
  }
</script>

<div class="toolbar">
  <span class="field-label" id="lit-when-label">Lamps are lit when the block is</span>
  <div class="segmented" role="radiogroup" aria-labelledby="lit-when-label">
    <label class="segment" class:selected={view.litWhen === 'occupied'}><input type="radio" name="lit-when" checked={view.litWhen === 'occupied'} onchange={() => actions.setLitWhen('occupied')} />Occupied</label>
    <label class="segment" class:selected={view.litWhen === 'clear'}><input type="radio" name="lit-when" checked={view.litWhen === 'clear'} onchange={() => actions.setLitWhen('clear')} />Clear</label>
  </div>
</div>

<div class="panes">
  <section class="pane" aria-label="Blocks">
    <div class="pane-head">
      <span>Blocks</span>
      <span class="chip">{view.entries.length ? `${wiredCount} of ${view.entries.length} wired` : 'none'}</span>
    </div>
    <div class="pane-body">
      {#if view.entries.length === 0}
        <div class="empty"><strong>No blocks to wire</strong><span>Add blocks on the Blocks step first.</span></div>
      {:else}
        <div class="list" role="listbox" aria-label="Panel blocks">
          {#each view.entries as entry (entry.entryId)}
            <div
              class="list-item selectable"
              class:selected={entry.entryId === view.selectedEntryId}
              role="option"
              aria-selected={entry.entryId === view.selectedEntryId}
              tabindex="0"
              onclick={() => actions.selectEntry(entry.entryId)}
              onkeydown={(event) => {
                if (event.key === 'Enter' || event.key === ' ') {
                  event.preventDefault();
                  actions.selectEntry(entry.entryId);
                }
              }}
            >
              <span class="lamp" class:none={!entry.lamp}></span>
              <div class="grow">
                <div class="name">{entry.blockName}</div>
                <div class="meta">
                  {entry.lamp ? `${boardName(entry.lamp.nodeKey)} · ${pinLabel(entry.lamp.nodeKey, entry.lamp.output)}` : 'No lamp yet'}{entry.litWhen ? ` · lit when ${entry.litWhen}` : ''}
                </div>
              </div>
              {#if view.issuesFor(entry.entryId).length > 0}
                <span class="chip attn">blocked</span>
              {:else}
                {#if warnedEntryIds.has(entry.entryId)}
                  <span class="chip attn">warning<AttentionMark size={12} /></span>
                {/if}
                {#if entry.lamp}
                  <span class="chip wired">wired</span>
                {:else}
                  <span class="chip attn">needs a lamp</span>
                {/if}
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </section>

  <section class="pane" aria-label="Lamp">
    <div class="pane-head"><span>{selected ? `Lamp for ${selected.blockName}` : 'Lamp'}</span></div>
    <div class="pane-body">
      {#if !selected}
        {#if view.entries.length > 0}
          <div class="empty"><strong>Choose a block</strong><span>Pick a block on the left to choose its lamp's board and pin.</span></div>
        {/if}
      {:else}
        <SignalLccPicker
          nodeKeys={view.boards.map((candidate) => candidate.nodeKey)}
          selected={view.boardNodeKey ?? null}
          label="Board"
          onChoose={(nodeKey) => actions.chooseBoard(nodeKey)}
        />
        <div>
          <div class="field-label">Pin</div>
          <PinGrid
            outputs={(board?.pins ?? []).map((pin) => ({ ordinal: pin.output, label: pin.label }))}
            pinView={pinViewOf}
            onPinClick={(output) => board && actions.pinClick(board.nodeKey, output)}
            legend={PIN_LEGEND}
            ariaLabel={`Pins on ${board ? boardName(board.nodeKey) : 'board'}`}
          />
        </div>
        {#if pending}
          <OutsideOwnerRelease
            owner={pending.owner.owner}
            description={pending.description}
            pinLabels={[pendingPinLabel]}
            releaseLabel={`Release ${pending.owner.owner} and use ${pendingPinLabel}`}
            onRelease={() => void actions.confirmRelease()}
          />
        {/if}
        <FacilityPartMessages
          facilityId={view.facilityId}
          edits={view.checkEdits}
          partId={selected.entryId}
          {holds}
          messages={partMessages}
        />
        {#if view.message}
          <div class={`note ${view.message.kind}`} role="status">{view.message.text}</div>
        {/if}
        <div>
          <div class="field-label">Lit when</div>
          <div class="segmented" role="radiogroup" aria-label="Lit when">
            <label class="segment" class:selected={!selected.litWhen}><input type="radio" name="lit-when-block" checked={!selected.litWhen} onchange={() => actions.setEntryLitWhen(selected.entryId, undefined)} />Panel default ({view.litWhen})</label>
            <label class="segment" class:selected={selected.litWhen === 'occupied'}><input type="radio" name="lit-when-block" checked={selected.litWhen === 'occupied'} onchange={() => actions.setEntryLitWhen(selected.entryId, 'occupied')} />Occupied</label>
            <label class="segment" class:selected={selected.litWhen === 'clear'}><input type="radio" name="lit-when-block" checked={selected.litWhen === 'clear'} onchange={() => actions.setEntryLitWhen(selected.entryId, 'clear')} />Clear</label>
          </div>
        </div>
      {/if}
    </div>
  </section>
</div>
