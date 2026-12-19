/**
 * capturedChangesStore — unsaved re-read changes (Spec 022 S4), keyed by
 * canonical node key. The backend holds the captured trees and dispositions;
 * this store mirrors the per-node counts and changed fields so the Dirty Aggregation seam
 * (`dirtyBreakdown.capturedChanges`) can report them.
 *
 * Lifecycle: `clear()` after a successful Save; `discard()` asks the backend
 * to drop the captures and then clears; `resetForNewLayout()` clears.
 */

import { discardCapturedChanges } from '$lib/api/layout';
import { toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';

/**
 * One changed field of a re-read. A change with a null space or address (an
 * added or removed leaf) counts toward the total but has no field marker.
 */
export interface StagedField {
  space: number | null;
  address: number | null;
  /** Raw snapshot string of the value the layout last saved; null when none. */
  oldValue?: string | null;
}

interface NodeCapture {
  count: number;
  /** `space:address` for each changed field that has a location. */
  fields: string[];
  /** Saved (pre-read) raw value per `space:address`. */
  saved: Record<string, string | null>;
}

const fieldId = (space: number, address: number) => `${space}:${address}`;

class CapturedChangesStore {
  private _byNode = $state<Record<string, NodeCapture>>({});

  /** Replace the staged changes for a node; an empty list removes the node. */
  recordStaged(nodeKey: NodeKeyInput, fields: StagedField[]): void {
    const key = toCanonicalNodeKey(nodeKey);
    const next = { ...this._byNode };
    if (fields.length > 0) {
      const saved: Record<string, string | null> = {};
      for (const f of fields) {
        if (f.space !== null && f.address !== null) saved[fieldId(f.space, f.address)] = f.oldValue ?? null;
      }
      next[key] = {
        saved,
        count: fields.length,
        fields: fields.flatMap((f) =>
          f.space === null || f.address === null ? [] : [fieldId(f.space, f.address)]),
      };
    } else {
      delete next[key];
    }
    this._byNode = next;
  }

  hasChangesFor(nodeKey: NodeKeyInput): boolean {
    return (this._byNode[toCanonicalNodeKey(nodeKey)]?.count ?? 0) > 0;
  }

  /** True when a re-read changed the field at this space and address. */
  hasChangeAt(nodeKey: NodeKeyInput, space: number, address: number): boolean {
    return this._byNode[toCanonicalNodeKey(nodeKey)]?.fields.includes(fieldId(space, address)) ?? false;
  }

  /** The value the layout last saved for a re-read-changed field; undefined when not changed. */
  savedValueAt(nodeKey: NodeKeyInput, space: number, address: number): { raw: string | null } | undefined {
    const saved = this._byNode[toCanonicalNodeKey(nodeKey)]?.saved;
    const id = fieldId(space, address);
    return saved && id in saved ? { raw: saved[id] } : undefined;
  }

  get nodeKeys(): string[] {
    return Object.keys(this._byNode).sort();
  }

  /** Total staged changes across nodes (Dirty Aggregation bucket). */
  get editCount(): number {
    return Object.values(this._byNode).reduce((sum, n) => sum + n.count, 0);
  }

  clear(): void {
    this._byNode = {};
  }

  /** Drop the backend's unsaved captures, then the local mirror. */
  async discard(): Promise<void> {
    await discardCapturedChanges();
    this.clear();
  }

  resetForNewLayout(): void {
    this.clear();
  }

  /**
   * Dispatched only when no layout is loaded (disconnect/reconnect). The live
   * roster the captures belong to is dropped then, so the staged changes have
   * nothing to apply to; clear the mirror like the other edit stores do.
   */
  resetForFreshLiveSession(): void {
    this.clear();
  }
}

export const capturedChangesStore = new CapturedChangesStore();
