<script lang="ts">
  /**
   * WiringStep — page 2 of the Panel editor: pick a block, then its lamp's
   * board and pin. Pin meaning (free / this block / other block / outside /
   * facility) is mapped here onto the shared PinGrid states; what a click does
   * is decided by the orchestrator.
   */
  import type { PanelEditorView } from './panelEditorView';
  import type { PanelEditorActions } from '$lib/orchestration/panelEditorOrchestrator';
  import type { PanelWiringPin, PinOwner } from '$lib/api/panels';
  import { conflictSubLabel, joinClaimantNames } from '$lib/utils/pinClaimants';
  import { effectiveLayoutStore } from '$lib/layout';
  import { facilityWarningText } from '$lib/utils/facilityWarningText';
  import { warnedPartIds } from '$lib/utils/facilityWarningParts';
  import { toCanonicalNodeKey } from '$lib/utils/nodeKey';
  import FacilityEditorWarnings from '$lib/components/Facilities/FacilityEditorWarnings.svelte';
  import { signalLccName as boardName } from '$lib/components/SignalLcc/signalLccLabel';
  import SignalLccPicker from '$lib/components/SignalLcc/SignalLccPicker.svelte';
  import OutsideOwnerRelease from '$lib/components/SignalLcc/OutsideOwnerRelease.svelte';
  import PinGrid, { type PinGridPinView, type PinGridState } from '$lib/components/SignalLcc/PinGrid.svelte';

  let { view, actions }: { view: PanelEditorView; actions: PanelEditorActions } = $props();

  const selected = $derived(view.entries.find((entry) => entry.entryId === view.selectedEntryId));
  const board = $derived(view.boards.find((candidate) => candidate.nodeKey === view.boardNodeKey));
  const wiredCount = $derived(view.entries.filter((entry) => entry.lamp).length);
  const pinLabel = (nodeKey: string, output: number) =>
    view.boards.find((candidate) => candidate.nodeKey === nodeKey)?.pins.find((pin) => pin.output === output)?.label ?? '';

  /** The facility's warnings (one list, read through the facade), and the blocks that have any. */
  const warnings = $derived(effectiveLayoutStore.facilityWarnings(view.facilityId));
  const warnedEntryIds = $derived(new Set(warnedPartIds(warnings, view.entries.map((entry) => entry.entryId))));
  /** The saved pin clash on this block's pin, which names the other user in the shared wording. */
  const clashAt = (entryId: string, nodeKey: string, output: number) =>
    warnings.find(
      (warning) =>
        warning.kind === 'pinClash' && warning.entryId === entryId && warning.pin === output &&
        toCanonicalNodeKey(warning.nodeKey) === toCanonicalNodeKey(nodeKey),
    );

  const PIN_LEGEND: Array<{ state: PinGridState; text: string }> = [
    { state: 'free', text: 'Free' },
    { state: 'selected', text: 'This block' },
    { state: 'conflict', text: 'Selected · in conflict' },
    { state: 'sibling', text: 'Used by another block on this panel' },
    { state: 'outside', text: 'Used outside Bowties' },
    { state: 'facility', text: 'Used by Bowties elsewhere' },
  ];

  const claimantName = (owner: PinOwner): string =>
    owner.kind === 'outside' ? owner.description : owner.kind === 'free' ? '' : owner.name;

  /** Everyone else the board says holds this pin: its claimants other than this panel itself. */
  const otherClaimants = (pin: PanelWiringPin): string[] =>
    [pin.owner, ...(pin.alsoUsedBy ?? [])]
      .filter((claimant) => !(claimant.kind === 'panel' && claimant.facilityId === view.facilityId))
      .map(claimantName)
      .filter(Boolean);

  /** The holder of a pin within this editor session, then the saved owner from the facts. */
  function describe(pin: PanelWiringPin): { state: PinGridState; who: string; subLabel?: string; own?: boolean } {
    const holder = board ? view.entryHolding(board.nodeKey, pin.output) : undefined;
    if (holder) {
      if (holder.entryId !== selected?.entryId) return { state: 'sibling', who: holder.blockName };
      const others = otherClaimants(pin);
      const clash = board ? clashAt(holder.entryId, board.nodeKey, pin.output) : undefined;
      const names = clash?.kind === 'pinClash' ? [clash.claimant] : others;
      return others.length > 0
        ? { state: 'conflict', who: 'This block', subLabel: conflictSubLabel(names), own: true }
        : { state: 'selected', who: 'This block' };
    }
    const { owner } = pin;
    if (pin.alsoUsedBy?.length) {
      return { state: 'facility', who: joinClaimantNames([owner, ...pin.alsoUsedBy].map(claimantName)) };
    }
    switch (owner.kind) {
      case 'outside': return { state: 'outside', who: `Outside Bowties · “${owner.description}”` };
      case 'facility': return { state: 'facility', who: owner.name };
      case 'panel': return owner.facilityId === view.facilityId ? { state: 'free', who: 'Free' } : { state: 'facility', who: owner.name };
      default: return { state: 'free', who: 'Free' };
    }
  }

  /**
   * A lamp's blocking message. A pin clash the layout facade knows by name replaces the core's
   * generic "another facility or mast" text, so the other user is named once, in the shared wording.
   */
  function issueText(issue: { code: string; entryId: string; detail: string }): string {
    if (issue.code !== 'pinOwnedElsewhere') return issue.detail;
    const clash = warnings.find((warning) => warning.kind === 'pinClash' && warning.entryId === issue.entryId);
    return clash ? facilityWarningText(clash) : issue.detail;
  }
  /** The block's blocking issue already states its pin clash, so the list does not say it again. */
  const blockedByClash = $derived(
    !!selected && view.issuesFor(selected.entryId).some((issue) => issue.code === 'pinOwnedElsewhere'),
  );
  const pending = $derived(view.pendingRelease);
  const pendingPinLabel = $derived(pending ? pinLabel(pending.nodeKey, pending.output) : '');

  function pinSummary(pin: PanelWiringPin, info: ReturnType<typeof describe>): string {
    if (info.state === 'conflict') return `${info.who}, in conflict: ${info.subLabel?.replace(/^Also/, 'also')}`;
    return !info.own && (info.state === 'sibling' || pin.alsoUsedBy?.length) ? `Used by ${info.who}` : info.who;
  }

  function pinView(output: number): PinGridPinView {
    const pin = board?.pins.find((candidate) => candidate.output === output);
    if (!pin) return { state: 'free', who: '', ariaLabel: `#${output}`, disabled: true };
    const info = describe(pin);
    return {
      ...info,
      ariaLabel: `${pin.label}: ${pinSummary(pin, info)}`,
      disabled: !info.own && (info.state === 'facility' || info.state === 'sibling'),
    };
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
                  <span class="chip attn"><span aria-hidden="true">⚠</span> warning</span>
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
            {pinView}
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
        {#each view.issuesFor(selected.entryId) as issue (issue.detail)}
          <div class="note error" role="alert">{issueText(issue)}</div>
        {/each}
        <FacilityEditorWarnings
          facilityId={view.facilityId}
          edits={view.checkEdits}
          show="part"
          partId={selected.entryId}
          select={(warning) => !(warning.kind === 'pinClash' && blockedByClash)}
        />
        {#each view.releaseIssues as issue (issue.detail)}
          <div class="note error" role="alert">{issue.detail}</div>
        {/each}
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
