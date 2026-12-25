/**
 * IPC wrappers for the Write Layout to Boards workflow (Spec 023).
 * Types mirror `app/src-tauri/src/board_write/` (camelCase over IPC).
 */

import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { LeafType } from '$lib/types/nodeTree';

/** One field whose value differs between the board and the layout. */
export interface FieldDifferenceDto {
  path: string[];
  space: number;
  /** Hex string, e.g. `0x00000010`. */
  offset: string;
  elementType: LeafType;
  boardValue: string;
  layoutValue: string;
}

export type BoardDto = { nodeKey: string } & (
  | { status: 'compared'; differences: FieldDifferenceDto[]; notComparableCount: number }
  | { status: 'skipped'; reason: string }
  | { status: 'notRead'; reason: string }
);

export type CompareResult =
  | { kind: 'complete'; boards: BoardDto[] }
  | { kind: 'cancelled' }
  | { kind: 'failed'; message: string };

/** What the overwrite did to one board. */
export interface BoardWriteDto {
  nodeKey: string;
  /** Differences found by the comparison. */
  total: number;
  written: number;
  failures: { path: string[]; message: string }[];
  updateCompleteError?: string;
}

export type WriteResult =
  | { kind: 'finished'; boards: BoardWriteDto[] }
  /** Nothing was written. */
  | { kind: 'failed'; message: string };

/** `board-write-progress` payload. */
export type BoardWriteProgress = { runId: string; stage: 'reading' | 'writing' } & (
  /** Once per stage, before any board: the boards that will be processed, in order. */
  | { kind: 'started'; nodeKeys: string[] }
  | { kind: 'advanced'; nodeKey: string; done: number; total: number }
  | { kind: 'finished'; nodeKey: string; succeeded: boolean }
);

/** Compare the open layout with its boards. `runId` is what `cancelConfigReading` accepts. */
export function compareLayoutToBoards(runId: string): Promise<CompareResult> {
  return invoke<CompareResult>('compare_layout_to_boards', { runId });
}

/** Write the differences of the last comparison to the boards. Cannot be cancelled. */
export function writeLayoutToBoards(runId: string): Promise<WriteResult> {
  return invoke<WriteResult>('write_layout_to_boards', { runId });
}

/** Subscribe to `board-write-progress`. Resolves to the unlisten function. */
export async function listenBoardWriteProgress(
  handler: (payload: BoardWriteProgress) => void,
): Promise<UnlistenFn> {
  return await listen<BoardWriteProgress>('board-write-progress', (event) => handler(event.payload));
}
