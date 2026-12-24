/**
 * boardWriteOrchestrator — owner of the Write Layout to Boards workflow
 * (Spec 023): refuse to start over unsaved changes, run a comparison under a
 * fresh run id, map the backend result into `boardWriteStore`, and cancel by
 * run id.
 */

import { compareLayoutToBoards, type CompareResult } from '$lib/api/boardWrite';
import { cancelConfigReading } from '$lib/api/cdi';
import { effectiveNodeStore } from '$lib/layout';
import { boardWriteStore } from '$lib/stores/boardWrite.svelte';

const UNSAVED_MESSAGE = 'Save or discard the unsaved changes, then choose the command again.';
const CANCELLED_MESSAGE = 'The comparison was cancelled.';

export interface BoardWriteDeps {
  compareLayoutToBoards: (runId: string) => Promise<CompareResult>;
  cancelConfigReading: (runId: string) => Promise<void>;
  hasUnsavedChanges: () => boolean;
  newRunId: () => string;
}

const defaultDeps: BoardWriteDeps = {
  compareLayoutToBoards,
  cancelConfigReading,
  hasUnsavedChanges: () => effectiveNodeStore.isDirty,
  newRunId: () => crypto.randomUUID(),
};

export class BoardWriteOrchestrator {
  readonly #deps: BoardWriteDeps;

  constructor(deps: BoardWriteDeps = defaultDeps) {
    this.#deps = deps;
  }

  /** Compare the layout with its boards. Ignored while a comparison is running. */
  async start(): Promise<void> {
    if (boardWriteStore.state.phase === 'comparing') return;
    if (this.#deps.hasUnsavedChanges()) {
      boardWriteStore.block(UNSAVED_MESSAGE);
      return;
    }

    const runId = this.#deps.newRunId();
    boardWriteStore.start(runId);
    try {
      this.#applyResult(runId, await this.#deps.compareLayoutToBoards(runId));
    } catch (e) {
      boardWriteStore.fail(runId, String(e));
    }
  }

  compareAgain(): Promise<void> {
    return this.start();
  }

  /** Cancel the running comparison, if any, by its run id. */
  async cancel(): Promise<void> {
    const state = boardWriteStore.state;
    if (state.phase !== 'comparing') return;
    try {
      await this.#deps.cancelConfigReading(state.runId);
    } catch (e) {
      console.warn('Cancelling the comparison failed:', e);
    }
  }

  close(): void {
    boardWriteStore.close();
  }

  #applyResult(runId: string, result: CompareResult): void {
    switch (result.kind) {
      case 'complete':
        boardWriteStore.complete(runId, result.boards);
        return;
      case 'cancelled':
        boardWriteStore.fail(runId, CANCELLED_MESSAGE);
        return;
      case 'failed':
        boardWriteStore.fail(runId, result.message);
    }
  }
}

export const boardWriteOrchestrator = new BoardWriteOrchestrator();
