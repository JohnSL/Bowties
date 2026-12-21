<script lang="ts">
  /**
   * WiringStep — page 4 of the Automatic Block Signals editor: for the
   * selected signal, the Signal LCC it runs on and the pins driving its red
   * and green lamps, with the problems the last check found. It renders the
   * store's view and emits wiring intents; the check itself is the store's.
   */
  import type { SignalOutputHost } from '$lib/api/signaling';
  import { canonicalizeNodeId } from '$lib/utils/nodeRoster';
  import type { NodeConfigTree } from '$lib/types/nodeTree';
  import { effectiveLayoutStore } from '$lib/layout';
  import { configFocusStore } from '$lib/stores/configFocus.svelte';
  import { resolveSignalOutputOwnerTarget } from '$lib/utils/channelConfigNavigation';
  import type { BlockSignalsEditorView } from '$lib/stores/blockSignalsEditor.svelte';
  import type { BlockSignalsEditorActions } from '$lib/orchestration/blockSignalsEditorOrchestrator';
  import SignalLccPicker from '$lib/components/SignalLcc/SignalLccPicker.svelte';
  import OutsideOwnerRelease from '$lib/components/SignalLcc/OutsideOwnerRelease.svelte';
  import PinGrid, { type PinGridPinView, type PinGridState } from '$lib/components/SignalLcc/PinGrid.svelte';
  import { signalLccName as hostName } from '$lib/components/SignalLcc/signalLccLabel';
  import TrackDiagram from './TrackDiagram.svelte';
  import { occupancyStatus, type BlockOccupancyMap } from './occupancy';
  import { signalOutputOwnerDescription } from '$lib/utils/signalOutputLabels';
  import { SEARCHLIGHT_TYPE_NAME } from './aspectText';
  import { trackInputFor } from './trackInput';
  import { attentionText, issueText, lampOfWarning } from './wiringText';
  import FacilityPartMessages, { type PartMessage } from '$lib/components/Facilities/FacilityPartMessages.svelte';
  import { warnedPartIds, warningsForPart } from '$lib/utils/facilityWarningParts';
  import type { IssueNaming } from '$lib/utils/wiringIssueText';
  import { pinLegend, pinView, type PinHold, type PinViewContext } from '$lib/utils/pinView';

  type Lamp = 'red' | 'green';
  const LAMPS: Array<[Lamp, string]> = [['red', 'Red'], ['green', 'Green']];

  let {
    view,
    actions,
    selectedSignalId = $bindable(null),
    pickerOpen = $bindable(false),
    occupancy,
    nodeTree,
  }: {
    view: BlockSignalsEditorView;
    actions: BlockSignalsEditorActions;
    selectedSignalId?: string | null;
    pickerOpen?: boolean;
    occupancy?: BlockOccupancyMap;
    nodeTree?: (nodeKey: string) => NodeConfigTree | undefined;
  } = $props();

  /** The lamp the user picked to place next; otherwise the first lamp still without a pin. */
  let pickedLamp = $state<Lamp | null>(null);

  const signals = $derived(view.preview?.signals ?? []);
  const signal = $derived(signals.find((candidate) => candidate.signalId === selectedSignalId) ?? signals[0]);
  const wiring = $derived(signal ? view.wiringFor(signal.signalId) : null);
  const host = $derived(view.outputHosts.find((candidate) => candidate.nodeKey === wiring?.nodeKey));
  const pinOf = (lamp: Lamp) => (lamp === 'red' ? wiring?.redOutput : wiring?.greenOutput) ?? null;
  const selectedLamp = $derived<Lamp>(pickedLamp ?? (pinOf('red') === null || pinOf('green') !== null ? 'red' : 'green'));
  const evidenceText = (h: SignalOutputHost): string =>
    h.evidence === 'unavailable'
      ? [`This Signal LCC's configuration hasn't been read yet, so its pins can't be shown.`, h.evidenceDetail].filter(Boolean).join(' ')
      : `This Signal LCC's pins can't be used until its configuration is fixed: ${h.evidenceDetail ?? 'its configuration could not be interpreted.'}`;
  const pinLabel = (ordinal: number) => host?.outputs.find((o) => o.ordinal === ordinal)?.label ?? `#${ordinal}`;

  const attention = $derived(signal ? view.wiringAttentionFor(signal.signalId) : []);
  const nextUnwiredId = $derived(signal ? view.nextAttentionSignalId(signal.signalId) : null);
  /** The signal's blocking messages; an in-use pin carries its pin so the clash warning is not repeated. */
  const partMessages = $derived<PartMessage[]>([
    ...attention.map((item): PartMessage => ({
      severity: 'blocking',
      text: attentionText(item, host?.outputs ?? [], naming),
      clashPin:
        item.kind === 'issue' && item.issue.bindingIssue?.kind === 'signalOutputConflict' && wiring
          ? { nodeKey: wiring.nodeKey, output: item.issue.bindingIssue.output }
          : undefined,
    })),
    ...view.facilityWiringIssues.map((issue): PartMessage => ({ severity: 'blocking', text: issueText(issue, host?.outputs ?? [], naming) })),
  ]);

  /** The facility's warnings about the selected signal (a saved facility only); each lamp and the lamp pane read them. */
  const signalWarnings = $derived(
    signal && view.mode === 'edit' ? warningsForPart(effectiveLayoutStore.facilityWarnings(view.facilityId), signal.signalId) : [],
  );
  /** Signals of the facility with any warning, for the diagram's marker. */
  const warnedSignalIds = $derived(
    view.mode === 'edit'
      ? warnedPartIds(effectiveLayoutStore.facilityWarnings(view.facilityId), signals.map((s) => s.signalId))
      : [],
  );
  const lampWarned = (lamp: Lamp) => signalWarnings.some((warning) => lampOfWarning(warning) === lamp);

  type PinOutput = SignalOutputHost['outputs'][number];

  /** How the pin map and the issue text name the other users of a pin: signals by name, this facility's own by the signal. */
  const naming: IssueNaming = $derived({
    facilityId: view.facilityId,
    partName: (claimant) => effectiveLayoutStore.claimantPartName(claimant),
    nameOwn: (claimant) => (claimant.facility?.facilityId === view.facilityId ? effectiveLayoutStore.claimantPartName(claimant) : null),
  });

  /** The other signal in this edit that holds this pin on the chosen node. */
  const siblingOf = (output: PinOutput) =>
    wiring && signal ? view.pinHolder(signal.signalId, wiring.nodeKey, output.ordinal) : null;

  const lampName = (output: PinOutput) => LAMPS.find(([lamp]) => pinOf(lamp) === output.ordinal)?.[1] ?? '';
  const lampOf = (output: PinOutput): Lamp | null => LAMPS.find(([lamp]) => pinOf(lamp) === output.ordinal)?.[0] ?? null;
  /** A pin this signal chose that something outside Bowties still holds. */
  const heldOutside = (output: PinOutput) => lampOf(output) !== null && !!output.claimants?.length && !output.claimants[0].facility;

  /** What this edit holds on a pin: the selected lamp, the signal's other lamp, or another signal's lamp. */
  function heldBy(ordinal: number): PinHold | null {
    const output = host?.outputs.find((candidate) => candidate.ordinal === ordinal);
    if (!output) return null;
    if (ordinal === pinOf(selectedLamp)) return { kind: 'selected', who: lampName(output) };
    if (ordinal === wiring?.redOutput || ordinal === wiring?.greenOutput) return { kind: 'ownOther', who: lampName(output) };
    const holder = siblingOf(output);
    return holder ? { kind: 'sibling', who: `${holder.name} · ${holder.lamp === 'red' ? 'Red' : 'Green'}` } : null;
  }

  const pinContext = $derived<PinViewContext>({ ...naming, partNoun: 'signal', held: heldBy });

  /** The pin's claimants as the pin map sees them: an outside holder of a chosen lamp's pin alone is released, not a conflict. */
  const viewClaimants = (output: PinOutput) => (heldOutside(output) && output.claimants!.length === 1 ? [] : (output.claimants ?? []));

  const PIN_LEGEND = pinLegend('signal', true);

  /** What the shared pin grid shows for one pin of the chosen node. */
  function pinViewOf(ordinal: number): PinGridPinView {
    const output = host?.outputs.find((candidate) => candidate.ordinal === ordinal);
    if (!output) return { state: 'free', who: '', ariaLabel: `#${ordinal}`, disabled: true };
    const result = pinView({ output: ordinal, label: output.label, claimants: viewClaimants(output) }, pinContext);
    const outside = heldOutside(output) && result.state !== 'conflict';
    const owned = result.state === 'outside' || heldOutside(output);
    return {
      ...result,
      ariaLabel: outside
        ? `${output.label}: ${lampName(output)}, held by ${output.owner} outside Bowties. Show details`
        : result.state === 'outside' ? `${result.ariaLabel}. Show details` : result.ariaLabel,
      mark: outside,
      inspected: owned && output.owner === inspected?.owner,
      dataOwner: owned ? (output.owner ?? undefined) : undefined,
    };
  }

  function pinClick(ordinal: number): void {
    const output = host?.outputs.find((candidate) => candidate.ordinal === ordinal);
    if (output) pinClicked(output, pinViewOf(ordinal).state);
  }

  /** Owner whose details card is open, when it still exists on the chosen node. */
  let inspectedOwner = $state<string | null>(null);
  $effect(() => {
    signal?.signalId;
    host?.nodeKey;
    inspectedOwner = null;
  });
  const inspected = $derived.by(() => {
    if (!host || inspectedOwner === null) return null;
    const pins = host.outputs.filter((output) => !output.claimants?.[0]?.facility && output.owner === inspectedOwner);
    if (pins.length === 0) return null;
    const tree = nodeTree?.(host.nodeKey);
    const nodeKey = canonicalizeNodeId(host.nodeKey);
    const logic = view.preview?.outsideOwners?.find(
      (entry) => entry.owner === inspectedOwner && canonicalizeNodeId(entry.nodeKey) === nodeKey,
    );
    return {
      owner: inspectedOwner,
      nodeKey: host.nodeKey,
      isMast: inspectedOwner.startsWith('Mast '),
      matchedLogic: logic?.matchedLogic ?? [],
      keptLogic: logic?.keptLogic ?? [],
      pins,
      description: signalOutputOwnerDescription(tree, inspectedOwner),
      target: resolveSignalOutputOwnerTarget(tree, inspectedOwner),
    };
  });

  let pinGrid = $state<HTMLElement | null>(null);
  const logicList = (numbers: number[]) => numbers.map((n) => `Logic ${n}`).join(', ');

  /** Release the inspected owner and put the lamp on the clicked pin: its own lamp, else the selected one. */
  function releaseAndUse(card: NonNullable<typeof inspected>, ordinal: number): void {
    if (!signal) return;
    void actions.releaseAndPlaceOutput(signal.signalId, inspectedLamp ?? selectedLamp, { nodeKey: card.nodeKey, owner: card.owner }, ordinal);
    pickedLamp = null;
    inspectedOwner = null;
  }

  /** Close the details card and return focus to the first pin of its owner. */
  function closeCard(): void {
    const owner = inspectedOwner;
    inspectedOwner = null;
    if (owner === null) return;
    const pin = [...(pinGrid?.querySelectorAll<HTMLButtonElement>('button[data-owner]') ?? [])]
      .find((button) => button.dataset.owner === owner);
    pin?.focus();
  }

  /** The pin the user clicked to open the card; the lamp goes there when the release is confirmed. */
  let inspectedPin = $state<number | null>(null);
  /** The lamp already on the clicked pin, when it is one this signal chose; otherwise null. */
  let inspectedLamp = $state<Lamp | null>(null);

  function pinClicked(output: PinOutput, state: PinGridState): void {
    if (state === 'sibling') return;
    if (state === 'outside' || heldOutside(output)) {
      inspectedOwner = inspectedOwner === output.owner ? null : output.owner;
      inspectedPin = output.ordinal;
      inspectedLamp = lampOf(output);
    }
    else seatPin(output.ordinal);
  }

  /** The selected lamp's click on a pin: the store places, clears or swaps. */
  function seatPin(ordinal: number): void {
    if (!signal) return;
    void actions.placeLamp(signal.signalId, selectedLamp, ordinal);
    pickedLamp = null;
  }

  function chooseHost(nodeKey: string): void {
    if (signal) void actions.chooseWiringNode(signal.signalId, nodeKey);
    pickedLamp = null;
  }
</script>

<div class="step-body">
  <div class="step-top">
    <div class="wiring-head">
      <span class="field-label">Select a signal to configure</span>
      <span class="muted small">{occupancyStatus(occupancy, view.blocks.map((block) => block.blockId))}</span>
    </div>
    <TrackDiagram
      input={trackInputFor(
        { blocks: view.blocks, direction: view.direction, movements: view.movements, entranceEnd: view.entranceEnd, exitEnd: view.exitEnd, signals, shapes: view.turnoutShapes },
        'signals',
        { selectedSignalId: signal?.signalId ?? null, issueCounts: view.wiringAttentionCounts, warnedSignalIds },
      )}
      {occupancy}
      onSelectSignal={(signalId) => (selectedSignalId = signalId)}
    />
    {#if signal}
      <div class="wiring-title">
        <h3 class="selected-heading">{signal.name}{#if signalWarnings.length > 0} <span class="lamp-warn" aria-hidden="true">⚠</span><span class="visually-hidden">, has a warning</span>{/if}</h3>
        <span class="wiring-progress">{view.wiredCount} of {view.signalCount} signals wired</span>
        <button type="button" class="btn" disabled={nextUnwiredId === null} onclick={() => { if (nextUnwiredId !== null) selectedSignalId = nextUnwiredId; }}>Next unwired signal ▶</button>
      </div>
      <div role="group" aria-label="Signal LCC for the selected signal">
        <SignalLccPicker
          nodeKeys={view.outputHosts.map((h) => h.nodeKey)}
          selected={wiring?.nodeKey ?? null}
          label="Runs on"
          onChoose={chooseHost}
          bind:open={pickerOpen}
        />
      </div>
    {/if}
  </div>

  {#if signal}
    <div class="columns wiring-columns">
      <section class="panel" aria-label="Lamps">
        <h3>Lamps</h3>
        <div class="head-card">
          <h4>Head 1 · {SEARCHLIGHT_TYPE_NAME}</h4>
          {#each LAMPS as [lamp, title] (lamp)}
            {@const pin = pinOf(lamp)}
            {@const pinText = pin === null ? 'No pin' : pinLabel(pin)}
            <div class="lamp-row" class:active={selectedLamp === lamp}>
              <button
                type="button"
                class="lamp-pick"
                aria-pressed={selectedLamp === lamp}
                aria-label={`${title} lamp: ${pinText}${lampWarned(lamp) ? ', has a warning' : ''}`}
                disabled={!host}
                onclick={() => (pickedLamp = lamp)}
              >
                <span>{title}{#if lampWarned(lamp)} <span class="lamp-warn" aria-hidden="true">⚠</span>{/if}</span>
                <span class="lamp-pin" class:none={pin === null}>{pinText}</span>
              </button>
            </div>
          {/each}
        </div>
        {#if partMessages.length > 0 || signalWarnings.length > 0}
          <div class="part-messages">
            <FacilityPartMessages
              facilityId={view.facilityId}
              edits={view.checkEdits}
              partId={signal.signalId}
              messages={partMessages}
              select={(warning) => lampOfWarning(warning) === null || lampOfWarning(warning) === selectedLamp}
            />
          </div>
        {/if}
        <label class="radio-choice unavailable">
          <input type="checkbox" disabled />
          <span><span class="radio-title">Customize lamps</span></span>
        </label>
      </section>

      <section class="panel" aria-label="Pins">
        {#if host}
          <h3>Pins on {hostName(host.nodeKey)}</h3>
          {#if host.evidence !== 'complete'}
            <p class="muted evidence-note">{evidenceText(host)}</p>
          {:else}
          <PinGrid
            outputs={host.outputs}
            pinView={pinViewOf}
            onPinClick={pinClick}
            legend={PIN_LEGEND}
            ariaLabel={`Pins on ${hostName(host.nodeKey)}`}
            bind:element={pinGrid}
          />
          {#if inspected}
            {@const card = inspected}
            {@const target = card.target}
            <OutsideOwnerRelease
              owner={card.owner}
              description={card.description}
              details={[
                `${card.isMast ? 'Rule to Aspect' : 'Direct Lamp Control row'} · drives ${card.pins.map((pin) => pin.label).join(', ')}`,
                ...(card.isMast && card.matchedLogic.length > 0 ? [`Aspects set by ${logicList(card.matchedLogic)}`] : []),
                `Configured on ${hostName(host.nodeKey)} outside Bowties, for example by hand, by another tool, or in earlier testing.`,
              ]}
              pinLabels={card.pins.map((pin) => pin.label)}
              resets={[card.owner, ...card.matchedLogic.filter((n) => !card.keptLogic.includes(n)).map((n) => `Logic ${n}`)]}
              keptLogic={card.keptLogic}
              mentionsOtherSenders={card.isMast}
              releaseLabel={inspectedLamp
                ? `Release ${card.owner}`
                : `Release and put ${selectedLamp === 'red' ? 'Red' : 'Green'} on ${pinLabel(inspectedPin ?? card.pins[0].ordinal)}`}
              onRelease={() => releaseAndUse(card, inspectedPin ?? card.pins[0].ordinal)}
              onClose={closeCard}
              onShowInConfiguration={target
                ? () => configFocusStore.focusConfigField(target.nodeId, target.elementPath)
                : undefined}
            />
          {/if}
          {/if}
        {:else}
          <h3>Pins</h3>
          <p class="muted">Choose a Signal LCC to see its pins.</p>
        {/if}
      </section>
    </div>
  {/if}
</div>

<style>
  .wiring-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .wiring-head .field-label { margin: 0; }
  .selected-heading { margin: 10px 0 6px; }
  .evidence-note { margin: 0; }
  .wiring-title { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 12px; margin-bottom: 12px; }
  .wiring-title .selected-heading { margin: 0; }
  .wiring-progress { margin-left: auto; color: var(--text-muted, #666); font-size: 12px; }
  .wiring-columns { grid-template-columns: minmax(260px, .8fr) minmax(0, 1.4fr); }
  .head-card { margin-bottom: 10px; padding: 10px 12px; border: 1px solid var(--abs-border); border-radius: 6px; }
  .head-card h4 { margin: 0; font-size: 13px; }
  .lamp-row { margin-top: 6px; }
  .lamp-pick {
    display: flex; justify-content: space-between; gap: 8px; width: 100%; padding: 5px 8px;
    border: 1px solid var(--abs-border); border-radius: 4px; background: #fff; color: var(--abs-text);
    font: inherit; font-size: 12px; text-align: left; cursor: pointer;
  }
  .lamp-pick:hover:not(:disabled) { border-color: var(--abs-brand); }
  .lamp-pick:disabled { cursor: default; }
  .lamp-row.active .lamp-pick { border: 2px solid var(--abs-brand); padding: 4px 7px; background: var(--abs-selected); font-weight: 650; }
  .lamp-warn { color: var(--fluent-warningGlyph, #bc4b09); font-weight: 700; }
  .part-messages { margin: 10px 0; }
  .lamp-pin { color: var(--abs-muted); font-weight: 400; }
  .lamp-pin.none { font-style: italic; }
</style>
