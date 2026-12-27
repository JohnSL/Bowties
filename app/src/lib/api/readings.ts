/**
 * IPC for the backend's live readings (ADR-0021).
 * Types mirror `app/src-tauri/src/readings.rs` (camelCase over IPC).
 */

import { invoke } from '@tauri-apps/api/core';

/** `clear` is both a block and a signal state; the channel's role says which. */
export type ReadingState = 'occupied' | 'clear' | 'lit' | 'unlit' | 'stop' | 'approach';

/** Why a channel has no state. */
export type ReadingReason =
  | 'boardNotFound'
  | 'boardOffline'
  | 'configNotRead'
  | 'eventsNotConfigured'
  | 'changesNotWritten'
  | 'noAnswer'
  | 'boardDoesNotKnow';

export type Reading = { channelId: string; appearanceCurrent: boolean } & (
  | { state: ReadingState; reason?: never }
  | { reason: ReadingReason; state?: never }
);

/** The whole picture. A channel with no entry has not been heard from. */
export interface ReadingsSnapshot {
  sequence: number;
  readings: Reading[];
}

/** For a screen that mounts after the last `readings-changed` event. */
export function getReadings(): Promise<ReadingsSnapshot> {
  return invoke('get_readings');
}
