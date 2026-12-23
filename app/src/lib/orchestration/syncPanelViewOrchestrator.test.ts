import { beforeEach, describe, expect, it, vi, type Mock } from 'vitest';
import type { SyncSession } from '$lib/api/sync';
import {
  applySyncModeChoice,
  applySyncSelectionAndReconcile,
  hasSyncSessionRows,
} from './syncPanelViewOrchestrator';

function makeSession(overrides: Partial<SyncSession> = {}): SyncSession {
  return {
    conflictRows: [],
    cleanRows: [],
    alreadyAppliedCount: 0,
    nodeMissingRows: [],
    ...overrides,
  };
}

type Store = Parameters<typeof applySyncModeChoice>[0];

interface MockStore {
  session: SyncSession | null;
  setMode: Mock<Store['setMode']>;
  loadSession: Mock<Store['loadSession']>;
  dismiss: Mock<Store['dismiss']>;
  applySelected: Mock<Store['applySelected']>;
}

function makeStore(overrides: Partial<MockStore> = {}): MockStore {
  return {
    session: null,
    setMode: vi.fn<Store['setMode']>(async () => {}),
    loadSession: vi.fn<Store['loadSession']>(async () => {}),
    dismiss: vi.fn<Store['dismiss']>(),
    applySelected: vi.fn<Store['applySelected']>(async () => null),
    ...overrides,
  };
}

describe('hasSyncSessionRows', () => {
  it('returns false when the session has no actionable rows', () => {
    expect(hasSyncSessionRows(makeSession())).toBe(false);
  });

  it('returns true when any conflict, clean, or missing rows exist', () => {
    expect(hasSyncSessionRows(makeSession({ cleanRows: [{ changeId: 'row-1' } as any] }))).toBe(true);
    expect(hasSyncSessionRows(makeSession({ conflictRows: [{ changeId: 'row-1' } as any] }))).toBe(true);
    expect(hasSyncSessionRows(makeSession({ nodeMissingRows: [{ changeId: 'row-1' } as any] }))).toBe(true);
  });
});

describe('applySyncModeChoice', () => {
  let closePanel: Mock<() => void>;

  beforeEach(() => {
    closePanel = vi.fn<() => void>();
  });

  it('dismisses immediately for bench mode without loading a session', async () => {
    const store = makeStore();

    await applySyncModeChoice(store, 'bench_other_bus', closePanel);

    expect(store.setMode).toHaveBeenCalledWith('bench_other_bus');
    expect(store.loadSession).not.toHaveBeenCalled();
    expect(store.dismiss).toHaveBeenCalledTimes(1);
    expect(closePanel).toHaveBeenCalledTimes(1);
  });

  it('dismisses target mode when the built session is empty', async () => {
    const store = makeStore({
      loadSession: vi.fn<Store['loadSession']>(async () => {
        store.session = makeSession();
      }),
    });

    await applySyncModeChoice(store, 'target_layout_bus', closePanel);

    expect(store.loadSession).toHaveBeenCalledTimes(1);
    expect(store.dismiss).toHaveBeenCalledTimes(1);
    expect(closePanel).toHaveBeenCalledTimes(1);
  });

  it('keeps the panel open when target mode builds a non-empty session', async () => {
    const store = makeStore({
      loadSession: vi.fn<Store['loadSession']>(async () => {
        store.session = makeSession({ cleanRows: [{ changeId: 'row-1' } as any] });
      }),
    });

    await applySyncModeChoice(store, 'target_layout_bus', closePanel);

    expect(store.dismiss).not.toHaveBeenCalled();
    expect(closePanel).not.toHaveBeenCalled();
  });
});

describe('applySyncSelectionAndReconcile', () => {
  it('reconciles and dismisses after a fully successful apply', async () => {
    const reconcile = vi.fn(async () => {});
    const closePanel = vi.fn<() => void>();
    const session = makeSession({ cleanRows: [{ changeId: 'row-1' } as any] });
    const store = makeStore({
      session,
      applySelected: vi.fn<Store['applySelected']>(async () => ({
        applied: ['row-1'],
        skipped: [],
        readOnlyCleared: [],
        failed: [],
      })),
    });

    const result = await applySyncSelectionAndReconcile(store, reconcile, closePanel);

    expect(result).toEqual({
      applied: ['row-1'],
      skipped: [],
      readOnlyCleared: [],
      failed: [],
    });
    expect(reconcile).toHaveBeenCalledWith(result, session);
    expect(store.dismiss).toHaveBeenCalledTimes(1);
    expect(closePanel).toHaveBeenCalledTimes(1);
  });

  it('keeps the panel open when apply returns failures', async () => {
    const reconcile = vi.fn(async () => {});
    const closePanel = vi.fn<() => void>();
    const store = makeStore({
      session: makeSession({ conflictRows: [{ changeId: 'row-1' } as any] }),
      applySelected: vi.fn<Store['applySelected']>(async () => ({
        applied: [],
        skipped: [],
        readOnlyCleared: [],
        failed: [{ changeId: 'row-1', reason: 'write failed' }],
      })),
    });

    await applySyncSelectionAndReconcile(store, reconcile, closePanel);

    expect(reconcile).toHaveBeenCalledTimes(1);
    expect(store.dismiss).not.toHaveBeenCalled();
    expect(closePanel).not.toHaveBeenCalled();
  });
});