/**
 * layoutNodeSnapshotsStore — the saved node snapshots of the open layout
 * (backend `open`/`save` results), keyed by canonical NodeKey.
 *
 * Promoted from a `+page.svelte` `$state` so the layout facade
 * (`effectiveNodeStore.savedReadAt`) and the sync-session disconnect
 * rehydration share one reactive source (ADR-0011).
 *
 * Writers: the open and save workflows, from backend results only
 * (`replace`). Readers go through the facade or the sync-session wiring.
 *
 * Lifecycle: cleared on `resetForNewLayout`. It deliberately has NO
 * `resetForFreshLiveSession` hook: disconnect rehydrates the offline
 * tree from these snapshots.
 */

import type { OfflineNodeSnapshot } from '$lib/api/layout';
import { toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';

class LayoutNodeSnapshotsStore {
  private _snapshots = $state<OfflineNodeSnapshot[]>([]);

  get snapshots(): readonly OfflineNodeSnapshot[] {
    return this._snapshots;
  }

  get hasAny(): boolean {
    return this._snapshots.length > 0;
  }

  get(key: NodeKeyInput): OfflineNodeSnapshot | undefined {
    const canonical = toCanonicalNodeKey(key);
    return this._snapshots.find((s) => toCanonicalNodeKey(s.nodeKey) === canonical);
  }

  /** Replace wholesale from a backend open/save result. */
  replace(snapshots: readonly OfflineNodeSnapshot[]): void {
    this._snapshots = [...snapshots];
  }

  clear(): void {
    if (this._snapshots.length === 0) return;
    this._snapshots = [];
  }

  resetForNewLayout(): void {
    this.clear();
  }
  // No resetForFreshLiveSession: disconnect rehydrates from these snapshots.
}

export const layoutNodeSnapshotsStore = new LayoutNodeSnapshotsStore();
