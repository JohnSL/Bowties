/**
 * boardWriteOrchestrator — owner of the Write Layout to Boards workflow
 * (Spec 023): refuse to start over unsaved changes, run a comparison or an
 * overwrite under a fresh run id, feed its progress and result into
 * `boardWriteStore`, and cancel a comparison by run id.
 */

import {
  compareLayoutToBoards,
  listenBoardWriteProgress,
  writeLayoutToBoards,
  type BoardWriteProgress,
  type CompareResult,
  type WriteResult,
} from '$lib/api/boardWrite';
import { cancelConfigReading } from '$lib/api/cdi';
import { effectiveNodeStore } from '$lib/layout';
import { boardWriteStore } from '$lib/stores/boardWrite.svelte';

const UNSAVED_MESSAGE = 'Save or discard the unsaved changes, then choose the command again.';
const CANCELLED_MESSAGE = 'The comparison was cancelled.';

export interface BoardWriteDeps {
  compareLayoutToBoards: (runId: string) => Promise<CompareResult>;
  writeLayoutToBoards: (runId: string) => Promise<WriteResult>;
  cancelConfigReading: (runId: string) => Promise<void>;
  listenBoardWriteProgress: (handler: (progress: BoardWriteProgress) => void) => Promise<() => void>;
  hasUnsavedChanges: () => boolean;
  newRunId: () => string;
}

const defaultDeps: BoardWriteDeps = {
  compareLayoutToBoards,
  writeLayoutToBoards,
  cancelConfigReading,
  listenBoardWriteProgress,
  hasUnsavedChanges: () => effectiveNodeStore.isDirty,
  newRunId: () => crypto.randomUUID(),
};

export class BoardWriteOrchestrator {
  readonly #deps: BoardWriteDeps;
  /**
   * The run still subscribing to progress. The backend does not know its id yet,
   * so Cancel is only noted here.
   */
  #subscribing: { runId: string; cancelled: boolean } | null = null;

  constructor(deps: BoardWriteDeps = defaultDeps) {
    this.#deps = deps;
  }

  /** Compare the layout with its boards. Ignored while a run is under way. */
  async start(): Promise<void> {
    if (boardWriteStore.isRunning) return;
    if (this.#deps.hasUnsavedChanges()) {
      boardWriteStore.block(UNSAVED_MESSAGE);
      return;
    }

    const runId = this.#deps.newRunId();
    boardWriteStore.start(runId);
    await this.#run(runId, async () => {
      this.#applyResult(runId, await this.#deps.compareLayoutToBoards(runId));
    });
  }

  compareAgain(): Promise<void> {
    return this.start();
  }

  /**
   * Write the listed differences to the boards. Ignored unless a comparison with
   * differences is shown. A write cannot be cancelled.
   */
  async overwrite(): Promise<void> {
    if (boardWriteStore.overwriteCount === 0) return;
    const runId = this.#deps.newRunId();
    boardWriteStore.startWrite(runId);
    await this.#run(runId, async () => {
      const result = await this.#deps.writeLayoutToBoards(runId);
      if (result.kind === 'finished') boardWriteStore.completeWrite(runId, result.boards);
      else boardWriteStore.fail(runId, result.message);
    });
  }

  /**
   * One run against the boards: listen for its progress, then make the backend
   * call, unless the run ended while subscribing.
   */
  async #run(runId: string, call: () => Promise<void>): Promise<void> {
    const subscribing = { runId, cancelled: false };
    this.#subscribing = subscribing;
    const unlisten = await this.#subscribe();
    // A reset lets a newer run start subscribing before this one has finished.
    if (this.#subscribing === subscribing) this.#subscribing = null;
    try {
      // The layout may have been reset, or Cancel pressed, while subscribing.
      if (!boardWriteStore.isCurrentRun(runId)) return;
      if (subscribing.cancelled) {
        boardWriteStore.fail(runId, CANCELLED_MESSAGE);
        return;
      }
      await call();
    } catch (e) {
      boardWriteStore.fail(runId, String(e));
    } finally {
      unlisten?.();
    }
  }

  /** Cancel the running comparison, if any, by its run id. */
  async cancel(): Promise<void> {
    const state = boardWriteStore.state;
    if (state.phase !== 'comparing') return;
    if (this.#subscribing?.runId === state.runId) {
      this.#subscribing.cancelled = true;
      return;
    }
    try {
      await this.#deps.cancelConfigReading(state.runId);
    } catch (e) {
      console.warn('Cancelling the comparison failed:', e);
    }
  }

  close(): void {
    boardWriteStore.close();
  }

  /** Progress is optional: without it the run still happens. */
  async #subscribe(): Promise<(() => void) | null> {
    try {
      return await this.#deps.listenBoardWriteProgress((p) => boardWriteStore.reportProgress(p));
    } catch (e) {
      console.warn('Listening for board progress failed:', e);
      return null;
    }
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
