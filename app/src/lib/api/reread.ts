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

/** Who requires a managed field's value. */
export type OwnerDto =
  | { kind: 'channel'; channelId: string; name: string; style: string }
  | { kind: 'facility'; facilityId: string; name: string };

export type MismatchRuleDto =
  | { kind: 'fixed'; value: string }
  | { kind: 'restricted'; allowed: string[] }
  | { kind: 'notIn'; denied: string[] };

/** One managed field whose value breaks its owner's rule (or is missing). */
export interface MismatchDto {
  nodeKey: string;
  path: string;
  space: number;
  /** Hex string, e.g. `0x00000010`. */
  offset: string;
  /** Tree leaf path card focus expects; null for `fieldMissing`. */
  elementPath: string[] | null;
  kind: 'valueBreaksRule' | 'fieldMissing';
  effectiveValue: string | null;
  rule: MismatchRuleDto;
  owner: OwnerDto;
  restoreValue: string | null;
  resolutions: ('restore' | 'changeSetup' | 'leave')[];
  explanations: string[];
}

export interface ManagedFieldSummaryDto {
  owners: { owner: OwnerDto; fields: { path: string; label: string }[] }[];
}

export interface LayoutStateChangedPayload {
  /** App-wide monotonic counter; latest wins. */
  revision: number;
}

export interface GroupedChangeDto {
  path: string;
  space: number | null;
  offset: string | null;
  oldValue: string | null;
  newValue: string | null;
  group: 'unmanaged' | 'managedCompatible' | 'mismatch';
  hidden: boolean;
  owner?: OwnerDto;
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

/** Every managed-field mismatch in the open layout; empty when none is open. */
export async function getLayoutMismatches(): Promise<MismatchDto[]> {
  return await invoke<MismatchDto[]>('get_layout_mismatches');
}

/** The node's managed fields grouped by owner. */
export async function getManagedFields(nodeKey: NodeKeyInput): Promise<ManagedFieldSummaryDto> {
  return await invoke<ManagedFieldSummaryDto>('get_managed_fields', { nodeKey: toCanonicalNodeKey(nodeKey) });
}

/** Subscribe to `layout-state-changed`. Resolves to the unlisten function. */
export async function listenLayoutStateChanged(
  handler: (payload: LayoutStateChangedPayload) => void,
): Promise<UnlistenFn> {
  return await listen<LayoutStateChangedPayload>('layout-state-changed', (event) => handler(event.payload));
}
