/**
 * mismatchesStore — the layout's managed-field mismatches and the per-node
 * managed-field summaries (Spec 022 S6), as the backend derives them.
 *
 * Holds data only. `mismatchRefreshOrchestrator` is the sole writer; it
 * fetches after draft pushes and `layout-state-changed`. `replace` applies the
 * latest revision only, so a slow earlier response cannot overwrite a newer one.
 *
 * Lifecycle: cleared on `resetForNewLayout`.
 */

import type { ManagedFieldSummaryDto, MismatchDto } from '$lib/api/reread';
import { toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';

class MismatchesStore {
  private _list = $state<MismatchDto[]>([]);
  private _managed = $state<Record<string, ManagedFieldSummaryDto>>({});
  private _revision = $state(-1);
  /** Set by `mismatchRefreshOrchestrator`; asks it to load a node's summary. */
  private _demandHandler: ((key: string) => void) | null = null;

  get list(): MismatchDto[] { return this._list; }
  /** Last applied revision; -1 before any. */
  get revision(): number { return this._revision; }

  /** Install the list unless `revision` is older than the one applied. Returns whether it applied. */
  replace(list: MismatchDto[], revision: number): boolean {
    if (revision < this._revision) return false;
    this._list = list;
    this._revision = revision;
    return true;
  }

  managedFields(key: NodeKeyInput): ManagedFieldSummaryDto | undefined {
    return this._managed[toCanonicalNodeKey(key)];
  }

  setDemandHandler(handler: ((key: string) => void) | null): void {
    this._demandHandler = handler;
  }

  /** A read found no summary for the node: ask the owner to load it. No state is written here. */
  demandManagedFields(key: NodeKeyInput): void {
    this._demandHandler?.(toCanonicalNodeKey(key));
  }

  setManagedFields(key: NodeKeyInput, summary: ManagedFieldSummaryDto): void {
    this._managed = { ...this._managed, [toCanonicalNodeKey(key)]: summary };
  }

  invalidateManagedFields(): void {
    this._managed = {};
  }

  reset(): void {
    this._list = [];
    this._managed = {};
    this._revision = -1;
  }

  resetForNewLayout(): void {
    this.reset();
  }
}

export const mismatchesStore = new MismatchesStore();
