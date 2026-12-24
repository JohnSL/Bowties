/**
 * IPC wrappers for the Write Layout to Boards workflow (Spec 023).
 * Types mirror `app/src-tauri/src/board_write/` (camelCase over IPC).
 */

import { invoke } from '@tauri-apps/api/core';

export type BoardDto = { nodeKey: string } & (
  | { status: 'ready' }
  | { status: 'skipped'; reason: string }
  | { status: 'notRead'; reason: string }
);

export type CompareResult =
  | { kind: 'complete'; boards: BoardDto[] }
  | { kind: 'cancelled' }
  | { kind: 'failed'; message: string };

/** Compare the open layout with its boards. `runId` is what `cancelConfigReading` accepts. */
export function compareLayoutToBoards(runId: string): Promise<CompareResult> {
  return invoke<CompareResult>('compare_layout_to_boards', { runId });
}
