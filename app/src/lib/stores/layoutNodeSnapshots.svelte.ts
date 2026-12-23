/**
 * layoutNodeSnapshotsStore — the saved node snapshots of the open layout
 * (backend `open`/`save` results), keyed by canonical NodeKey.
 *
 * Promoted from a `+page.svelte` `$state` so the layout facade
 * (`effectiveNodeStore.savedReadAt`) and the sync-session disconnect
 * rehydration share one reactive source (ADR-0011).
 *
 * Writers: the open and save workflows, and the re-read orchestrator, from
 * backend results only (`replace`, `replaceOne`: always a whole snapshot).
 * Readers go through the facade or the sync-session wiring.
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

  /**
   * Replace (or append) one entry by canonical key with a whole snapshot the
   * backend returned (e.g. a re-read's persisted `capturedAt` update).
   */
  replaceOne(snapshot: OfflineNodeSnapshot): void {
    const canonical = toCanonicalNodeKey(snapshot.nodeKey);
    const index = this._snapshots.findIndex((s) => toCanonicalNodeKey(s.nodeKey) === canonical);
    if (index === -1) {
      this._snapshots = [...this._snapshots, snapshot];
      return;
    }
    this._snapshots = this._snapshots.map((s, i) => (i === index ? snapshot : s));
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
