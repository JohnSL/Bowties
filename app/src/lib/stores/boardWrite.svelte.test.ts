import { describe, it, expect, beforeEach } from 'vitest';
import type { BoardDto } from '$lib/api/boardWrite';
import { boardWriteStore } from './boardWrite.svelte';

const BOARDS: BoardDto[] = [{ nodeKey: '020157000001', status: 'ready' }];

describe('boardWriteStore', () => {
  beforeEach(() => {
    boardWriteStore.resetForNewLayout();
  });

  it('is closed until a command opens it', () => {
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });
    expect(boardWriteStore.isOpen).toBe(false);
  });

  it('block() opens with the refusal message', () => {
    boardWriteStore.block('Save first');
    expect(boardWriteStore.state).toEqual({ phase: 'blocked', message: 'Save first' });
    expect(boardWriteStore.isOpen).toBe(true);
  });

  it('start() then complete() shows the boards of that run', () => {
    boardWriteStore.start('r1');
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'r1' });
    expect(boardWriteStore.isOpen).toBe(true);

    boardWriteStore.complete('r1', BOARDS);
    expect(boardWriteStore.state).toEqual({ phase: 'compared', boards: BOARDS });
    expect(boardWriteStore.isOpen).toBe(true);
  });

  it('fail() records the message of that run', () => {
    boardWriteStore.start('r1');
    boardWriteStore.fail('r1', 'Not connected');
    expect(boardWriteStore.state).toEqual({ phase: 'failed', message: 'Not connected' });
    expect(boardWriteStore.isOpen).toBe(true);
  });

  it('ignores a result for a run that is not the current one', () => {
    boardWriteStore.start('r2');
    boardWriteStore.complete('r1', BOARDS);
    boardWriteStore.fail('r1', 'old');
    expect(boardWriteStore.state).toEqual({ phase: 'comparing', runId: 'r2' });
  });

  it('refuses to close while comparing, and closes from every other phase', () => {
    boardWriteStore.start('r1');
    boardWriteStore.close();
    expect(boardWriteStore.state.phase).toBe('comparing');

    boardWriteStore.complete('r1', BOARDS);
    boardWriteStore.close();
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });

    boardWriteStore.block('Save first');
    boardWriteStore.close();
    expect(boardWriteStore.isOpen).toBe(false);

    boardWriteStore.start('r2');
    boardWriteStore.fail('r2', 'x');
    boardWriteStore.close();
    expect(boardWriteStore.isOpen).toBe(false);
  });

  it('resetForNewLayout() closes even while comparing, so a late result is dropped', () => {
    boardWriteStore.start('r1');
    boardWriteStore.resetForNewLayout();
    boardWriteStore.complete('r1', BOARDS);
    boardWriteStore.fail('r1', 'late');
    expect(boardWriteStore.state).toEqual({ phase: 'closed' });
  });
});
