/** The frontend mirror of the backend's readings (ADR-0021): whole snapshots, highest sequence wins. */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { startReadingsListening } from './readingsOrchestrator';
import { layoutLifecycleOrchestrator } from './layoutLifecycleOrchestrator';
import { readingsStore } from '$lib/stores/readings.svelte';
import type { ReadingsSnapshot } from '$lib/api/readings';

const { invoke, listen, unlisten } = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn(), unlisten: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen, emit: vi.fn() }));

let publish: (snapshot: ReadingsSnapshot) => void;
let teardown: (() => void) | undefined;

const occupied = (channelId: string) => ({ channelId, state: 'occupied' as const, appearanceCurrent: true });
const held = () => [...readingsStore.readings.keys()];

beforeEach(() => {
  invoke.mockReset();
  unlisten.mockClear();
  listen.mockReset();
  listen.mockImplementation(async (event: string, handler: (e: { payload: ReadingsSnapshot }) => void) => {
    if (event === 'readings-changed') publish = (payload) => handler({ payload });
    return unlisten;
  });
  invoke.mockResolvedValue({ sequence: 5, readings: [occupied('b1')] });
});

afterEach(() => {
  teardown?.();
  teardown = undefined;
});

describe('readings mirror', () => {
  it('fetches the snapshot on start, so a screen mounted after the last event is filled', async () => {
    teardown = await startReadingsListening();
    expect(invoke).toHaveBeenCalledWith('get_readings');
    expect(readingsStore.readings.get('b1')).toEqual(occupied('b1'));
  });

  it('replaces wholesale with each published snapshot and ignores an older one', async () => {
    teardown = await startReadingsListening();
    publish({ sequence: 7, readings: [occupied('b2')] });
    expect(held()).toEqual(['b2']);
    publish({ sequence: 6, readings: [occupied('b3')] });
    expect(held()).toEqual(['b2']);
    publish({ sequence: 8, readings: [] });
    expect(held()).toEqual([]);
  });

  it.each(['resetForNewLayout', 'resetForFreshLiveSession'] as const)(
    'fetches again after %s and accepts an unchanged sequence',
    async (reset) => {
      teardown = await startReadingsListening();
      invoke.mockClear();

      if (reset === 'resetForNewLayout') {
        await layoutLifecycleOrchestrator.resetForNewLayout({ connected: false });
      } else {
        layoutLifecycleOrchestrator.resetForFreshLiveSession();
      }

      expect(invoke).toHaveBeenCalledWith('get_readings');
      await vi.waitFor(() => expect(held()).toEqual(['b1']));
    },
  );

  it('stops listening and drops the readings on teardown', async () => {
    (await startReadingsListening())();
    expect(unlisten).toHaveBeenCalledOnce();
    expect(held()).toEqual([]);
  });
});
