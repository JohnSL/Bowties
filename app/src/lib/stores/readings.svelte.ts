/**
 * Readings store — the frontend's mirror of the backend's readings (ADR-0021).
 *
 * Each snapshot replaces the last one; nothing is merged or derived here.
 */

import type { Reading, ReadingsSnapshot } from '$lib/api/readings';

class ReadingsStore {
  private _readings = $state.raw<ReadonlyMap<string, Reading>>(new Map());
  private _sequence = -1;

  /** channelId → reading. */
  get readings(): ReadonlyMap<string, Reading> {
    return this._readings;
  }

  /** Takes a snapshot unless a newer one is already held. An equal sequence is accepted. */
  apply(snapshot: ReadingsSnapshot): void {
    if (snapshot.sequence < this._sequence) return;
    this._sequence = snapshot.sequence;
    this._readings = new Map(snapshot.readings.map((reading) => [reading.channelId, reading]));
  }

  /** Drops the readings but remembers the sequence, so older snapshots stay ignored. */
  clear(): void {
    this._readings = new Map();
  }

  /** Forgets everything, for when the mirror stops. */
  reset(): void {
    this.clear();
    this._sequence = -1;
  }
}

export const readingsStore = new ReadingsStore();
