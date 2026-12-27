import { listChannels, type ChannelBinding, type ChannelRole, type InformationChannel } from '$lib/api/channels';
import type { LayoutEditDelta } from '$lib/types/bowtie';
import { deepEqual } from '$lib/utils/deepEqual';

/**
 * Hardware-locality grouping key for the Spec 018 / S3 Channels panel.
 * `connectorInput` channels group per (node, connector); `lampRow` channels
 * group per (node, "direct-lamp-control") so S5's lamp-indicator channels
 * land in their own subsystem row without further changes; `signalLccOutputs`
 * channels group per (node, "signal-lcc") (Spec 020 / E1a).
 */
export function hardwareGroupKey(channel: InformationChannel): string {
  switch (channel.binding.kind) {
    case 'connectorInput':
      return `${channel.binding.nodeKey}|connector:${channel.binding.connector}`;
    case 'lampRow':
      return `${channel.binding.nodeKey}|direct-lamp-control`;
    case 'signalLccOutputs':
      return `${channel.binding.nodeKey}|signal-lcc`;
  }
}

class ChannelsStore {
  /** Channels loaded from disk (baseline). */
  private _baseline = $state<InformationChannel[]>([]);
  /**
   * Channels created in-memory since last save. Populated by both the
   * hardware-owned auto-create path (BOD daughterboard selection) and
   * `createUserOwnedChannel`. Both are emitted from `collectDeltas` as
   * `createChannel` deltas so all channel edits ride one atomic save
   * (ADR-0002 fold).
   */
  private _pendingCreations = $state<InformationChannel[]>([]);
  /** Pending renames: channel ID → new name. */
  private _pendingRenames = $state<Map<string, string>>(new Map());
  /** IDs of baseline channels pending deletion. */
  private _pendingDeletions = $state<Set<string>>(new Set());
  /**
   * Pending rebinds: channel ID → replacement binding (Spec 020 / E2a), with
   * `style` only when it differs from the saved style (Spec 024 / S5).
   */
  private _pendingBindings = $state<Map<string, { binding: ChannelBinding; style?: string }>>(new Map());
  private _loading = $state(false);

  /** All channels: baseline (minus deletions) + pending creations, with pending renames applied. */
  get channels(): InformationChannel[] {
    const base = this._pendingDeletions.size > 0
      ? this._baseline.filter((ch) => !this._pendingDeletions.has(ch.id))
      : this._baseline;
    const raw = [...base, ...this._pendingCreations];
    if (this._pendingRenames.size === 0 && this._pendingBindings.size === 0) return raw;
    return raw.map((ch) => {
      const newName = this._pendingRenames.get(ch.id);
      const rebind = this._pendingBindings.get(ch.id);
      if (newName === undefined && rebind === undefined) return ch;
      return {
        ...ch,
        ...(newName !== undefined ? { name: newName } : {}),
        ...rebind,
      };
    });
  }

  get loading(): boolean {
    return this._loading;
  }

  get isEmpty(): boolean {
    return this.channels.length === 0;
  }

  /** Group channels by their role (Spec 018 / S2 — ADR-0013). */
  get grouped(): Map<string, InformationChannel[]> {
    const map = new Map<string, InformationChannel[]>();
    for (const ch of this.channels) {
      const group = map.get(ch.role) ?? [];
      group.push(ch);
      map.set(ch.role, group);
    }
    return map;
  }

  /**
   * Group channels by hardware locality for the Spec 018 / S3 Channels panel.
   * Key shape is `${nodeKey}|${subsystemKey}` where `subsystemKey` is
   * `connector:${connector}` for `connectorInput` bindings and
   * `direct-lamp-control` for `lampRow` bindings (S5). Insertion-ordered
   * iteration follows the order channels first land in `channels`.
   */
  get groupedByHardware(): Map<string, InformationChannel[]> {
    const map = new Map<string, InformationChannel[]>();
    for (const ch of this.channels) {
      const key = hardwareGroupKey(ch);
      const group = map.get(key) ?? [];
      group.push(ch);
      map.set(key, group);
    }
    return map;
  }

  // ── ADR-0012: Draft lifecycle ───────────────────────────────────────────

  /** Whether there are unsaved channel changes (creations, renames, or deletions). */
  get isDirty(): boolean {
    return (
      this._pendingCreations.length > 0 ||
      this._pendingRenames.size > 0 ||
      this._pendingBindings.size > 0 ||
      this._pendingDeletions.size > 0
    );
  }

  /** Count of pending channel edits (creations + renames + deletions). */
  get editCount(): number {
    return (
      this._pendingCreations.length +
      this._pendingRenames.size +
      this._pendingBindings.size +
      this._pendingDeletions.size
    );
  }

  /** Return the pending channels to persist at save time. */
  get pendingCreations(): InformationChannel[] {
    return this._pendingCreations;
  }

  /** Return the pending renames to flush at save time. */
  get pendingRenames(): Map<string, string> {
    return this._pendingRenames;
  }

  /** Return the IDs of baseline channels pending deletion for save flush. */
  get pendingDeletions(): Set<string> {
    return this._pendingDeletions;
  }

  /** Revert all pending channel edits (discard). */
  discard(): void {
    this._pendingCreations = [];
    this._pendingRenames = new Map();
    this._pendingBindings = new Map();
    this._pendingDeletions = new Set();
  }

  /**
   * After a successful save, the backend returns the full channel list
   * which becomes the new baseline; pending edits are cleared.
   */
  hydrateBaseline(channels: InformationChannel[]): void {
    this._baseline = channels;
    this._pendingCreations = [];
    this._pendingRenames = new Map();
    this._pendingBindings = new Map();
    this._pendingDeletions = new Set();
  }

  // ── Operations ──────────────────────────────────────────────────────────

  /** Load channels from backend. Called during layout open. */
  async loadChannels(): Promise<void> {
    this._loading = true;
    try {
      this._baseline = await listChannels();
      this._pendingCreations = [];
      this._pendingRenames = new Map();
      this._pendingBindings = new Map();
      this._pendingDeletions = new Set();
    } finally {
      this._loading = false;
    }
  }

  /**
   * Add channels to the pending creations (in-memory only).
   * Called by the orchestrator's step 4 after auto-create.
   */
  addPendingChannels(channels: InformationChannel[]): void {
    this._pendingCreations = [...this._pendingCreations, ...channels];
  }

  /**
   * User-owned channel creation. Constructs a channel with
   * `ownership: 'user-owned'`, appends it to the same pending-creation
   * bucket as hardware-owned channels, and returns it so the caller
   * (orchestrator) can immediately attach it to a facility slot in the
   * same draft transaction. Both variants emit `createChannel` deltas at
   * save time.
   */
  createUserOwnedChannel(opts: {
    role: ChannelRole;
    style: string;
    binding: ChannelBinding;
    name: string;
  }): InformationChannel {
    const channel: InformationChannel = {
      id: crypto.randomUUID(),
      name: opts.name,
      role: opts.role,
      style: opts.style,
      ownership: 'user-owned',
      binding: opts.binding,
    };
    this._pendingCreations = [...this._pendingCreations, channel];
    return channel;
  }

  /**
   * Reverse of `createUserOwnedChannel`. If the channel is still in the
   * in-session pending-creations bucket, drop it there (and clear any
   * pending rename) so no delta is emitted. Otherwise route through the
   * standard delete path so a previously-persisted user-owned channel
   * gets a baseline deletion on the next save.
   */
  removeUserOwnedChannel(id: string): void {
    const draftIdx = this._pendingCreations.findIndex((ch) => ch.id === id);
    if (draftIdx >= 0) {
      this._pendingCreations = this._pendingCreations.filter((ch) => ch.id !== id);
      if (this._pendingRenames.has(id)) {
        const next = new Map(this._pendingRenames);
        next.delete(id);
        this._pendingRenames = next;
      }
      return;
    }
    this.deleteChannels([id]);
  }

  /**
   * Emit `LayoutEditDelta`s for every pending channel edit. All three
   * variants — create, rename, delete — travel `save_layout_directory`
   * as part of one atomic delta list (ADR-0002 atomic-save fold).
   */
  collectDeltas(): LayoutEditDelta[] {
    const deltas: LayoutEditDelta[] = [];
    for (const channel of this._pendingCreations) {
      deltas.push({ type: 'createChannel', channel });
    }
    for (const [channelId, newName] of this._pendingRenames) {
      deltas.push({ type: 'renameChannel', channelId, newName });
    }
    for (const [channelId, rebind] of this._pendingBindings) {
      deltas.push({ type: 'setChannelBinding', channelId, ...rebind });
    }
    for (const channelId of this._pendingDeletions) {
      deltas.push({ type: 'deleteChannel', channelId });
    }
    return deltas;
  }

  /**
   * Rename a channel in-memory. Empty/whitespace-only names are rejected.
   * No-op if the new name equals the current effective name (ADR-0012).
   * If the new name matches the baseline name, the pending rename is removed
   * (the user reverted their edit).
   * Returns true if the rename was accepted, false if rejected or no-op.
   */
  renameChannel(id: string, newName: string): boolean {
    const trimmed = newName.trim();
    if (trimmed.length === 0) return false;
    // ADR-0012: suppress no-op renames against the effective view
    const effective = this.channels.find((ch) => ch.id === id);
    if (effective && effective.name === trimmed) return false;
    // If the user reverted to the baseline name, remove the pending rename
    const baseline = this._baseline.find((ch) => ch.id === id);
    if (baseline && baseline.name === trimmed) {
      if (this._pendingRenames.has(id)) {
        const next = new Map(this._pendingRenames);
        next.delete(id);
        this._pendingRenames = next;
      }
      return true;
    }
    this._pendingRenames = new Map(this._pendingRenames).set(id, trimmed);
    return true;
  }

  /**
   * Replace a channel's whole binding, and optionally its style, in-memory
   * (Spec 020 / E2a, Spec 024 / S5). An omitted style keeps the current one.
   * No-op suppression (ADR-0012): equal to the effective binding and style →
   * nothing recorded; equal to the saved ones → any pending rebind is dropped.
   * A channel still in pending creations is updated in place (its
   * `createChannel` delta carries the new values). Returns true when the
   * effective binding or style changed.
   */
  rebindChannel(id: string, binding: ChannelBinding, style?: string): boolean {
    const effective = this.channels.find((ch) => ch.id === id);
    if (!effective) return false;
    const nextStyle = style ?? effective.style;
    if (deepEqual(effective.binding, binding) && effective.style === nextStyle) return false;

    const creationIdx = this._pendingCreations.findIndex((ch) => ch.id === id);
    if (creationIdx >= 0) {
      const next = this._pendingCreations.slice();
      next[creationIdx] = { ...next[creationIdx], binding, style: nextStyle };
      this._pendingCreations = next;
      return true;
    }

    const baseline = this._baseline.find((ch) => ch.id === id);
    const next = new Map(this._pendingBindings);
    const styleChanged = baseline?.style !== nextStyle;
    if (baseline && deepEqual(baseline.binding, binding) && !styleChanged) next.delete(id);
    else next.set(id, { binding, ...(styleChanged ? { style: nextStyle } : {}) });
    this._pendingBindings = next;
    return true;
  }

  /**
   * Mark channels for deletion (in-memory only, per ADR-0012).
   * Channels that are pending creations are removed immediately;
   * baseline channels are tracked in _pendingDeletions for save flush.
   */
  deleteChannels(ids: string[]): void {
    const idSet = new Set(ids);
    // Remove any that are still in pending creations (never persisted)
    const removedFromCreations = this._pendingCreations.filter((ch) => idSet.has(ch.id));
    if (removedFromCreations.length > 0) {
      this._pendingCreations = this._pendingCreations.filter((ch) => !idSet.has(ch.id));
    }
    // Track baseline channels as pending deletions
    const baselineIds = this._baseline.filter((ch) => idSet.has(ch.id)).map((ch) => ch.id);
    if (baselineIds.length > 0) {
      this._pendingDeletions = new Set([...this._pendingDeletions, ...baselineIds]);
    }
    if (this._pendingBindings.size > 0) {
      const nextBindings = new Map(this._pendingBindings);
      for (const id of ids) nextBindings.delete(id);
      this._pendingBindings = nextBindings;
    }
    // Clean up any renames for deleted channels
    if (this._pendingRenames.size > 0) {
      const nextRenames = new Map(this._pendingRenames);
      for (const id of ids) {
        nextRenames.delete(id);
      }
      this._pendingRenames = nextRenames;
    }
  }

  /** Set channels directly (used after save hydration). */
  setChannels(channels: InformationChannel[]): void {
    this._baseline = channels;
    this._pendingCreations = [];
    this._pendingRenames = new Map();
    this._pendingBindings = new Map();
    this._pendingDeletions = new Set();
  }

  /** Clear all channel state. Called on layout close. */
  reset(): void {
    this._baseline = [];
    this._pendingCreations = [];
    this._pendingRenames = new Map();
    this._pendingBindings = new Map();
    this._pendingDeletions = new Set();
    this._loading = false;
  }

  resetForNewLayout(): void {
    this.reset();
  }
}

export const channelsStore = new ChannelsStore();
