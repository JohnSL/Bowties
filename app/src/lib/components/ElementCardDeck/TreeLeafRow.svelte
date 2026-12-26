<script lang="ts">
  import {
    pendingChangesView,
    pendingFindPersistedConfigChange,
    pendingRevertToBaseline,
    fieldChangeLayers,
    configRevert,
    configVisibleValue,
    layoutSession,
    catalogGetDisplayName,
    effectiveLayoutStore,
    buildElementSelection,
  } from '$lib/layout';

  /**
   * TreeLeafRow — renders a single leaf node from the unified tree.
   *
   * Horizontal layout: label (fixed width) + value + inline description.
   * Descriptions visible by default; truncated at ~100 chars with expand.
   * Maps enum values to labels via `constraints.mapEntries`.
   * Event IDs in monospace dotted hex, "(not set)" for all-zeros.
   *
   * Editable fields write drafts to `configChangesStore`; the Save records them
   * as Pending Changes. Write results live on the Pending Change rows.
   */
  import type { LeafConfigNode, TreeConfigValue, TreeMapEntry } from '$lib/types/nodeTree';
  import type { BowtieCard } from '$lib/api/tauri';
  import { triggerAction } from '$lib/api/config';
  import { refreshConnectorCompatibilityWarnings } from '$lib/orchestration/connectorSelectionOrchestrator';
  import { restoreMismatch } from '$lib/orchestration/mismatchResolutionOrchestrator';
  import { nodeRereadStore } from '$lib/stores/nodeReread.svelte';
  import { REREAD_IN_PROGRESS_MESSAGE } from '$lib/utils/rereadEligibility';
  import Button from '$lib/components/Dialog/Button.svelte';
  import { bowtieFocusStore } from '$lib/stores/bowtieFocus.svelte';

  import { configFocusStore } from '$lib/stores/configFocus.svelte';
  import { layoutOpenInProgress } from '$lib/stores/layoutOpenLifecycle';

  import { configEditor } from '$lib/stores/configEditor.svelte';

  import { syncReviewRequestStore } from '$lib/stores/syncReviewRequest.svelte';
  import { editKeyForLeaf } from '$lib/utils/editKey';
  import { EMPTY_TEXT, formatTreeConfigValue } from '$lib/utils/formatters';
  import { parseEventIdHex, formatEventIdHex, canonicalEventIdHex } from '$lib/utils/serialize';
  import {
    parseOfflineStoredValueForLeaf,
    treeConfigValueToOfflineString,
  } from '$lib/utils/treeConfigValuePersistence';
  import {
    resolveConnectorCompatibilityMessage,
    resolveLeafNotWrittenMessage,
    resolveLeafSelectViewState,
  } from '$lib/utils/treeLeafViewState';
  import { isPlaceholderEventId } from '$lib/utils/eventIds';
  import { isPlaceholderInput } from '$lib/utils/nodeKey';
  import { connectionRequestStore } from '$lib/stores/connectionRequest.svelte';
  import type { ConnectorConstraintState } from '$lib/utils/connectorConstraints';

  import { untrack } from 'svelte';

  let {
    leaf,
    depth = 0,
    usedIn = undefined,
    nodeId = '',
    segmentOrigin = 0,
    segmentName = '',
    isNodeOffline = false,
    connectorConstraintState = null,
  }: {
    leaf: LeafConfigNode;
    depth?: number;
    usedIn?: BowtieCard;
    nodeId?: string;
    /** Segment origin address — for per-segment save queries in SaveControls */
    segmentOrigin?: number;
    /** Segment display name — for progress labels in SaveControls */
    segmentName?: string;
    /** When true, all editable inputs are disabled (node is offline per FR-007, T050) */
    isNodeOffline?: boolean;
    connectorConstraintState?: ConnectorConstraintState | null;
  } = $props();

  const DESC_TRUNCATE_THRESHOLD = 120;
  const DESC_TRUNCATE_AT = 100;

  /** JMRI/OpenLCB CDI string convention: size <= 64 is single-line, size > 64 is multiline. */
  const STRING_MULTILINE_THRESHOLD = 64;

  // ── Local state ────────────────────────────────────────────────────────────

  let rowEl: HTMLDivElement;
  let descExpanded = $state(false);
  let actionTriggering = $state(false);

  /**
   * Local validation state tracked on the frontend only.
   * Invalid values are not sent to Rust — they stay local until corrected.
   */
  let localInvalidValue = $state<string | null>(null);
  let localValidationMessage = $state<string | null>(null);

  /**
   * Local buffer for the string input value while the user is actively typing.
   * Prevents the async IPC round-trip from resetting the input mid-keystroke.
   * Cleared on blur so the committed tree value takes over after focus leaves.
   */
  let localStrInput = $state<string | null>(null);

  /** Canonical edit key for this leaf in the changes store. */
  let editKey = $derived(nodeId ? editKeyForLeaf(nodeId, leaf.space, leaf.address) : '');

  function formatOfflineStoredValue(raw: string): string {
    const parsed = parseOfflineStoredValueForLeaf(leaf, raw);
    return parsed ? formatValue(parsed) : raw;
  }

  // ── Derived values ─────────────────────────────────────────────────────────

  /** Change layers: draft, offline pending, baseline, then the saved value below a re-read change. */
  let layers = $derived(editKey ? fieldChangeLayers(editKey, leaf) : []);
  let topLayer = $derived(layers[0] ?? null);
  let isDirty = $derived(topLayer?.type === 'draft');
  let hasPendingApply = $derived(layers.some(l => l.type === 'offlinePending'));
  let suppressTransientIndicators = $derived($layoutOpenInProgress);
  /** Value the layout last saved, present only when a re-read changed this field. */
  let savedLayer = $derived(layers.find(l => l.type === 'saved') ?? null);
  let readFromNodeLayers = $derived(
    !isDirty && savedLayer && !suppressTransientIndicators
      ? { saved: savedLayer, read: layers.find(l => l.type === 'baseline') ?? null }
      : null,
  );
  /** Spec 022 / S6: read-only status from the Channel Mismatch seam; never part of the unsaved layers. */
  let mismatch = $derived(nodeId ? effectiveLayoutStore.mismatchAt(nodeId, leaf) : null);
  let isDirtyVisible = $derived((isDirty || savedLayer !== null) && !suppressTransientIndicators);

  /**
   * S8.5 / T10 — placeholder boards render the same EventId field as real
   * boards (FR-014 revised): show the ID value and producer/consumer badge,
   * but disabled with no add-connection control.
   */
  let isPlaceholderNode = $derived(isPlaceholderInput(nodeId));

  /** A value the board only reports, not read this session: there is nothing to show. */
  let isUnreadLiveValue = $derived(!!leaf.excludedFromLayout && leaf.value === null);

  /**
   * Current display value from changes store layer resolution. A value kept out
   * of the layout shows only the board's reading, never a planned value.
   */
  let displayValue = $derived(
    editKey && !leaf.excludedFromLayout ? configVisibleValue(editKey) ?? leaf.value : leaf.value,
  );

  let selectViewState = $derived(resolveLeafSelectViewState({
    leaf,
    displayValue,
    connectorConstraintState,
  }));
  let connectorManagedMapEntries = $derived(selectViewState.managedMapEntries);

  /** True when an editable event ID field's effective value is a leading-zero placeholder
   * (per LCC S-9.7.0.3 §5.2 — reserved range, never a valid routable event ID).
   * Suppressed for placeholder boards — their eventids are *expected* to be zeros. */
  let isEventIdPlaceholder = $derived.by(() => {
    if (isPlaceholderNode) return false;
    if (!(nodeId.length > 0 && leaf.elementType === 'eventId')) return false;
    return displayValue?.type === 'eventId' && displayValue.bytes[0] === 0;
  });

  let isInvalid = $derived(localInvalidValue !== null);
  let hasPendingApplyVisible = $derived(hasPendingApply && !isInvalid && !suppressTransientIndicators);

  /** Why the field's waiting Pending Change row was not written (failed / conflict), from the row itself. */
  let notWrittenMessage = $derived(
    nodeId && hasPendingApply
      ? resolveLeafNotWrittenMessage(
          pendingFindPersistedConfigChange(
            nodeId,
            leaf.space,
            `0x${leaf.address.toString(16).toUpperCase().padStart(8, '0')}`,
          ),
        )
      : null,
  );

  /** ADR-0003: effective role (pending edit → saved layout → catalog → CDI baseline). */
  let effectiveRole = $derived(nodeId ? effectiveLayoutStore.effectiveRole(nodeId, leaf) : leaf.eventRole);

  /** Active validation message: local input errors only (committed placeholder is shown separately) */
  let activeValidationMessage = $derived(localValidationMessage ?? null);
  /** True when input should be disabled: node is offline (FR-007), or
   * the device rejected a write for this field with 0x1083 (runtime read-only) */
  let isDisabled = $derived(
    isNodeOffline
    || !!leaf.readOnly
    || !!connectorConstraintState?.disabled
    || !!connectorConstraintState?.readOnly
    || (isPlaceholderNode && leaf.elementType === 'eventId'),
  );
  /** Read-only event IDs remain focusable so their address can be selected and copied. */
  let isReadOnlyEventId = $derived(leaf.elementType === 'eventId' && !!leaf.readOnly);

  /** Whether this leaf type supports inline editing */
  let isEditable = $derived(
    nodeId.length > 0 &&
    (leaf.elementType === 'string' ||
      (leaf.elementType === 'int' && !(leaf.constraints?.mapEntries?.length) && !leaf.hintSlider))
  );

  /** JMRI/OpenLCB CDI convention: string leaves with size > 64 render as a multiline textarea */
  let isMultilineString = $derived(leaf.elementType === 'string' && leaf.size > STRING_MULTILINE_THRESHOLD);

  /** Whether this leaf is an int field with constrained map entries (dropdown) */
  let isSelectEditable = $derived(
    nodeId.length > 0 &&
    leaf.elementType === 'int' &&
    !!connectorManagedMapEntries.length &&
    !leaf.hintRadio
  );

  /** Whether this leaf is an int field with slider hint */
  let isSliderEditable = $derived(
    nodeId.length > 0 &&
    leaf.elementType === 'int' &&
    !!leaf.hintSlider &&
    !leaf.constraints?.mapEntries?.length
  );

  /** Whether this leaf is an int field with radio button hint */
  let isRadioEditable = $derived(
    nodeId.length > 0 &&
    leaf.elementType === 'int' &&
    !!leaf.hintRadio &&
    !!connectorManagedMapEntries.length
  );

  /** Whether this leaf is an action element */
  let isActionLeaf = $derived(
    nodeId.length > 0 &&
    leaf.elementType === 'action'
  );

  /** Whether this leaf is a float field that supports inline editing */
  let isFloatEditable = $derived(
    nodeId.length > 0 &&
    leaf.elementType === 'float'
  );

  /** Whether this leaf is an event ID field that supports inline rendering */
  let isEventIdEditable = $derived(
    nodeId.length > 0 &&
    leaf.elementType === 'eventId'
  );

  /** String value for controlled text input — local buffer takes priority while typing */
  let inputStr = $derived(
    localStrInput !== null
      ? localStrInput
      : (displayValue?.type === 'string' ? displayValue.value : (leaf.value?.type === 'string' ? leaf.value.value : ''))
  );

  /** Number value for controlled number input */
  let inputNum = $derived(
    displayValue?.type === 'int' ? displayValue.value : (leaf.value?.type === 'int' ? leaf.value.value : 0)
  );

  /** Float value for controlled float input */
  let inputFloat = $derived(
    displayValue?.type === 'float' ? displayValue.value : (leaf.value?.type === 'float' ? leaf.value.value : 0)
  );

  /** Current selected map-entry value for controlled select */
  let inputSelect = $derived(selectViewState.selectedValue);

  let currentValueCompatibilityMessage = $derived(resolveConnectorCompatibilityMessage({
    leaf,
    displayValue,
    connectorConstraintState,
  }));

  let currentSelectFallbackLabel = $derived(selectViewState.currentSelectFallbackLabel);

  /** Dotted-hex string for event ID text input */
  let inputEventId = $derived(
    displayValue?.type === 'eventId'
      ? formatEventIdHex(displayValue.bytes)
      : (leaf.value?.type === 'eventId' ? formatEventIdHex(leaf.value.bytes) : '00.00.00.00.00.00.00.00')
  );

  /** Whether the value uses a monospace font */
  let isMonoValue = $derived(
    leaf.elementType === 'eventId' || leaf.elementType === 'int' || leaf.elementType === 'float'
  );

  /** Truncated description text */
  let descText = $derived(leaf.description ?? '');
  let needsTruncation = $derived(descText.length > DESC_TRUNCATE_THRESHOLD);
  let displayDesc = $derived(
    needsTruncation && !descExpanded ? descText.slice(0, DESC_TRUNCATE_AT) + '…' : descText
  );

  // ── Config focus: scroll + focus this leaf if it is the navigation target ──

  $effect(() => {
    const focus = configFocusStore.leafFocusRequest;
    if (!focus || !nodeId) return;
    if (focus.nodeId !== nodeId) return;
    if (focus.elementPath.join('/') !== leaf.path.join('/')) return;

    // Consume the focus before scheduling side-effects to avoid re-triggering
    untrack(() => configFocusStore.clearLeafFocus());

    requestAnimationFrame(() => {
      rowEl?.scrollIntoView({ behavior: 'smooth', block: 'center' });
      rowEl?.querySelector<HTMLElement>('input, select')?.focus();
    });
  });

  // ── Edit handlers ──────────────────────────────────────────────────────────

  /**
   * Unified edit handler — routes through configEditor (synchronous). The
   * draft reaches the backend only at Save.
   */
  function applyLeafValueChange(newVal: TreeConfigValue): void {
    if (!editKey) return;
    configEditor.applyEdit(editKey, newVal);

    if (nodeId) void refreshConnectorCompatibilityWarnings(nodeId);
  }

  async function revertDraft(): Promise<void> {
    if (!editKey) return;
    configRevert(editKey);
    if (nodeId) void refreshConnectorCompatibilityWarnings(nodeId);
  }

  async function revertPersistedPendingChange(changeId: string): Promise<void> {
    await pendingRevertToBaseline(changeId);
    if (nodeId) void refreshConnectorCompatibilityWarnings(nodeId);
  }

  /** Validate a string value and send to Rust tree */
  function handleStringInput(e: Event) {
    const raw = (e.target as HTMLInputElement | HTMLTextAreaElement).value;

    // Synchronously buffer the typed value so the derived inputStr stays
    // at what the user typed, preventing the async IPC response from
    // overwriting the input while they continue typing.
    localStrInput = raw;

    const newVal: TreeConfigValue = { type: 'string', value: raw };

    // Validate: max length
    const maxLen = leaf.size - 1;
    const encoder = new TextEncoder();
    const byteLen = encoder.encode(raw).length;
    const isValid = byteLen <= maxLen;

    if (!isValid) {
      localInvalidValue = raw;
      localValidationMessage = `Text too long (max ${maxLen} bytes; accented letters and symbols use more than one)`;
      return;
    }

    localInvalidValue = null;
    localValidationMessage = null;

    applyLeafValueChange(newVal);
  }

  function handleStringBlur() {
    localStrInput = null;
  }

  /** Validate an integer value and send to Rust tree */
  function handleIntInput(e: Event) {
    const raw = (e.target as HTMLInputElement).value;
    const parsed = parseInt(raw, 10);

    if (isNaN(parsed)) {
      localInvalidValue = raw;
      localValidationMessage = 'Must be a valid number';
      return;
    }

    const newVal: TreeConfigValue = { type: 'int', value: parsed };

    // Validate: min/max
    const min = leaf.constraints?.min;
    const max = leaf.constraints?.max;
    const tooLow = min !== null && min !== undefined && parsed < min;
    const tooHigh = max !== null && max !== undefined && parsed > max;

    if (tooLow || tooHigh) {
      localInvalidValue = raw;
      localValidationMessage = `Value must be between ${min} and ${max}`;
      return;
    }

    localInvalidValue = null;
    localValidationMessage = null;
    applyLeafValueChange(newVal);
  }

  /** Handle int-with-mapEntries select change */
  function handleSelectChange(e: Event) {
    const raw = (e.target as HTMLSelectElement).value;
    const parsed = parseInt(raw, 10);
    const newVal: TreeConfigValue = { type: 'int', value: parsed };

    localInvalidValue = null;
    localValidationMessage = null;
    applyLeafValueChange(newVal);
  }

  /** Validate a float value and send to Rust tree */
  function handleFloatInput(e: Event) {
    const raw = (e.target as HTMLInputElement).value;
    const parsed = parseFloat(raw);

    if (isNaN(parsed)) {
      localInvalidValue = raw;
      localValidationMessage = 'Must be a valid number';
      return;
    }

    const newVal: TreeConfigValue = { type: 'float', value: parsed };

    // Validate min/max constraints
    const min = leaf.constraints?.min;
    const max = leaf.constraints?.max;
    const tooLow = min !== null && min !== undefined && parsed < min;
    const tooHigh = max !== null && max !== undefined && parsed > max;

    if (tooLow || tooHigh) {
      localInvalidValue = raw;
      localValidationMessage = `Value must be between ${min} and ${max}`;
      return;
    }

    localInvalidValue = null;
    localValidationMessage = null;
    applyLeafValueChange(newVal);
  }

  /** T034: event ID field — text input with dotted-hex validation */
  function handleEventIdInput(e: Event) {
    if (isDisabled) return;

    const raw = (e.target as HTMLInputElement).value;

    const parsedBytes = parseEventIdHex(raw);

    if (!parsedBytes) {
      localInvalidValue = raw;
      localValidationMessage = 'Invalid event ID format — use HH.HH.HH.HH.HH.HH.HH.HH';
      return;
    }

    if (parsedBytes[0] === 0) {
      // If the typed value exactly matches the committed (saved) value, the user has
      // reverted to the original placeholder — clear local error state so the
      // placeholder note takes over rather than showing a red error.
      const committed = leaf.value;
      if (committed?.type === 'eventId' && committed.bytes.every((b, i) => b === parsedBytes[i])) {
        localInvalidValue = null;
        localValidationMessage = null;
        return;
      }
      localInvalidValue = raw;
      localValidationMessage = 'Event IDs starting with 00 are reserved placeholders and cannot be configured';
      return;
    }

    const newVal: TreeConfigValue = { type: 'eventId', bytes: parsedBytes, hex: canonicalEventIdHex(parsedBytes) };

    localInvalidValue = null;
    localValidationMessage = null;
    applyLeafValueChange(newVal);
  }

  // ── Value display helpers ──────────────────────────────────────────────────

  /** Format a TreeConfigValue for display using the shared formatter. */
  function formatValue(v: TreeConfigValue | null): string {
    if (v === null) return '—';
    const formatted = formatTreeConfigValue(v, leaf.constraints?.mapEntries);
    if (v.type === 'string' && formatted === '') return EMPTY_TEXT;
    if (v.type === 'eventId' && v.bytes.every(b => b === 0)) return '(not set)';
    return formatted;
  }

  /** Trigger an action element, with optional confirmation dialog. */
  async function handleActionTrigger() {
    if (leaf.dialogText) {
      if (!confirm(leaf.dialogText)) return;
    }
    actionTriggering = true;
    try {
      await triggerAction(nodeId, leaf.space, leaf.address, leaf.size, leaf.actionValue ?? 0);
    } finally {
      actionTriggering = false;
    }
  }

  function handleNavigateToBowties() {
    if (usedIn) {
      bowtieFocusStore.focusBowtie(usedIn.event_id_hex);
    }
  }

  /** T039: Open the bowties tab with this slot pre-filled as a connection side. */
  function handleCreateConnection() {
    const selection = buildElementSelection(leaf, nodeId);
    const effectiveRole = effectiveLayoutStore.effectiveRole(nodeId, leaf);
    connectionRequestStore.requestConnection(selection, effectiveRole ?? 'Ambiguous');
  }
</script>

<div
  bind:this={rowEl}
  class="field-row"
  class:compact={depth >= 3}
  class:dirty={isDirtyVisible && !isInvalid}
  class:offline-pending={hasPendingApplyVisible}
  class:invalid={isInvalid}
  class:eventid-placeholder={isEventIdPlaceholder && !isInvalid}
  role="listitem"
>
  <span class="field-label" title={leaf.name}>{leaf.name}</span>

  <div class="field-content">

    {#if leaf.elementType === 'unknown'}
      <span class="unsupported-msg">Not supported by this version of Bowties. A newer version may be needed.</span>
    {:else if isUnreadLiveValue}
      <span class="live-value-msg">
        {isNodeOffline
          ? 'Live value, not saved in the layout'
          : 'Live value, not saved in the layout. Read the board to see it.'}
      </span>
    {:else if isEditable && leaf.elementType === 'string' && isMultilineString}
      <textarea
        class="field-input field-input--multiline"
        value={inputStr}
        maxlength={leaf.size - 1}
        disabled={isDisabled}
        aria-label={leaf.name}
        aria-invalid={isInvalid}
        oninput={handleStringInput}
        onblur={handleStringBlur}
      ></textarea>
    {:else if isEditable && leaf.elementType === 'string'}
      <input
        type="text"
        class="field-input"
        value={inputStr}
        maxlength={leaf.size - 1}
        disabled={isDisabled}
        aria-label={leaf.name}
        aria-invalid={isInvalid}
        oninput={handleStringInput}
        onblur={handleStringBlur}
      />
    {:else if isEditable && leaf.elementType === 'int'}
      <input
        type="number"
        class="field-input field-input--number"
        value={inputNum}
        min={leaf.constraints?.min ?? undefined}
        max={leaf.constraints?.max ?? undefined}
        disabled={isDisabled}
        aria-label={leaf.name}
        aria-invalid={isInvalid}
        oninput={handleIntInput}
      />
    {:else if isSelectEditable && leaf.constraints?.mapEntries}
      <!-- T030: int field with constrained map entries — dropdown select -->
      <select
        class="field-input field-input--select"
        value={inputSelect}
        disabled={isDisabled}
        aria-label={leaf.name}
        onchange={handleSelectChange}
      >
        {#if currentSelectFallbackLabel}
          <option value={inputSelect} disabled>{currentSelectFallbackLabel}</option>
        {/if}
        {#each connectorManagedMapEntries as entry}
          <option value={entry.value}>{entry.label}</option>
        {/each}
      </select>
    {:else if isSliderEditable && leaf.hintSlider}
      <!-- Slider hint: range input for int without map entries -->
      <div class="field-slider-wrap">
        <input
          type="range"
          class="field-input field-input--slider"
          min={leaf.constraints?.min ?? undefined}
          max={leaf.constraints?.max ?? undefined}
          step={leaf.hintSlider.tickSpacing > 0 ? leaf.hintSlider.tickSpacing : 1}
          value={inputNum}
          disabled={isDisabled}
          aria-label={leaf.name}
          oninput={leaf.hintSlider.immediate ? handleIntInput : undefined}
          onchange={!leaf.hintSlider.immediate ? handleIntInput : undefined}
        />
        {#if leaf.hintSlider.showValue}
          <span class="slider-value mono">{inputNum}</span>
        {/if}
      </div>
    {:else if isRadioEditable && leaf.constraints?.mapEntries}
      <!-- Radio hint: radio buttons for int with map entries -->
      <div class="field-radio-group" role="radiogroup" aria-label={leaf.name}>
        {#each connectorManagedMapEntries as entry}
          <label class="field-radio-label">
            <input
              type="radio"
              name={`leaf-radio-${leaf.space}-${leaf.address}`}
              value={entry.value}
              checked={inputSelect === entry.value}
              disabled={isDisabled}
              onchange={handleSelectChange}
            />
            {entry.label}
          </label>
        {/each}
      </div>
    {:else if isActionLeaf}
      <!-- Action element: trigger button -->
      <button
        class="action-trigger-btn"
        disabled={isDisabled || actionTriggering}
        onclick={handleActionTrigger}
        aria-label={leaf.buttonText ?? leaf.name}
      >
        {#if actionTriggering}
          Triggering…
        {:else}
          {leaf.buttonText ?? 'Trigger'}
        {/if}
      </button>
    {:else if isFloatEditable}
      <!-- T031: float field — number input with step="any" -->
      <input
        type="number"
        step="any"
        class="field-input field-input--number"
        value={inputFloat}
        min={leaf.constraints?.min ?? undefined}
        max={leaf.constraints?.max ?? undefined}
        disabled={isDisabled}
        aria-label={leaf.name}
        aria-invalid={isInvalid}
        oninput={handleFloatInput}
      />
    {:else if isEventIdEditable}
      <!-- T034: event ID field — text input with dotted-hex validation -->
      <input
        type="text"
        class="field-input field-input--eventid"
        value={inputEventId}
        placeholder="HH.HH.HH.HH.HH.HH.HH.HH"
        disabled={isDisabled && !isReadOnlyEventId}
        readonly={isReadOnlyEventId}
        aria-label={leaf.name}
        aria-invalid={isInvalid}
        oninput={handleEventIdInput}
      />
      {#if isReadOnlyEventId}
        <span class="read-only-indicator">Read-only</span>
      {/if}
    {:else}
      <span class="field-value" class:mono={isMonoValue}>
        {formatValue(leaf.value)}
      </span>
    {/if}

    {#if currentValueCompatibilityMessage}
      <span class="compatibility-msg" role="status">{currentValueCompatibilityMessage}</span>
    {/if}

    {#if !suppressTransientIndicators && notWrittenMessage}
      <span class="write-error-msg" role="alert">Not written: {notWrittenMessage}</span>
      {#if layoutSession.isConnected}
        <button class="revert-baseline-btn" onclick={() => syncReviewRequestStore.request()}>Review in Sync Panel</button>
      {/if}
    {/if}

    {#if descText}
      <span class="field-desc">
        {displayDesc}
        {#if needsTruncation}
          <button
            class="desc-expand-btn"
            onclick={() => (descExpanded = !descExpanded)}
            aria-label={descExpanded ? 'Collapse description' : 'Expand description'}
          >{descExpanded ? '[−]' : '[+]'}</button>
        {/if}
      </span>
    {/if}

    {#if isInvalid && activeValidationMessage}
      <span class="validation-msg" role="alert">{activeValidationMessage}</span>
    {/if}

    {#if !suppressTransientIndicators && isDirty && layers.length >= 2}
      <span class="pending-change-msg" role="status">
        Unsaved edit: {formatValue(layers[1].value)} &rarr; {formatValue(layers[0].value)}
      </span>
      <button
        class="revert-baseline-btn"
        onclick={() => void revertDraft()}
        title="Revert to captured baseline value"
        aria-label="Revert to baseline"
        disabled={pendingChangesView.isBusy}
      >↩ Revert</button>
    {/if}

    {#if readFromNodeLayers?.read}
      <span
        class="pending-change-msg"
        role="status"
        title={`Changed on the node. Save keeps it; Discard restores ${formatValue(readFromNodeLayers.saved.value)}.`}
      >
        Read from node: {formatValue(readFromNodeLayers.saved.value)} &rarr; {formatValue(readFromNodeLayers.read.value)}
      </span>
    {/if}

    {#if mismatch}
      <span class="mismatch-chip" title={mismatch.explanations.join('\n')}>
        Doesn't match the board: expected {mismatch.expected}
      </span>
      {#if mismatch.mismatch.resolutions.includes('restore')}
        <Button
          appearance="subtle"
          disabled={nodeRereadStore.anyReading}
          title={nodeRereadStore.anyReading ? REREAD_IN_PROGRESS_MESSAGE : undefined}
          onclick={() => restoreMismatch(mismatch.mismatch)}
        >Restore</Button>
      {/if}
    {/if}

    {#if !suppressTransientIndicators && hasPendingApplyVisible && !isDirty}
      {@const pendingLayer = layers.find(l => l.type === 'offlinePending')}
      {@const baselineLayer = layers.find(l => l.type === 'baseline')}
      {#if pendingLayer && (baselineLayer || leaf.excludedFromLayout)}
      <span class="offline-pending-msg" role="status">
        {baselineLayer ? `Bus: ${formatValue(baselineLayer.value)} | ` : ''}Pending: {formatValue(pendingLayer.value)}
      </span>
      <button
        class="revert-baseline-btn"
        onclick={() => {
          const offsetKey = `0x${leaf.address.toString(16).toUpperCase().padStart(8, '0')}`;
          const row = pendingFindPersistedConfigChange(nodeId, leaf.space, offsetKey);
          if (row) void revertPersistedPendingChange(row.changeId);
        }}
        title="Revert to captured baseline value"
        aria-label="Revert to baseline"
        disabled={pendingChangesView.isBusy}
      >↩ Revert</button>
      {/if}
    {/if}

    {#if !suppressTransientIndicators && hasPendingApplyVisible && isDirty}
      {@const pendingLayer = layers.find(l => l.type === 'offlinePending')}
      {@const baselineLayer = layers.find(l => l.type === 'baseline')}
      {#if pendingLayer && baselineLayer}
      <span class="offline-pending-secondary-msg" role="status">
        Bus: {formatValue(baselineLayer.value)} | Pending: {formatValue(pendingLayer.value)}
      </span>
      {/if}
    {/if}

    {#if effectiveRole}
      <span class="event-role">
        <span class="role-tag role-{effectiveRole.toLowerCase()}">{effectiveRole}</span>
      </span>
    {/if}

    {#if usedIn}
      <span class="used-in">
        → <button
          class="used-in-link"
          onclick={handleNavigateToBowties}
          title="View bowtie for event {usedIn.event_id_hex}"
          aria-label="View bowtie connection for {catalogGetDisplayName(usedIn.event_id_hex)}"
        >{catalogGetDisplayName(usedIn.event_id_hex)}</button>
      </span>
    {/if}

    {#if isEventIdEditable && !usedIn && !isEventIdPlaceholder && !isPlaceholderNode && !isNodeOffline}
      <button
        class="new-connection-btn"
        onclick={handleCreateConnection}
        title="Create a bowtie connection using this event slot"
        aria-label="Create connection from {leaf.name}"
      >→ New Connection</button>
    {/if}

    {#if isEventIdPlaceholder && !isInvalid}
      <span class="placeholder-msg">Unconfigured placeholder — this event ID will never be emitted</span>
    {/if}
  </div>
</div>

<style>
  /* ══════════════════════════════════════════
     Fluent UI Design — TreeLeafRow
     ══════════════════════════════════════════ */

  .field-row {
    display: flex;
    align-items: baseline;
    gap: var(--field-gap, 8px);
    min-height: 26px;
    padding: 2px 4px 2px 6px;
    font-family: 'Segoe UI', -apple-system, BlinkMacSystemFont, 'Helvetica Neue', Arial, sans-serif;
    transition: background-color 0.1s ease;
    border-radius: 3px;
    border-left: 3px solid transparent;
  }

  .field-row:hover {
    background-color: rgba(0,0,0,0.02);            /* very subtle hover for scannability */
  }

  .field-row.compact {
    --field-gap: 4px;
    min-height: 22px;
    padding: 1px 4px 1px 6px;
  }

  /* ── Dirty / invalid state indicators ── */

  .field-row.dirty {
    border-left-color: #ca8500;                    /* amber — unsaved change (distinct from selection blue) */
    background-color: rgba(202, 133, 0, 0.05);
  }

  .field-row.offline-pending {
    border-left-color: #0f766e;                    /* teal — saved in layout, pending apply */
    background-color: rgba(15, 118, 110, 0.05);
  }

  .field-row.invalid {
    border-left-color: #a4262c;                    /* colorPaletteRedForeground1 */
    background-color: rgba(164, 38, 44, 0.04);
  }

  .field-row.eventid-placeholder {
    border-left-color: #0f6cbd;                    /* Fluent info blue — unconfigured placeholder */
  }

  .field-label {
    flex: 0 0 var(--field-label-width, 120px);
    text-align: right;
    color: #605e5c;                                /* colorNeutralForeground2 — subdued so values stand out */
    font-size: 12px;
    font-weight: 400;
    line-height: 1.45;
    white-space: normal;
    overflow-wrap: break-word;
    word-break: break-word;
  }

  .field-content {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 6px;
    font-size: 13px;
    line-height: 1.45;
  }

  .field-value {
    color: #242424;                                /* colorNeutralForeground1 */
    word-break: break-word;
  }

  .field-value.mono {
    font-family: 'Cascadia Code', 'Cascadia Mono', 'SF Mono', 'Fira Code', 'Consolas', monospace;
    font-size: 12px;
    letter-spacing: -0.01em;
  }

  .mismatch-chip {
    color: var(--fluent-warningGlyph, #bc4b09);
    border: 1px solid var(--fluent-warningGlyph, #bc4b09);
    border-radius: 10px;
    padding: 1px 8px;
    font-size: 11px;
    line-height: 1.5;
  }

  .pending-change-msg {
    color: #7c2d12;
    background: #ffedd5;
    border: 1px solid #fdba74;
    border-radius: 10px;
    padding: 1px 8px;
    font-size: 11px;
    line-height: 1.5;
    font-family: 'Segoe UI', -apple-system, BlinkMacSystemFont, 'Helvetica Neue', Arial, sans-serif;
  }

  .offline-pending-msg {
    color: #115e59;
    background: #ccfbf1;
    border: 1px solid #99f6e4;
    border-radius: 10px;
    padding: 1px 8px;
    font-size: 11px;
    line-height: 1.5;
    font-family: 'Segoe UI', -apple-system, BlinkMacSystemFont, 'Helvetica Neue', Arial, sans-serif;
  }

  .offline-pending-secondary-msg {
    color: #115e59;
    background: #f0fdfa;
    border: 1px solid #ccfbf1;
    border-radius: 10px;
    padding: 1px 8px;
    font-size: 10px;
    line-height: 1.5;
    font-family: 'Segoe UI', -apple-system, BlinkMacSystemFont, 'Helvetica Neue', Arial, sans-serif;
  }

  .revert-baseline-btn {
    color: #616161;
    background: transparent;
    border: 1px solid #d1d1d1;
    border-radius: 10px;
    padding: 1px 8px;
    font-size: 11px;
    line-height: 1.5;
    font-family: 'Segoe UI', -apple-system, BlinkMacSystemFont, 'Helvetica Neue', Arial, sans-serif;
    cursor: pointer;
  }
  .revert-baseline-btn:hover:not(:disabled) {
    background: #f5f5f5;
    border-color: #a0a0a0;
    color: #242424;
  }
  .revert-baseline-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  /* ── Editable input fields ── */

  .field-input {
    flex: 1;
    min-width: 60px;
    max-width: 320px;
    padding: 2px 6px;
    font-size: 13px;
    font-family: inherit;
    color: #242424;
    background: #ffffff;
    border: 1px solid #c8c6c4;                    /* colorNeutralStroke1 */
    border-radius: 3px;
    outline: none;
    transition: border-color 0.15s ease, box-shadow 0.15s ease;
  }

  .field-input:focus {
    border-color: #0078d4;                         /* colorBrandForeground1 */
    box-shadow: 0 0 0 1px #0078d4;
  }

  .field-input:disabled {
    background: #f3f2f1;
    color: #a19f9d;
    cursor: not-allowed;
  }

  /* Invalid state — red border on the input itself */
  :global(.invalid) .field-input,
  .field-row.invalid .field-input {
    border-color: #a4262c;
  }

  .field-input--number {
    max-width: 120px;
    font-family: 'Cascadia Code', 'Cascadia Mono', 'SF Mono', 'Fira Code', 'Consolas', monospace;
    font-size: 12px;
  }

  .field-input--multiline {
    max-width: 480px;
    min-height: 60px;
    resize: vertical;
    font-family: inherit;
  }

  .field-input--select {
    flex: 0 0 auto;                                /* don't stretch — size to content */
    width: auto;                                   /* browser measures widest <option> */
    max-width: 280px;                              /* guard against pathologically long labels */
  }

  .field-input--slider {
    flex: 1 1 auto;
    max-width: 200px;
    accent-color: #0078d4;
    cursor: pointer;
  }

  .field-slider-wrap {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1 1 auto;
  }

  .slider-value {
    font-family: 'Cascadia Code', 'Cascadia Mono', 'SF Mono', 'Fira Code', 'Consolas', monospace;
    font-size: 12px;
    min-width: 4ch;
    text-align: right;
  }

  .field-radio-group {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 12px;
    align-items: center;
  }

  .field-radio-label {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 13px;
    cursor: pointer;
  }

  .action-trigger-btn {
    flex: 0 0 auto;
    padding: 4px 12px;
    font-size: 13px;
    font-family: inherit;
    background: #0078d4;
    color: #fff;
    border: none;
    border-radius: 4px;
    cursor: pointer;
    transition: background 0.15s;
  }

  .action-trigger-btn:hover:not(:disabled) {
    background: #106ebe;
  }

  .action-trigger-btn:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .field-input--eventid {
    flex: 0 1 auto;
    width: calc(23ch + 14px);                      /* exact fit for HH.HH.HH.HH.HH.HH.HH.HH */
    max-width: none;
    font-family: 'Cascadia Code', 'Cascadia Mono', 'SF Mono', 'Fira Code', 'Consolas', monospace;
    font-size: 12px;
    letter-spacing: -0.01em;
  }

  .unsupported-msg {
    color: #605e5c;
    font-size: 12px;
    font-style: italic;
  }

  .live-value-msg,
  .read-only-indicator {
    color: #605e5c;
    font-size: 11px;
    font-style: italic;
  }

  /* ── Validation / error messages ── */

  .write-error-msg,
  .validation-msg {
    display: block;
    width: 100%;
    font-size: 11px;
    color: #a4262c;                                /* colorPaletteRedForeground1 */
    margin-top: 2px;
  }

  .placeholder-msg {
    display: block;
    width: 100%;
    font-size: 11px;
    color: #0f6cbd;                                /* Fluent info blue — informational, no urgency */
    margin-top: 2px;
  }

  .compatibility-msg {
    color: #8a3707;
    background: #fff4ce;
    border: 1px solid #f9d67a;
    border-radius: 10px;
    padding: 1px 8px;
    font-size: 11px;
    line-height: 1.5;
    font-family: 'Segoe UI', -apple-system, BlinkMacSystemFont, 'Helvetica Neue', Arial, sans-serif;
  }

  .field-desc {
    color: #8a8886;                                /* warmer hint gray */
    font-size: 12px;
    font-style: italic;                            /* hint-like feel */
    line-height: 1.35;
    white-space: pre-wrap;                         /* preserve newlines from CDI descriptions */
  }

  .desc-expand-btn {
    background: none;
    border: none;
    padding: 0 2px;
    font-size: 12px;
    font-style: normal;
    color: #0078d4;                                /* colorBrandForeground1 */
    cursor: pointer;
    font-weight: 600;
  }

  .desc-expand-btn:hover {
    text-decoration: underline;
    color: #106ebe;                                /* colorBrandForeground1Hover */
  }

  .desc-expand-btn:focus-visible {
    outline: 2px solid #0078d4;
    outline-offset: 1px;
    border-radius: 2px;
  }

  .event-role {
    font-size: 11px;
  }

  .role-tag {
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;                            /* borderRadiusMedium */
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }

  .role-tag.role-producer {
    color: #0b6a0b;                                /* colorPaletteGreenForeground1 */
    background: #dff6dd;                           /* colorPaletteGreenBackground1 */
  }

  .role-tag.role-consumer {
    color: #0078d4;                                /* colorBrandForeground1 */
    background: #deecf9;                           /* colorPaletteBlueBg1 */
  }

  .role-tag.role-ambiguous {
    color: #605e5c;                                /* colorNeutralForeground2 */
    background: #f3f2f1;                           /* colorNeutralBackground3 */
  }

  .used-in {
    font-size: 11px;
    color: #8a8886;                                /* warmer gray */
  }

  .used-in-link {
    background: none;
    border: none;
    padding: 0;
    font-size: 11px;
    color: #0078d4;                                /* colorBrandForeground1 */
    cursor: pointer;
    text-decoration: underline;
  }

  .used-in-link:hover {
    color: #106ebe;                                /* colorBrandForeground1Hover */
  }

  .used-in-link:focus-visible {
    outline: 2px solid #0078d4;
    outline-offset: 1px;
    border-radius: 2px;
  }

  .new-connection-btn {
    background: none;
    border: 1px solid #b4d6fa;
    padding: 1px 8px;
    font-size: 11px;
    color: #0078d4;
    cursor: pointer;
    border-radius: 3px;
    transition: background 0.15s, border-color 0.15s;
    white-space: nowrap;
  }

  .new-connection-btn:hover {
    background: #deecf9;
    border-color: #0078d4;
  }

  .new-connection-btn:focus-visible {
    outline: 2px solid #0078d4;
    outline-offset: 1px;
  }
</style>
