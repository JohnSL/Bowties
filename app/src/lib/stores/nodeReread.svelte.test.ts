import { describe, it, expect, beforeEach } from 'vitest';
import { nodeRereadStore } from './nodeReread.svelte';

const KEY = '02.01.57.00.00.01';
const CANON = '020157000001';

describe('nodeRereadStore', () => {
  beforeEach(() => {
    nodeRereadStore.resetForNewLayout();
  });

  it('has no session for a node that was never re-read', () => {
    expect(nodeRereadStore.get(KEY)).toBeUndefined();
  });

  it('start() opens a reading session at 0% keyed by canonical key', () => {
    nodeRereadStore.start(KEY, 'r1');
    expect(nodeRereadStore.get(CANON)).toEqual({ status: 'reading', percentage: 0, readId: 'r1' });
    expect(nodeRereadStore.get(KEY)).toBe(nodeRereadStore.get(CANON));
    expect(nodeRereadStore.isReading(KEY)).toBe(true);
  });

  it('progress() updates the percentage only for the matching read id', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.progress(KEY, 'stale', 80);
    expect(nodeRereadStore.get(KEY)?.percentage).toBe(0);
    nodeRereadStore.progress(KEY, 'r1', 40);
    expect(nodeRereadStore.get(KEY)?.percentage).toBe(40);
  });

  it('progress() is ignored when the node is not reading', () => {
    nodeRereadStore.progress(KEY, 'r1', 40);
    expect(nodeRereadStore.get(KEY)).toBeUndefined();
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.succeed(KEY, 'r1', { kind: 'noChanges', valuesRead: 4 }, 5000);
    nodeRereadStore.progress(KEY, 'r1', 50);
    expect(nodeRereadStore.get(KEY)?.status).toBe('succeeded');
    expect(nodeRereadStore.get(KEY)?.percentage).toBe(100);
  });

  it('succeed() records the result and flash deadline', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.succeed(KEY, 'r1', { kind: 'changed', count: 3, valuesRead: 4, changes: [] }, 5000);
    expect(nodeRereadStore.get(KEY)).toEqual({
      status: 'succeeded',
      percentage: 100,
      readId: 'r1',
      result: { kind: 'changed', count: 3, valuesRead: 4, changes: [] },
      flashUntil: 5000,
    });
    expect(nodeRereadStore.isReading(KEY)).toBe(false);
  });

  it('fail() records reason and message', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.fail(KEY, 'r1', 'timeout', 'Node did not answer');
    expect(nodeRereadStore.get(KEY)).toMatchObject({
      status: 'failed',
      reason: 'timeout',
      message: 'Node did not answer',
      readId: 'r1',
    });
  });

  it('cancel() restores the session from before the read', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.succeed(KEY, 'r1', { kind: 'noChanges', valuesRead: 4 }, 5000);
    const before = nodeRereadStore.get(KEY);
    nodeRereadStore.start(KEY, 'r2');
    nodeRereadStore.cancel(KEY, 'r2');
    expect(nodeRereadStore.get(KEY)).toEqual(before);
    expect(nodeRereadStore.isReading(KEY)).toBe(false);
  });

  it('cancel() removes the session when the node had none before the read', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.cancel(KEY, 'r1');
    expect(nodeRereadStore.get(KEY)).toBeUndefined();
  });

  it('start() while reading keeps the original previous session, never a chain', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.succeed(KEY, 'r1', { kind: 'noChanges', valuesRead: 4 }, 5000);
    const before = nodeRereadStore.get(KEY);
    nodeRereadStore.start(KEY, 'r2');
    nodeRereadStore.start(KEY, 'r3');
    nodeRereadStore.cancel(KEY, 'r3');
    expect(nodeRereadStore.get(KEY)).toEqual(before);
  });

  it('anyReading is true while any node is reading', () => {
    expect(nodeRereadStore.anyReading).toBe(false);
    nodeRereadStore.start(KEY, 'r1');
    expect(nodeRereadStore.anyReading).toBe(true);
    nodeRereadStore.cancel(KEY, 'r1');
    expect(nodeRereadStore.anyReading).toBe(false);
  });

  it('succeed/fail/cancel for a stale read id change nothing', () => {
    nodeRereadStore.start(KEY, 'r2');
    nodeRereadStore.succeed(KEY, 'r1', { kind: 'noChanges', valuesRead: 4 }, 1);
    nodeRereadStore.fail(KEY, 'r1', 'timeout', 'x');
    nodeRereadStore.cancel(KEY, 'r1');
    expect(nodeRereadStore.get(KEY)).toEqual({ status: 'reading', percentage: 0, readId: 'r2' });
  });

  it('clearFlash() ends the flash but keeps the result for the overview', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.succeed(KEY, 'r1', { kind: 'noChanges', valuesRead: 4 }, 5000);
    nodeRereadStore.clearFlash(KEY, 'r1');
    const session = nodeRereadStore.get(KEY);
    expect(session).toMatchObject({ status: 'succeeded', result: { kind: 'noChanges', valuesRead: 4 } });
    expect(session?.flashUntil).toBeUndefined();
  });

  it('clearFlash() leaves a newer session and non-succeeded sessions alone', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.succeed(KEY, 'r1', { kind: 'noChanges', valuesRead: 4 }, 5000);
    nodeRereadStore.start(KEY, 'r2');
    nodeRereadStore.clearFlash(KEY, 'r1');
    expect(nodeRereadStore.get(KEY)?.readId).toBe('r2');
    nodeRereadStore.fail(KEY, 'r2', 'offline', 'm');
    nodeRereadStore.clearFlash(KEY, 'r2');
    expect(nodeRereadStore.get(KEY)?.status).toBe('failed');
  });

  it('start() replaces an earlier finished session', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.fail(KEY, 'r1', 'timeout', 'm');
    const failed = nodeRereadStore.get(KEY);
    nodeRereadStore.start(KEY, 'r2');
    expect(nodeRereadStore.get(KEY)).toEqual({ status: 'reading', percentage: 0, readId: 'r2', previous: failed });
  });

  it('resetForNewLayout() forgets every session', () => {
    nodeRereadStore.start(KEY, 'r1');
    nodeRereadStore.start('02.01.57.00.00.02', 'r2');
    nodeRereadStore.resetForNewLayout();
    expect(nodeRereadStore.get(KEY)).toBeUndefined();
    expect(nodeRereadStore.get('02.01.57.00.00.02')).toBeUndefined();
  });
});
