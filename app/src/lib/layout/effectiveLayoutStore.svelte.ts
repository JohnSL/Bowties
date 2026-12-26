/**
 * effectiveLayoutStore — ADR-0004 (Layout facade: effective view store).
 *
 * Single derived read model projecting the four edit-layer stores
 * (`bowtieCatalogStore`, `layoutStore`, `bowtieMetadataStore`,
 *  `configChangesStore`) and the loaded `nodeTreeStore` into the values
 * the UI renders.
 *
 * Subsumes the leaf-level `resolveValue` / `resolveRole` helpers from
 * ADR-0003 and the `EditableBowtiePreviewStore` fast/slow-path branch from
 * `bowties.svelte.ts`.
 *
 * Public API (this store is the only layout read surface for components,
 * re-exported by `$lib/layout`):
 *
 *   - `preview`           — `EditableBowtiePreview` for panel rendering
 *   - `effectiveBowties`  — `PreviewBowtieCard[]` with pending deletions
 *                           removed and pending entry edits merged
 *   - `effectiveValue`    — draft → offline pending → leaf baseline
 *   - `effectiveRole`     — pending classify → saved layout → catalog
 *                           → leaf CDI baseline
 *   - `slotsByRole`       — pre-filtered event-id leaves under a node
 *   - `isSlotFree`        — leaf is not connected through any catalog card,
 *                           ignoring catalog cards with a pending deletion
 */

import { buildEffectiveBowtiePreview, bowtieCatalogStore } from '$lib/stores/bowties.svelte';
import { bowtieMetadataStore } from '$lib/stores/bowtieMetadata.svelte';
import { configChangesStore } from '$lib/stores/configChanges.svelte';
import { nodeTreeStore } from '$lib/stores/nodeTree.svelte';
import { channelsStore } from '$lib/stores/channels.svelte';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { behaviorTemplatesStore } from '$lib/stores/behaviorTemplates.svelte';
import { nodeRoster } from '$lib/stores/nodeRoster.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import { pendingChangesStore } from '$lib/stores/pendingChanges.svelte';
import { facilityWriteOutcome, type FacilityWriteOutcome } from '$lib/utils/facilityWriteOutcome';
import {
  isLeaf,
  collectEventIdLeaves,
  replicationInstances,
  getInstanceDisplayName,
} from '$lib/types/nodeTree';
import type {
  ConfigNode,
  EventRole,
  LeafConfigNode,
  NodeConfigTree,
  TreeConfigValue,
} from '$lib/types/nodeTree';
import type {
  EditableBowtiePreview,
  PreviewBowtieCard,
} from '$lib/types/bowtie';
import type { ChannelRole, InformationChannel } from '$lib/api/channels';
import type { Facility } from '$lib/api/facilities';
import type { PinClaimant, SignalType } from '$lib/api/signaling';
import { editKeyForLeaf, offsetHexToAddress } from '$lib/utils/editKey';
import { formatSnapshotValue } from '$lib/utils/formatters';
import { toCanonicalNodeKey } from '$lib/utils/nodeKey';
import type {
  ManagedFieldSummaryDto,
  MismatchDto,
  OwnerDto,
  PinClashDto,
  SignalBoardPins,
  UncheckedFacilityDto,
} from '$lib/api/reread';
import { isPlaceholderEventId } from '$lib/utils/eventIds';
import { makeValueResolver } from '$lib/utils/displayResolution';
import { resolveNodePartsFromSnip, type NodeDisplayParts } from '$lib/utils/nodeDisplayName';
import { nodeIdToDisplayHex } from '$lib/utils/nodeId';
import { signalOutputLabel } from '$lib/utils/signalOutputLabels';
import { fieldRoleText, type FacilityWarning } from '$lib/utils/facilityWarningText';
import { describeChangedField } from './describeChangedField';

// Re-export the catalog store so consumers of the facade can drive it in tests
// without reaching into the legacy bowties.svelte module directly.
export { bowtieCatalogStore };

/** What the rule requires, each value shown through `show` (the saved setting for a fixed rule). */
function expectedText(m: MismatchDto, show: (raw: string | null) => string): string {
  if (m.rule.kind === 'fixed') return show(m.rule.value);
  if (m.rule.kind === 'restricted') return m.rule.allowed.map(show).join(' or ');
  return `not ${m.rule.denied.map(show).join(', ')}`;
}

/** The name of the facility part (ABS signal, Panel entry's block) a mismatch came from. */
function partNameOf(facility: Facility | undefined, partId: string): string | null {
  const signal = facility?.blockSignals?.signals.find((s) => s.signalId === partId);
  if (signal) return signal.name;
  const entry = facility?.panel?.entries.find((e) => e.entryId === partId);
  return entry ? (channelsStore.channels.find((ch) => ch.id === entry.blockId)?.name ?? null) : null;
}

/** The signal type of a signal facility, which names its lamps; `null` for any other facility or none. */
function signalTypeOf(facilityId: string): SignalType | null {
  const facility = facilitiesStore.facilities.find((f) => f.facilityId === facilityId);
  return facility?.blockSignals?.settings?.signalType ?? null;
}

class EffectiveLayoutStore {
  // ── Bowtie cards ─────────────────────────────────────────────────────────

  /**
   * Full preview (cards + dirty flag) consumed by the bowtie catalog panel.
   * Pending bowtie deletions are removed up front so the UI never shows a
   * card that the user has already discarded.
   */
  get preview(): EditableBowtiePreview {
    const inner = buildEffectiveBowtiePreview();
    const bowties = inner.bowties.filter(
      (card) => !bowtieMetadataStore.hasPendingDeletion(card.eventIdHex),
    );
    return { bowties, hasUnsavedChanges: inner.hasUnsavedChanges };
  }

  /** Bowtie cards visible to the user. */
  get effectiveBowties(): PreviewBowtieCard[] {
    return this.preview.bowties;
  }

  /**
   * Map of eventIdHex → preview card for the currently visible bowties.
   * Used by connection-resolution flows that need O(1) lookups by event ID.
   */
  get usedInMap(): Map<string, PreviewBowtieCard> {
    const map = new Map<string, PreviewBowtieCard>();
    for (const card of this.preview.bowties) {
      map.set(card.eventIdHex, card);
    }
    return map;
  }

  // ── Leaf-level resolution ────────────────────────────────────────────────

  /**
   * Resolve the effective display value for a leaf.
   * Priority: draft → offlinePending → leaf baseline.
   */
  effectiveValue(nodeId: string, leaf: LeafConfigNode): TreeConfigValue | null {
    const key = editKeyForLeaf(nodeId, leaf.space, leaf.address);
    return configChangesStore.overrideValue(key) ?? leaf.value;
  }

  /**
   * Resolve the effective role classification for a leaf.
   * Priority: pending classify edit → saved layout roleClassification →
   * catalog role → leaf CDI baseline.
   */
  effectiveRole(nodeId: string, leaf: LeafConfigNode): EventRole | null {
    const slotKey = `${nodeId}:${leaf.path.join('/')}`;

    const classified = bowtieMetadataStore.getRoleClassification(slotKey);
    if (classified) return classified.role;

    const catalogRole = bowtieCatalogStore.getRoleForSlot(nodeId, leaf.path);
    if (catalogRole) return catalogRole;

    return leaf.eventRole ?? null;
  }

  // ── Slot queries ─────────────────────────────────────────────────────────

  /**
   * All event-id leaves under a node whose effective role matches `role`.
   * A `null` filter returns every event-id leaf.
   *
   * "Ambiguous" and `null` effective roles match any non-null filter — they
   * are surfaced so the picker can either auto-classify (when the picker
   * itself has a definite role) or prompt the user.
   */
  slotsByRole(nodeId: string, role: EventRole | null): LeafConfigNode[] {
    const tree = nodeTreeStore.getTree(nodeId);
    if (!tree) return [];
    const leaves = collectEventIdLeaves(tree);
    if (role === null) return leaves;
    return leaves.filter((leaf) => this._roleMatches(nodeId, leaf, role));
  }

  /**
   * True when the picker may select this slot — i.e. its effective event ID
   * is not already participating in an active bowtie.
   *
   * Catalog cards with a pending `deleteBowtie` edit do not count as
   * occupying the slot, so a user can immediately re-use the slot after
   * deleting its bowtie.
   */
  isSlotFree(nodeId: string, leaf: LeafConfigNode): boolean {
    const value = this.effectiveValue(nodeId, leaf);
    if (!value || value.type !== 'eventId') return true;
    const hex = value.hex;
    if (isPlaceholderEventId(hex)) return false;

    const catalog = bowtieCatalogStore.catalog;
    if (!catalog) return true;

    for (const card of catalog.bowties) {
      if (card.event_id_hex !== hex) continue;
      if (bowtieMetadataStore.hasPendingDeletion(card.event_id_hex)) continue;
      return false;
    }
    return true;
  }

  // ── Channel ↔ Facility-slot usage (Spec 018 / S4 — D1, D2) ─────────────

  /**
   * Map of channelId → facility-slot entries currently consuming the
   * channel (flattened from every facility's `slotBindings`, regardless
   * of slot cardinality). Per ADR-0004 this is the single owner of
   * `usedBy` derivation; `ChannelsPanel` / `ChannelRow` consume it via
   * a resolver prop wired by the route. Empty channels are absent from
   * the map (the row renders em-dash).
   */
  get channelUsageMap(): Map<string, ChannelUsageEntry[]> {
    const map = new Map<string, ChannelUsageEntry[]>();
    for (const facility of facilitiesStore.facilities) {
      for (const [slotLabel, channelIds] of Object.entries(facility.slotBindings)) {
        for (const channelId of channelIds) {
          const entry: ChannelUsageEntry = {
            facilityId: facility.facilityId,
            facilityName: facility.name,
            slotLabel,
          };
          const list = map.get(channelId);
          if (list) list.push(entry);
          else map.set(channelId, [entry]);
        }
      }
    }
    return map;
  }

  /**
   * blockId → every facility that uses the block (an Automatic Block Signals
   * facility listing it, a panel with an entry for it), once per facility, in
   * facility record order.
   */
  private get blockUses(): Map<string, Array<{ facilityId: string; facilityName: string; kind: 'signals' | 'panel' }>> {
    const map = new Map<string, Array<{ facilityId: string; facilityName: string; kind: 'signals' | 'panel' }>>();
    for (const { facilityId, name, blockSignals, panel } of facilitiesStore.facilities) {
      const add = (blockId: string, kind: 'signals' | 'panel') => {
        const list = map.get(blockId) ?? [];
        if (list.some((use) => use.facilityId === facilityId)) return;
        list.push({ facilityId, facilityName: name, kind });
        map.set(blockId, list);
      };
      for (const block of blockSignals?.blocks ?? []) add(block.blockId, 'signals');
      for (const entry of panel?.entries ?? []) add(entry.blockId, 'panel');
    }
    return map;
  }

  /**
   * Map of channelId → everything that uses it: the slot usage of `channelUsageMap`
   * plus block uses (an Automatic Block Signals facility listing the block, a panel
   * with an entry for it), one entry per facility. The Channels panel's "Used by"
   * reads this; `channelUsageMap` stays slot-only because it drives the slot pickers
   * and a panel or signals facility only *uses* a block (Spec 021 / S2).
   */
  get channelUsedByMap(): Map<string, ChannelUsageEntry[]> {
    const map = new Map<string, ChannelUsageEntry[]>();
    for (const [channelId, entries] of this.channelUsageMap) map.set(channelId, [...entries]);
    for (const [blockId, uses] of this.blockUses) {
      const list = map.get(blockId) ?? [];
      for (const { facilityId, facilityName } of uses) {
        if (list.some((entry) => entry.facilityId === facilityId)) continue;
        list.push({ facilityId, facilityName, slotLabel: 'blocks' });
      }
      map.set(blockId, list);
    }
    return map;
  }

  /** Everything using `channelId` (see `channelUsedByMap`). */
  channelUsedBy(channelId: string): ChannelUsageEntry[] {
    return this.channelUsedByMap.get(channelId) ?? [];
  }

  /**
   * Unbound channels filtered by `role` (Spec 018 / S4 — D2: one-slot-
   * per-channel invariant). A channel is "unbound" when it does not
   * appear in any facility's slot bindings. The optional `excludeIds`
   * set lets Rebind include the currently-bound channel as the pre-
   * selected option even though it is technically bound.
   */
  unboundChannelsForRole(
    role: ChannelRole,
    opts?: { excludeIds?: ReadonlySet<string> },
  ): InformationChannel[] {
    const usage = this.channelUsageMap;
    const exclude = opts?.excludeIds;
    return channelsStore.channels.filter((ch) => {
      if (ch.role !== role) return false;
      if (usage.has(ch.id)) return exclude?.has(ch.id) ?? false;
      return true;
    });
  }

  /**
   * Named hardware-detected blocks available to the block-list editors, each with
   * its detector board and every Automatic Block Signals facility that lists it.
   */
  get detectedBlocks(): Array<{ blockId: string; name: string; board: string; facilities: string[] }> {
    const blockUses = this.blockUses;
    return channelsStore.channels
      .filter((channel) => channel.role === 'block-occupancy')
      .map((channel) => ({
        blockId: channel.id,
        name: channel.name,
        board: resolveNodeNameForKey(channel.binding.nodeKey),
        facilities: (blockUses.get(channel.id) ?? [])
          .filter((use) => use.kind === 'signals')
          .map((use) => use.facilityName),
      }));
  }

  /** Sources are snapshots of currently detected blocks in facility or detector input order. */
  get blockSources(): Array<{ id: string; label: string; blocks: Array<{ blockId: string; name: string }> }> {
    const detected = new Map(this.detectedBlocks.map((block) => [block.blockId, block]));
    const sources: Array<{ id: string; label: string; blocks: Array<{ blockId: string; name: string }> }> = [];
    for (const facility of facilitiesStore.facilities) {
      if (!facility.blockSignals) continue;
      const blocks = facility.blockSignals.blocks.flatMap(({ blockId }) => {
        const block = detected.get(blockId);
        return block ? [{ blockId, name: block.name }] : [];
      });
      if (blocks.length) sources.push({ id: `abs:${facility.facilityId}`, label: `${facility.name} · Automatic Block Signals`, blocks });
    }
    const boards = new Map<string, InformationChannel[]>();
    for (const channel of channelsStore.channels) {
      if (!detected.has(channel.id) || channel.binding.kind !== 'connectorInput') continue;
      const nodeKey = channel.binding.nodeKey;
      boards.set(nodeKey, [...(boards.get(nodeKey) ?? []), channel]);
    }
    for (const [nodeKey, channels] of boards) {
      channels.sort((a, b) => {
        if (a.binding.kind !== 'connectorInput' || b.binding.kind !== 'connectorInput') return 0;
        return a.binding.connector.localeCompare(b.binding.connector, undefined, { numeric: true })
          || a.binding.input - b.binding.input;
      });
      sources.push({ id: `board:${nodeKey}`, label: `${resolveNodeNameForKey(nodeKey)} · detector board`, blocks: channels.map((channel) => ({ blockId: channel.id, name: channel.name })) });
    }
    return sources;
  }

  /**
   * Spec 018 / S5 (D1) — eligible Direct Lamp Control rows for the
   * given style id, grouped by node, across every node in the roster
   * whose CDI tree declares a `Direct Lamp Control` segment.
   *
   * Today only `single-led-direct-lamp` resolves to non-empty groups.
   * Rows already claimed by a `lampRow`-binding channel are excluded;
   * `excludeChannelId` puts a row back into the picker when Rebind
   * needs it as the pre-selected option (Rebind on output is itself
   * deferred to S6; the opts shape is forward-compatible).
   *
   * Row labels reuse [`getInstanceDisplayName`] (the Config-tab helper):
   * when the row's `Lamp Description` field has a non-empty value the
   * label reads `"My Block 5 (7)"`, otherwise it falls back to
   * `instanceLabel` (`"Lamp 7"`). Draft and offline-pending edits to the
   * description flow through `makeValueResolver`, so a renamed-but-not-yet-
   * saved lamp shows the new name immediately.
   *
   * D5 deferral: this slice does NOT apply the constraint-based
   * filter (`Lamp Selection != "Used by Mast"`). When the future
   * `compute_active_styles` driver lands, that filter slots in here.
   */
  eligibleLampRowsForStyle(
    styleId: string,
    opts?: { excludeChannelId?: string },
  ): EligibleLampRowGroup[] {
    if (styleId !== 'single-led-direct-lamp') return [];

    const claims = new Set<string>();
    for (const ch of channelsStore.channels) {
      if (ch.binding.kind !== 'lampRow') continue;
      if (opts?.excludeChannelId && ch.id === opts.excludeChannelId) continue;
      claims.add(`${ch.binding.nodeKey}|${ch.binding.rowOrdinal}`);
    }

    const groups: EligibleLampRowGroup[] = [];
    for (const entry of nodeRoster.allEntries) {
      const tree = entry.tree;
      if (!tree) continue;
      const segment = tree.segments.find((s) => s.name === 'Direct Lamp Control');
      if (!segment) continue;
      const nodeName = resolveNodeNameForKey(entry.nodeKey);
      const nodeParts = resolveNodePartsForKey(entry.nodeKey);
      const resolveValue = makeValueResolver(tree.nodeId);
      const rows: EligibleLampRow[] = [];
      for (const instance of replicationInstances(segment.children, 'Lamp')) {
        const ordinal = instance.instance;
        if (claims.has(`${entry.nodeKey}|${ordinal}`)) continue;
        const rowLabel =
          instance.displayName ?? getInstanceDisplayName(instance, resolveValue);
        rows.push({
          nodeKey: entry.nodeKey,
          nodeName,
          rowOrdinal: ordinal,
          rowLabel,
        });
      }
      if (rows.length === 0) continue;
      groups.push({ nodeKey: entry.nodeKey, nodeName, nodeParts, rows });
    }
    return groups;
  }

  private _roleMatches(nodeId: string, leaf: LeafConfigNode, filter: EventRole): boolean {
    const effective = this.effectiveRole(nodeId, leaf);
    if (effective === null || effective === 'Ambiguous') return true;
    return effective === filter;
  }

  /**
   * Spec 018 / S6 (D5) — derived facility status from slot fullness.
   *
   * `'Wired'` iff, for every slot declared by the facility's template,
   * `facility.slotBindings[slot.label].length >= slot.minChannels`. Unknown
   * facility ids return `'Incomplete'` (defensive default). Slots with
   * `minChannels === 0` are always considered satisfied (forward-compat
   * with future optional slots — Block Indicator does not exercise this).
   *
   * This is the sole reader for the FacilityCard status pill per ADR-0004.
   */
  facilityStatus(facilityId: string): 'Wired' | 'Incomplete' {
    const facility = facilitiesStore.facilities.find((f) => f.facilityId === facilityId);
    if (!facility) return 'Incomplete';
    const template = behaviorTemplatesStore.findByTemplateId(facility.templateId);
    // If the template is missing we cannot verify fullness — default to Incomplete.
    if (!template) return 'Incomplete';
    for (const slot of template.slots) {
      const bound = facility.slotBindings[slot.label]?.length ?? 0;
      if (bound < slot.minChannels) return 'Incomplete';
    }
    return 'Wired';
  }

  /**
   * Spec 021 / S1+S2 — Panel card status. `Empty` when the panel lists no blocks;
   * `Incomplete` while an entry lacks a lamp (`needsLamp` counts them), its block is no
   * longer detected, its lamp's board is missing, or its lamp row has no Lamp Selection;
   * `Wired` otherwise.
   */
  panelStatus(facilityId: string): { status: 'Empty' | 'Incomplete' | 'Wired'; needsLamp: number } {
    const record = facilitiesStore.facilities.find((f) => f.facilityId === facilityId)?.panel?.entries ?? [];
    if (record.length === 0) return { status: 'Empty', needsLamp: 0 };
    const needsLamp = record.filter((entry) => !entry.lampChannelId).length;
    const cards = this.panelCardEntries(facilityId);
    const problem =
      needsLamp > 0 ||
      cards.some((entry) => entry.blockMissing || !entry.lamp || entry.lamp.boardMissing || entry.lamp.pin === null);
    return { status: problem ? 'Incomplete' : 'Wired', needsLamp };
  }

  /**
   * Spec 021 / S2 — the panel's entries in panel order, ready for the card. The block
   * name comes from the block-occupancy channel (blockId is the channel id). The lamp's
   * pin is the row's effective Lamp Selection (saved, draft, offline pending), never the
   * row number (D1); it is `null` when the board is missing or the row has no pin set.
   */
  panelCardEntries(facilityId: string): PanelCardEntry[] {
    const entries = facilitiesStore.facilities.find((f) => f.facilityId === facilityId)?.panel?.entries ?? [];
    return entries.map((entry) => {
      const block = channelsStore.channels.find((ch) => ch.id === entry.blockId);
      const lampChannel = entry.lampChannelId
        ? channelsStore.channels.find((ch) => ch.id === entry.lampChannelId)
        : undefined;
      const binding = lampChannel?.binding;
      let lamp: PanelCardEntry['lamp'] = null;
      if (lampChannel && binding?.kind === 'lampRow') {
        const tree = nodeRoster.allEntries.find((e) => e.nodeKey === binding.nodeKey)?.tree;
        const pin = tree ? this._lampSelection(tree, binding.rowOrdinal) : null;
        lamp = {
          channelId: lampChannel.id,
          nodeKey: binding.nodeKey,
          boardName: resolveNodeNameForKey(binding.nodeKey),
          boardMissing: !tree,
          pin,
          pinLabel: pin === null ? '' : signalOutputLabel(tree, pin),
        };
      }
      return {
        entryId: entry.entryId,
        blockId: entry.blockId,
        blockName: block?.name ?? '',
        blockMissing: !block,
        lamp,
      };
    });
  }

  // -- Managed-field mismatches (Spec 022 / S6) --
  //
  // Read-only status, not an edit layer: never part of `fieldChangeLayers`,
  // `dirtyBreakdown`, `isDirty` or `hasUnsavedLayer`. Data comes from
  // `mismatchRefreshOrchestrator` through `mismatchesStore`.

  /** Mismatches on one node's managed fields. */
  mismatchesForNode(nodeKey: string): MismatchDto[] {
    const key = toCanonicalNodeKey(nodeKey);
    return mismatchesStore.list.filter((m) => m.nodeKey === key);
  }

  /** Mismatches whose rule the given channel owns. */
  mismatchesForChannel(channelId: string): MismatchDto[] {
    return mismatchesStore.list.filter((m) => m.owner.kind === 'channel' && m.owner.channelId === channelId);
  }

  /** The pins an ABS signal channel's lamps use on its board; `undefined` for any other channel. */
  signalBoardPins(channelId: string): SignalBoardPins | undefined {
    return mismatchesStore.signalBoardPins[channelId];
  }

  /** Mismatches whose rule the given facility owns. */
  mismatchesForFacility(facilityId: string): MismatchDto[] {
    return mismatchesStore.list.filter((m) => m.owner.kind === 'facility' && m.owner.facilityId === facilityId);
  }

  /** Saved facilities that name this node but could not be checked. */
  uncheckedForNode(nodeKey: string): UncheckedFacilityDto[] {
    const key = toCanonicalNodeKey(nodeKey);
    return mismatchesStore.unchecked.filter((u) => u.nodeKeys.some((k) => toCanonicalNodeKey(k) === key));
  }

  /** The facility's could-not-be-checked state; empty when it was checked. */
  uncheckedForFacility(facilityId: string): UncheckedFacilityDto[] {
    return mismatchesStore.unchecked.filter((u) => u.facilityId === facilityId);
  }

  /** Panel lamps of this facility whose pin another owner also selects (informational). */
  pinClashesForFacility(facilityId: string): PinClashDto[] {
    return mismatchesStore.pinClashes.filter((c) => c.facilityId === facilityId);
  }

  /** The mismatch on this leaf, matched by space and address; `null` when the field is fine. */
  mismatchAt(
    nodeKey: string,
    leaf: Pick<LeafConfigNode, 'space' | 'address' | 'elementType' | 'constraints'>,
  ): { expected: string; explanations: string[]; owner: OwnerDto; mismatch: MismatchDto } | null {
    const hit = this.mismatchesForNode(nodeKey).find(
      (m) => m.kind === 'valueBreaksRule' && m.space === leaf.space && offsetHexToAddress(m.offset) === leaf.address,
    );
    if (!hit) return null;
    const expected = expectedText(hit, (raw) => formatSnapshotValue(raw, leaf.elementType, leaf.constraints?.mapEntries));
    return { expected, explanations: hit.explanations, owner: hit.owner, mismatch: hit };
  }

  /**
   * Everything the facility's cards and editors warn about, in one list:
   * mismatches (board value vs saved setting), pin clashes and a facility
   * that could not be checked. The wording is `facilityWarningText`.
   */
  facilityWarnings(facilityId: string): FacilityWarning[] {
    const facility = facilitiesStore.facilities.find((f) => f.facilityId === facilityId);
    const mismatches = this.mismatchesForFacility(facilityId).map((m): FacilityWarning => {
      const address = offsetHexToAddress(m.offset);
      const leaf = nodeTreeStore.getLeafByLocation(m.nodeKey, m.space, address);
      const show = (raw: string | null) =>
        formatSnapshotValue(raw, leaf?.elementType ?? 'string', leaf?.constraints?.mapEntries);
      return {
        kind: 'mismatch',
        nodeKey: m.nodeKey,
        space: m.space,
        address,
        label: this.mismatchFieldLabel(m),
        boardValue: show(m.effectiveValue),
        savedValue: expectedText(m, show),
        restorable: m.resolutions.includes('restore'),
        partName: m.owner.kind === 'facility' && m.owner.partId ? partNameOf(facility, m.owner.partId) : null,
        partId: m.owner.kind === 'facility' ? (m.owner.partId ?? null) : null,
        role: m.owner.kind === 'facility' ? (m.owner.role ?? null) : null,
      };
    });
    const pinClashes = this.pinClashesForFacility(facilityId).map((c): FacilityWarning => ({
      kind: 'pinClash',
      entryId: c.entryId,
      nodeKey: c.nodeKey,
      pin: c.pin,
      pinLabel: this.signalPinLabel(c.nodeKey, c.pin),
      claimant: c.claimant,
      claimantPartName: this.claimantPartName(c.claimant),
      claimantSignalType: this.claimantSignalType(c.claimant),
    }));
    const signalType = signalTypeOf(facilityId);
    const unchecked = this.uncheckedForFacility(facilityId).map((u): FacilityWarning => ({
      kind: 'unchecked',
      reason: u.reason,
      detail: u.detail,
      ...(u.partId
        ? { partId: u.partId, partName: partNameOf(facility, u.partId), lamp: u.lamp, ...(signalType ? { signalType } : {}) }
        : {}),
    }));
    return [...mismatches, ...pinClashes, ...unchecked];
  }

  /**
   * The name of the facility part (ABS signal, Panel entry's block) a pin claimant belongs to, from
   * its facility and part id; null when the claimant is outside Bowties or the part is gone.
   */
  claimantPartName(claimant: PinClaimant): string | null {
    if (!claimant.facility || !claimant.partId) return null;
    const facility = facilitiesStore.facilities.find((f) => f.facilityId === claimant.facility!.facilityId);
    return partNameOf(facility, claimant.partId);
  }

  /** The signal type of the facility a pin claimant belongs to, which names the claim's lamp; null outside Bowties. */
  claimantSignalType(claimant: PinClaimant): SignalType | null {
    return claimant.facility ? signalTypeOf(claimant.facility.facilityId) : null;
  }

  /** A mismatch's field label: the facility's domain role, else the element label, else the managed field's label, else its path. */
  mismatchFieldLabel(m: MismatchDto, managedFields: ManagedFieldSummaryDto | undefined = this.managedFieldsForNode(m.nodeKey)): string {
    if (m.owner.kind === 'facility' && m.owner.role) return fieldRoleText(m.owner.role, signalTypeOf(m.owner.facilityId));
    const described = m.elementPath ? describeChangedField(m.nodeKey, m.elementPath, m.effectiveValue, m.restoreValue) : null;
    const managed = managedFields
      ?.owners.flatMap((o) => o.fields)
      .find((f) => f.path === m.path)?.label;
    return described?.label ?? managed ?? m.path;
  }

  /** The node's managed fields by owner. `undefined` until loaded; the first read asks the orchestrator to load it. */
  managedFieldsForNode(nodeKey: string): ManagedFieldSummaryDto | undefined {
    const summary = mismatchesStore.managedFields(nodeKey);
    if (!summary) mismatchesStore.demandManagedFields(nodeKey);
    return summary;
  }

  /** The board name as the Panel card and Channels panel show it. */
  boardName(nodeKey: string): string {
    return resolveNodeNameForKey(nodeKey);
  }

  /** The pin label of a board's Lamp Selection as the panel card shows it; the selection itself when the board is not loaded. */
  signalPinLabel(nodeKey: string, lampSelection: number): string {
    const tree = nodeRoster.allEntries.find((e) => e.nodeKey === nodeKey)?.tree;
    return tree ? signalOutputLabel(tree, lampSelection) : `#${lampSelection}`;
  }

  /** Effective Lamp Selection of a Direct Lamp Control row; `null` when unset (0) or absent. */
  private _lampSelection(tree: NodeConfigTree, rowOrdinal: number): number | null {
    const segment = tree.segments.find((s) => s.name === 'Direct Lamp Control');
    const row = segment
      ? replicationInstances(segment.children, 'Lamp').find((instance) => instance.instance === rowOrdinal)
      : undefined;
    const leaf = row ? findLeafNamed(row.children, 'Lamp Selection') : undefined;
    if (!leaf) return null;
    const value = makeValueResolver(tree.nodeId)(leaf);
    return value?.type === 'int' && value.value > 0 ? value.value : null;
  }

  /**
   * Spec 020 / E5-T4 — per-board write outcome of a facility, derived from the
   * persisted Pending Change rows that carry its `origin.facilityId` (owner of
   * the rows: pendingChangesStore). Separate from `facilityStatus`, which gates
   * bowtie composition; the FacilityCard shows this beside it so a facility
   * with waiting writes is never shown as complete.
   */
  facilityWriteOutcome(facilityId: string): FacilityWriteOutcome & {
    boards: Array<FacilityWriteOutcome['boards'][number] & { nodeName: string }>;
  } {
    const outcome = facilityWriteOutcome(facilityId, pendingChangesStore.persistedRows);
    return {
      ...outcome,
      boards: outcome.boards.map((b) => ({ ...b, nodeName: resolveNodeNameForKey(b.nodeKey) })),
    };
  }
}

/** Spec 021 / S2 — one panel entry as the card shows it. */
export interface PanelCardEntry {
  entryId: string;
  blockId: string;
  blockName: string;
  blockMissing: boolean;
  lamp: null | {
    channelId: string;
    nodeKey: string;
    boardName: string;
    boardMissing: boolean;
    /** Effective Lamp Selection; `null` when the board is missing or no pin is set. */
    pin: number | null;
    pinLabel: string;
  };
}

function findLeafNamed(nodes: ConfigNode[], name: string): LeafConfigNode | undefined {
  for (const node of nodes) {
    if (isLeaf(node)) {
      if (node.name === name) return node;
    } else {
      const hit = findLeafNamed(node.children, name);
      if (hit) return hit;
    }
  }
  return undefined;
}

/** A single facility-slot consumer of a channel. */
export interface ChannelUsageEntry {
  facilityId: string;
  facilityName: string;
  slotLabel: string;
}

/** Spec 018 / S5 (D1) — one eligible Direct Lamp Control row, ready for the AddChannelPicker. */
export interface EligibleLampRow {
  nodeKey: string;
  nodeName: string;
  rowOrdinal: number;
  rowLabel: string;
}

/**
 * Spec 018 / S5 — eligible lamp rows grouped by their owning node. The picker
 * renders one section header per group so the user can tell which Signal-LCC a
 * row lives on; the row labels themselves drop the redundant node prefix.
 */
export interface EligibleLampRowGroup {
  nodeKey: string;
  nodeName: string;
  nodeParts: NodeDisplayParts;
  rows: EligibleLampRow[];
}

/**
 * Lightweight node-name resolver used inside `effectiveLayoutStore`.
 *
 * Falls back to a SNIP-based display because we can't import the canonical
 * `resolveNodeName` from `$lib/layout` (that module re-exports us, so the
 * import would be circular). The caller-supplied `nodeName` prop on the
 * route is still preferred when the result reaches the UI.
 */
function resolveNodeNameForKey(nodeKey: string): string {
  const entry = nodeRoster.allEntries.find((e) => e.nodeKey === nodeKey);
  if (!entry) return nodeIdToDisplayHex(nodeKey) || nodeKey;
  const snip = entry.info?.snip_data ?? null;
  const userName = snip?.user_name?.trim();
  if (userName) return userName;
  const model = snip?.model?.trim();
  if (model) return model;
  return nodeIdToDisplayHex(nodeKey) || nodeKey;
}

/**
 * Structured-parts variant for internal use — same circular-import
 * constraint as `resolveNodeNameForKey` above.
 */
function resolveNodePartsForKey(nodeKey: string): NodeDisplayParts {
  const entry = nodeRoster.allEntries.find((e) => e.nodeKey === nodeKey);
  if (!entry) return { name: nodeIdToDisplayHex(nodeKey) || nodeKey, model: null, manufacturer: null, isUserNamed: false };
  return resolveNodePartsFromSnip(nodeKey, entry.info);
}

/** Singleton effective-layout read model. */
export const effectiveLayoutStore = new EffectiveLayoutStore();
