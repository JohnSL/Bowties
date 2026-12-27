/**
 * IPC for the backend's live readings (ADR-0021).
 * Types mirror `app/src-tauri/src/readings.rs` (camelCase over IPC).
 */

import { invoke } from '@tauri-apps/api/core';

export type ReadingState = 'occupied' | 'clear' | 'lit' | 'unlit';

/** Why a channel can't be asked. */
export type ReadingReason = 'configNotRead' | 'eventsNotConfigured';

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
