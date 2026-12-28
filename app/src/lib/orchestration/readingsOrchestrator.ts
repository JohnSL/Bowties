/**
 * Readings orchestrator — keeps `readingsStore` in step with the backend (ADR-0021):
 * listens for `readings-changed`, and fetches the snapshot on start and after a layout reset.
 */

import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getReadings, type ReadingsSnapshot } from '$lib/api/readings';
import { readingsStore } from '$lib/stores/readings.svelte';

let listening = false;

async function fetchReadings(): Promise<void> {
  try {
    readingsStore.apply(await getReadings());
  } catch (error) {
    console.warn('Failed to fetch readings', error);
  }
}

/** A backend that sees no change in readings after a reset publishes nothing, so ask. */
function refetchAfterReset(): void {
  readingsStore.clear();
  if (listening) void fetchReadings();
}

export const readingsOrchestrator = {
  resetForNewLayout: refetchAfterReset,
  resetForFreshLiveSession: refetchAfterReset,
};

/** @returns A teardown function that removes the listener and drops the readings. */
export async function startReadingsListening(): Promise<UnlistenFn> {
  // Listen before fetching, so nothing published in between is missed.
  const unlisten = await listen<ReadingsSnapshot>('readings-changed', (event) => {
    readingsStore.apply(event.payload);
  });
  listening = true;
  await fetchReadings();

  return () => {
    listening = false;
    unlisten();
    readingsStore.reset();
  };
}
