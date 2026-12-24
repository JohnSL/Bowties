/**
 * boardWriteStore — phase and results of the Write Layout to Boards dialog
 * (Spec 023).
 *
 * Owner of the deterministic transitions only; the start check and the backend
 * calls belong to `boardWriteOrchestrator`. A result for a run id that is not
 * the current one is ignored, and a comparison cannot be closed while it runs.
 *
 * Lifecycle: closed on `resetForNewLayout`, from any phase, so a late result is
 * dropped.
 */

import type { BoardDto } from '$lib/api/boardWrite';

export type BoardWriteState =
  | { phase: 'closed' }
  /** The command was refused before anything started. */
  | { phase: 'blocked'; message: string }
  | { phase: 'comparing'; runId: string }
  | { phase: 'compared'; boards: BoardDto[] }
  | { phase: 'failed'; message: string };

class BoardWriteStore {
  private _state = $state<BoardWriteState>({ phase: 'closed' });

  get state(): BoardWriteState {
    return this._state;
  }

  get isOpen(): boolean {
    return this._state.phase !== 'closed';
  }

  block(message: string): void {
    this._state = { phase: 'blocked', message };
  }

  start(runId: string): void {
    this._state = { phase: 'comparing', runId };
  }

  complete(runId: string, boards: BoardDto[]): void {
    if (this.#isCurrentRun(runId)) this._state = { phase: 'compared', boards };
  }

  fail(runId: string, message: string): void {
    if (this.#isCurrentRun(runId)) this._state = { phase: 'failed', message };
  }

  close(): void {
    if (this._state.phase !== 'comparing') this._state = { phase: 'closed' };
  }

  resetForNewLayout(): void {
    this._state = { phase: 'closed' };
  }

  #isCurrentRun(runId: string): boolean {
    return this._state.phase === 'comparing' && this._state.runId === runId;
  }
}

export const boardWriteStore = new BoardWriteStore();
