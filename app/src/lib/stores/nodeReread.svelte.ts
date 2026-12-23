/**
 * nodeRereadStore — per-node session state of the Re-Read Node Configuration
 * workflow (Spec 022), keyed by canonical node key.
 *
 * Owner of the deterministic transitions only (start, progress, succeed, fail,
 * cancel, clearFlash). Cancel returns the node to the session it had before
 * the read; there is no cancelled status. The async sequencing (IPC, progress subscription, flash
 * timer) belongs to `nodeRereadOrchestrator`. A transition for a read id that
 * is no longer the node's current read is ignored, so a late event or a
 * superseded read cannot overwrite a newer session.
 *
 * Lifecycle: cleared on `resetForNewLayout`.
 */

import type { RereadFailure } from '$lib/api/reread';
import { toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';

/** One field the node changed, as the overview lists it. */
export interface NodeRereadChange {
  path: string;
  elementPath: string[];
  oldValue: string | null;
  newValue: string | null;
  /** Tree leaf path for card focus; empty when the leaf no longer exists. */
  treePath: string[];
}

export type NodeRereadResult =
  | { kind: 'noChanges'; valuesRead: number }
  | { kind: 'changed'; count: number; /** Changes whose new value breaks a managed rule. */ mismatchCount?: number; valuesRead: number; changes: NodeRereadChange[] };

export interface NodeRereadSession {
  status: 'reading' | 'succeeded' | 'failed';
  percentage: number;
  readId: string;
  result?: NodeRereadResult;
  reason?: RereadFailure;
  message?: string;
  /** Epoch ms until which the success flash is shown. */
  flashUntil?: number;
  /** On a reading session: the node's session before the read, restored on cancel. Never nested. */
  previous?: NodeRereadSession;
}

class NodeRereadStore {
  private _sessions = $state<Record<string, NodeRereadSession>>({});

  get(key: NodeKeyInput): NodeRereadSession | undefined {
    return this._sessions[toCanonicalNodeKey(key)];
  }

  isReading(key: NodeKeyInput): boolean {
    return this.get(key)?.status === 'reading';
  }

  /** True while any node is being re-read. */
  get anyReading(): boolean {
    return Object.values(this._sessions).some((s) => s.status === 'reading');
  }

  start(key: NodeKeyInput, readId: string): void {
    const existing = this.get(key);
    const previous = existing?.status === 'reading' ? existing.previous : existing;
    const session: NodeRereadSession = { status: 'reading', percentage: 0, readId };
    if (previous) session.previous = previous;
    this.#set(key, session);
  }

  progress(key: NodeKeyInput, readId: string, percentage: number): void {
    const current = this.#reading(key, readId);
    if (!current) return;
    this.#set(key, { ...current, percentage });
  }

  succeed(key: NodeKeyInput, readId: string, result: NodeRereadResult, flashUntil: number): void {
    const current = this.#reading(key, readId);
    if (!current) return;
    this.#set(key, { status: 'succeeded', percentage: 100, readId, result, flashUntil });
  }

  fail(key: NodeKeyInput, readId: string, reason: RereadFailure, message: string): void {
    const current = this.#reading(key, readId);
    if (!current) return;
    this.#set(key, { status: 'failed', percentage: current.percentage, readId, reason, message });
  }

  cancel(key: NodeKeyInput, readId: string): void {
    const current = this.#reading(key, readId);
    if (!current) return;
    if (current.previous) {
      this.#set(key, current.previous);
    } else {
      const { [toCanonicalNodeKey(key)]: _removed, ...rest } = this._sessions;
      this._sessions = rest;
    }
  }

  /** End the success flash: the row returns to its model text; the result stays for the overview. */
  clearFlash(key: NodeKeyInput, readId: string): void {
    const current = this.get(key);
    if (!current || current.readId !== readId || current.status !== 'succeeded') return;
    const { flashUntil: _ended, ...rest } = current;
    this.#set(key, rest);
  }

  /** Forget the "changed" summaries once their captured changes are no longer pending (Discard). */
  clearChangedResults(): void {
    this._sessions = Object.fromEntries(
      Object.entries(this._sessions).filter(([, s]) => s.result?.kind !== 'changed'),
    );
  }

  resetForNewLayout(): void {
    this._sessions = {};
  }

  #reading(key: NodeKeyInput, readId: string): NodeRereadSession | undefined {
    const current = this.get(key);
    return current && current.status === 'reading' && current.readId === readId ? current : undefined;
  }

  #set(key: NodeKeyInput, session: NodeRereadSession): void {
    this._sessions = { ...this._sessions, [toCanonicalNodeKey(key)]: session };
  }
}

export const nodeRereadStore = new NodeRereadStore();
