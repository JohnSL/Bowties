/**
 * IPC wrappers for the Re-Read Node Configuration workflow (Spec 022).
 * Types mirror `app/src-tauri/src/reread/mod.rs` (camelCase over IPC).
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';
import type { OfflineNodeSnapshot } from '$lib/api/layout';
import type { PinClaimant, SignalLamp } from '$lib/api/signaling';

export type RereadFailure =
  | 'offline'
  | 'timeout'
  | 'readError'
  | 'cdiNotCached'
  | 'notEligible'
  | 'busy'
  | 'noLayout';

/** What a facility-written field is for, from the emit stage (contract `FieldRole`). */
export type FieldRoleDto =
  | { kind: 'signalLamp'; lamp: SignalLamp | 'unused'; lampIndex: number; aspect: 'stop' | 'approach' | 'clear' }
  | { kind: 'panelLamp'; field: 'pin' | 'onEvent' | 'offEvent' | 'description' };

/** Who requires a managed field's value. */
export type OwnerDto =
  | { kind: 'channel'; channelId: string; name: string; style: string }
  /**
   * `partId` names the producing facility part (ABS signalId, Panel entryId) and `role` the
   * domain role of the field, as data (the wording is `fieldRoleText`), on a mismatch.
   */
  | { kind: 'facility'; facilityId: string; name: string; partId?: string; role?: FieldRoleDto };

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

/** A saved facility whose expectations could not be built, so it was not checked. */
export interface UncheckedFacilityDto {
  facilityId: string;
  name: string;
  /** The nodes the facility's saved inputs name. */
  nodeKeys: string[];
  reason:
    | 'recordInconsistent'
    | 'signalWiringMissing'
    | 'signalLampMixed'
    | 'logicGroupMissing'
    | 'blockChannelMissing'
    | 'occupancyEventsMissing'
    | 'aspectEventsMissing'
    | 'linkAddressMissing'
    | 'nodeTreeMissing'
    | 'unsupportedScope';
  detail: string;
  /** The signal (facility part id) the reason is about, when known. */
  partId?: string;
  /** The lamp the reason is about, when known. */
  lamp?: SignalLamp;
}

/** A panel lamp whose pin another owner also selects (informational). */
export interface PinClashDto {
  facilityId: string;
  entryId: string;
  nodeKey: string;
  pin: number;
  /** Who else holds the pin. */
  claimant: PinClaimant;
}

/** The layout check: mismatches, facilities that could not be checked, and pin clashes. */
export interface LayoutCheckDto {
  mismatches: MismatchDto[];
  unchecked: UncheckedFacilityDto[];
  pinClashes: PinClashDto[];
  /** Each ABS signal channel's lamp pins on its board, keyed by channel id. */
  signalBoardPins?: Record<string, SignalBoardPins>;
}

/** The pins an ABS signal's lamps use on its board. */
export type SignalBoardPins = Array<{
  lamp: SignalLamp;
  /** `null` when the lamp is not settled on one pin. */
  pin: number | null;
}>;

/** The layout check for the open layout; all lists empty when none is open. */
export async function getLayoutMismatches(): Promise<LayoutCheckDto> {
  return await invoke<LayoutCheckDto>('get_layout_mismatches');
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
