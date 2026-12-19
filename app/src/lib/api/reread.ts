/**
 * IPC wrappers for the Re-Read Node Configuration workflow (Spec 022).
 * Types mirror `app/src-tauri/src/reread/mod.rs` (camelCase over IPC).
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';
import type { OfflineNodeSnapshot } from '$lib/api/layout';

export type RereadFailure =
  | 'offline'
  | 'timeout'
  | 'readError'
  | 'cdiNotCached'
  | 'notEligible'
  | 'busy'
  | 'noLayout';

export interface GroupedChangeDto {
  path: string;
  space: number | null;
  offset: string | null;
  oldValue: string | null;
  newValue: string | null;
  group: string;
  hidden: boolean;
  elementPath: string[];
  /** Tree leaf path card focus expects (`seg:N`, `elem:N`, ...); empty for removed leaves. */
  treePath: string[];
}

export interface RereadDispositionDto {
  changeId: string;
  status: 'alreadyApplied' | 'conflict';
  reason?: string;
}

export interface RereadOutcomeDto {
  nodeKey: string;
  valuesRead: number;
  cdiChanged: boolean;
  changes: GroupedChangeDto[];
  addedPaths: string[];
  removedPaths: string[];
  dispositions: RereadDispositionDto[];
  bowtieEffects: unknown[];
  bowtieRemovals: string[];
  hasLayoutChanges: boolean;
}

export type RereadResult =
  | {
      kind: 'complete';
      outcome: RereadOutcomeDto;
      staged: boolean;
      capturedAtPersisted: boolean;
      /** The whole persisted snapshot; present only when `capturedAtPersisted`. */
      nodeSnapshot?: OfflineNodeSnapshot | null;
    }
  | { kind: 'failed'; reason: RereadFailure; message: string }
  | { kind: 'cancelled' };

export interface RereadProgressPayload {
  nodeId: string;
  elementsRead: number;
  totalElements: number;
  percentage: number;
}

/** Re-read one node. `readId` is the handle `cancelConfigReading` accepts. */
export async function rereadNodeConfig(nodeId: NodeKeyInput, readId: string): Promise<RereadResult> {
  return await invoke<RereadResult>('reread_node_config', {
    nodeId: toCanonicalNodeKey(nodeId),
    readId,
  });
}

/** Subscribe to `node-reread-progress`. Resolves to the unlisten function. */
export async function listenRereadProgress(
  handler: (payload: RereadProgressPayload) => void,
): Promise<UnlistenFn> {
  return await listen<RereadProgressPayload>('node-reread-progress', (event) => handler(event.payload));
}
