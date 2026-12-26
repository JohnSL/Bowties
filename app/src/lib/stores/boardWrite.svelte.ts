/**
 * boardWriteStore — phase and results of the Write Layout to Boards dialog
 * (Spec 023).
 *
 * Owner of the deterministic transitions only; the start check and the backend
 * calls belong to `boardWriteOrchestrator`. A result for a run id that is not
 * the current one is ignored, and a comparison or a write cannot be closed while
 * it runs.
 *
 * Lifecycle: closed on `resetForNewLayout`, from any phase, so a late result is
 * dropped.
 */

import type { BoardDto, BoardWriteDto, BoardWriteProgress } from '$lib/api/boardWrite';

/** How far one board's read or write has got. */
export interface BoardProgress {
  nodeKey: string;
  /** Whole number, 0-100. */
  percentage: number;
  status: 'waiting' | 'reading' | 'complete' | 'failed';
}

export type BoardWriteState =
  | { phase: 'closed' }
  /** The command was refused before anything started. */
  | { phase: 'blocked'; message: string }
  /** `boards` is empty until the run says which boards it will read. */
  | { phase: 'comparing'; runId: string; boards: BoardProgress[] }
  | { phase: 'compared'; boards: BoardDto[] }
  /** `boards` is empty until the run says which boards it will write. */
  | { phase: 'writing'; runId: string; boards: BoardProgress[] }
  | { phase: 'written'; boards: BoardWriteDto[] }
  | { phase: 'failed'; message: string };

function applyProgress(boards: BoardProgress[], event: BoardWriteProgress): BoardProgress[] {
  if (event.kind === 'started') {
    return event.nodeKeys.map((nodeKey) => ({ nodeKey, percentage: 0, status: 'waiting' }));
  }
  return boards.map((board) => {
    if (board.nodeKey !== event.nodeKey) return board;
    if (event.kind === 'finished') {
      return event.succeeded
        ? { ...board, percentage: 100, status: 'complete' }
        : { ...board, status: 'failed' };
    }
    const percentage = event.total > 0 ? Math.round((event.done / event.total) * 100) : 0;
    return { ...board, percentage, status: 'reading' };
  });
}

class BoardWriteStore {
  private _state = $state<BoardWriteState>({ phase: 'closed' });

  get state(): BoardWriteState {
    return this._state;
  }

  get isOpen(): boolean {
    return this._state.phase !== 'closed';
  }

  /** A comparison or a write is under way. */
  get isRunning(): boolean {
    return this._state.phase === 'comparing' || this._state.phase === 'writing';
  }

  /** How many compared boards have differences to overwrite. */
  get overwriteCount(): number {
    const state = this._state;
    if (state.phase !== 'compared') return 0;
    return state.boards.filter((b) => b.status === 'compared' && b.differences.length > 0).length;
  }

  isCurrentRun(runId: string): boolean {
    const state = this._state;
    return (state.phase === 'comparing' || state.phase === 'writing') && state.runId === runId;
  }

  block(message: string): void {
    this._state = { phase: 'blocked', message };
  }

  start(runId: string): void {
    this._state = { phase: 'comparing', runId, boards: [] };
  }

  startWrite(runId: string): void {
    if (this._state.phase === 'compared') this._state = { phase: 'writing', runId, boards: [] };
  }

  reportProgress(progress: BoardWriteProgress): void {
    const state = this._state;
    if (state.phase !== 'comparing' && state.phase !== 'writing') return;
    const stage = state.phase === 'comparing' ? 'reading' : 'writing';
    if (state.runId !== progress.runId || progress.stage !== stage) return;
    this._state = { ...state, boards: applyProgress(state.boards, progress) };
  }

  complete(runId: string, boards: BoardDto[]): void {
    if (this._state.phase === 'comparing' && this._state.runId === runId) {
      this._state = { phase: 'compared', boards };
    }
  }

  completeWrite(runId: string, boards: BoardWriteDto[]): void {
    if (this._state.phase === 'writing' && this._state.runId === runId) {
      this._state = { phase: 'written', boards };
    }
  }

  fail(runId: string, message: string): void {
    if (this.isCurrentRun(runId)) this._state = { phase: 'failed', message };
  }

  close(): void {
    if (!this.isRunning) this._state = { phase: 'closed' };
  }

  resetForNewLayout(): void {
    this._state = { phase: 'closed' };
  }
}

export const boardWriteStore = new BoardWriteStore();
