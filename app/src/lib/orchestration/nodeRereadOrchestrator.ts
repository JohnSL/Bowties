/**
 * nodeRereadOrchestrator — owner of the per-node Re-Read Node Configuration
 * workflow (Spec 022): start a read under a fresh read id, follow its
 * `node-reread-progress`, map the backend result into `nodeRereadStore`, keep
 * `layoutNodeSnapshotsStore` in step with a persisted snapshot, cancel by read
 * id, and end the success flash.
 *
 * Applying changes to the captured layer is the backend's job (later slices);
 * this module only reports the outcome to the store.
 */

import { offsetHexToAddress } from '$lib/utils/editKey';
import {
  rereadNodeConfig,
  listenRereadProgress,
  type RereadProgressPayload,
  type RereadResult,
} from '$lib/api/reread';
import { cancelConfigReading } from '$lib/api/cdi';
import { nodeRereadStore } from '$lib/stores/nodeReread.svelte';
import { capturedChangesStore } from '$lib/stores/capturedChanges.svelte';
import { layoutNodeSnapshotsStore } from '$lib/stores/layoutNodeSnapshots.svelte';
import { toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';

/** How long the success message replaces the row's model text. */
export const REREAD_FLASH_MS = 3000;

export interface NodeRereadDeps {
  rereadNodeConfig: (nodeId: string, readId: string) => Promise<RereadResult>;
  cancelConfigReading: (readId: string) => Promise<void>;
  listenRereadProgress: (handler: (payload: RereadProgressPayload) => void) => Promise<() => void>;
  now: () => number;
  setTimer: (fn: () => void, ms: number) => void;
  newReadId: () => string;
}

const defaultDeps: NodeRereadDeps = {
  rereadNodeConfig,
  cancelConfigReading,
  listenRereadProgress,
  now: () => Date.now(),
  setTimer: (fn, ms) => { setTimeout(fn, ms); },
  newReadId: () => crypto.randomUUID(),
};

export class NodeRereadOrchestrator {
  readonly #deps: NodeRereadDeps;

  constructor(deps: NodeRereadDeps = defaultDeps) {
    this.#deps = deps;
  }

  /** Re-read one node. A node that is already reading is left alone. */
  async startReread(nodeKey: NodeKeyInput): Promise<void> {
    const key = toCanonicalNodeKey(nodeKey);
    if (nodeRereadStore.isReading(key)) return;

    const readId = this.#deps.newReadId();
    nodeRereadStore.start(key, readId);

    let unlisten: (() => void) | undefined;
    try {
      unlisten = await this.#deps.listenRereadProgress((payload) => {
        if (toCanonicalNodeKey(payload.nodeId) === key) {
          nodeRereadStore.progress(key, readId, payload.percentage);
        }
      });
      this.#applyResult(key, readId, await this.#deps.rereadNodeConfig(key, readId));
    } catch (e) {
      nodeRereadStore.fail(key, readId, 'readError', String(e));
    } finally {
      unlisten?.();
    }
  }

  /** Cancel this node's current read, if any, by its read id. */
  async cancelReread(nodeKey: NodeKeyInput): Promise<void> {
    const session = nodeRereadStore.get(nodeKey);
    if (!session || session.status !== 'reading') return;
    await this.#deps.cancelConfigReading(session.readId);
  }

  /** Try again after a failed or cancelled read. */
  retry(nodeKey: NodeKeyInput): Promise<void> {
    return this.startReread(nodeKey);
  }

  #applyResult(key: string, readId: string, result: RereadResult): void {
    switch (result.kind) {
      case 'cancelled':
        nodeRereadStore.cancel(key, readId);
        return;
      case 'failed':
        nodeRereadStore.fail(key, readId, result.reason, result.message);
        return;
      case 'complete': {
        if (result.outcome.hasLayoutChanges) {
          const changes = result.outcome.changes.map(({ path, elementPath, oldValue, newValue, treePath }) => ({
            path, elementPath, oldValue, newValue, treePath,
          }));
          if (result.staged) {
            capturedChangesStore.recordStaged(key, result.outcome.changes.map(({ space, offset, oldValue }) => ({
              space,
              address: offset === null ? null : offsetHexToAddress(offset),
              oldValue,
            })));
          }
          nodeRereadStore.succeed(key, readId, { kind: 'changed', count: changes.length, valuesRead: result.outcome.valuesRead, changes }, this.#flashDeadline());
        } else {
          if (result.nodeSnapshot) layoutNodeSnapshotsStore.replaceOne(result.nodeSnapshot);
          nodeRereadStore.succeed(key, readId, { kind: 'noChanges', valuesRead: result.outcome.valuesRead }, this.#flashDeadline());
        }
        this.#deps.setTimer(() => nodeRereadStore.clearFlash(key, readId), REREAD_FLASH_MS);
      }
    }
  }

  #flashDeadline(): number {
    return this.#deps.now() + REREAD_FLASH_MS;
  }
}

export const nodeRereadOrchestrator = new NodeRereadOrchestrator();
