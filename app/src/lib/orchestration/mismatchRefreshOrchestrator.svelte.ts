/**
 * mismatchRefreshOrchestrator — owner of the managed-field mismatch data flow
 * (Spec 022 S6): the only caller of `get_layout_mismatches` /
 * `get_managed_fields` and the only writer of `mismatchesStore`.
 *
 * Inputs:
 *   1. The draft layers (config drafts and the facility / channel / node-mode
 *      deltas). A change, after a short debounce, pushes the COMPLETE draft set
 *      to the backend (`syncLayoutDraftsToBackend`) and then refetches.
 *   2. `layout-state-changed` events: refetch (bursts coalesce).
 *
 * Push and fetch run one at a time on a single pump; a request that arrives
 * while one is running folds into one follow-up (latest wins). Drafts are read
 * when the push runs, and a Save/Discard that empties them schedules a new push,
 * which runs strictly after any in-flight push, so stale drafts are never the
 * last thing the backend receives.
 *
 * Managed-field summaries load on demand (`mismatchesStore.demandManagedFields`)
 * and are dropped on each `layout-state-changed`.
 *
 * Lifecycle: `start()` once for the app (the route mounts it); layout-scoped
 * participant: `resetForNewLayout` clears the store and drops pending and
 * in-flight work. A layout becoming open triggers the initial fetch.
 */

import { configChangesStore } from '$lib/stores/configChanges.svelte';
import { channelsStore } from '$lib/stores/channels.svelte';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { connectorSelectionsStore } from '$lib/stores/connectorSelections.svelte';
import { layoutStore } from '$lib/stores/layout.svelte';
import { mismatchesStore } from '$lib/stores/mismatches.svelte';
import {
  getLayoutMismatches,
  getManagedFields,
  listenLayoutStateChanged,
  type LayoutStateChangedPayload,
  type ManagedFieldSummaryDto,
  type LayoutCheckDto,
} from '$lib/api/reread';
import { syncLayoutDraftsToBackend } from '$lib/orchestration/facilityOrchestrator';

export const PUSH_DEBOUNCE_MS = 250;
export const EVENT_COALESCE_MS = 50;

export interface MismatchRefreshDeps {
  push: () => Promise<void>;
  getLayoutMismatches: () => Promise<LayoutCheckDto>;
  getManagedFields: (nodeKey: string) => Promise<ManagedFieldSummaryDto>;
  listenLayoutStateChanged: (handler: (p: LayoutStateChangedPayload) => void) => Promise<() => void>;
}

const defaultDeps: MismatchRefreshDeps = {
  push: syncLayoutDraftsToBackend,
  getLayoutMismatches,
  getManagedFields,
  listenLayoutStateChanged,
};

export class MismatchRefreshOrchestrator {
  readonly #deps: MismatchRefreshDeps;
  #disposeEffect: (() => void) | null = null;
  #unlisten: (() => void) | null = null;
  /** Bumped by reset/stop; work started under an older generation drops its result. */
  #generation = 0;
  #pumping = false;
  #pushDue = false;
  #fetchDue = false;
  #managedDue = new Set<string>();
  #managedRequested = new Set<string>();
  #pushTimer: ReturnType<typeof setTimeout> | null = null;
  #fetchTimer: ReturnType<typeof setTimeout> | null = null;
  #latestRevision = -1;
  /** Bumped per event; a summary fetched under an older epoch is dropped. */
  #managedEpoch = 0;
  #lastPushedSignature: string | null = null;
  #wasOpen = false;

  constructor(deps: MismatchRefreshDeps = defaultDeps) {
    this.#deps = deps;
  }

  /** Begin watching drafts and `layout-state-changed`. Idempotent. */
  async start(): Promise<void> {
    if (this.#disposeEffect !== null) return;
    mismatchesStore.setDemandHandler((key) => this.#demandManaged(key));
    this.#disposeEffect = $effect.root(() => {
      $effect(() => {
        const open = layoutStore.activeContext !== null;
        const signature = this.#draftSignature();
        this.#onWatched(open, signature);
      });
    });
    this.#unlisten = await this.#deps.listenLayoutStateChanged((p) => this.#onEvent(p.revision));
  }

  stop(): void {
    this.#disposeEffect?.();
    this.#disposeEffect = null;
    this.#unlisten?.();
    this.#unlisten = null;
    mismatchesStore.setDemandHandler(null);
    this.#dropPending();
    this.#wasOpen = false;
  }

  resetForNewLayout(): void {
    this.#dropPending();
    this.#latestRevision = -1;
    this.#lastPushedSignature = null;
    this.#wasOpen = false;
    mismatchesStore.reset();
  }

  #draftSignature(): string {
    return JSON.stringify([
      configChangesStore.draftEntries(),
      facilitiesStore.collectDeltas(),
      channelsStore.collectDeltas(),
      connectorSelectionsStore.collectDeltas(),
    ]);
  }

  #onWatched(open: boolean, signature: string): void {
    if (!open) {
      this.#wasOpen = false;
      this.#lastPushedSignature = null;
      return;
    }
    if (!this.#wasOpen) {
      this.#wasOpen = true;
      this.#lastPushedSignature = signature;
      this.#requestFetch(0);
      return;
    }
    if (signature === this.#lastPushedSignature) {
      this.#clearTimer('push');
      return;
    }
    this.#clearTimer('push');
    this.#pushTimer = setTimeout(() => {
      this.#pushTimer = null;
      this.#lastPushedSignature = signature;
      this.#pushDue = true;
      void this.#pump();
    }, PUSH_DEBOUNCE_MS);
  }

  #onEvent(revision: number): void {
    if (revision <= mismatchesStore.revision) return;
    this.#latestRevision = Math.max(this.#latestRevision, revision);
    this.#managedEpoch++;
    mismatchesStore.invalidateManagedFields();
    this.#managedRequested.clear();
    this.#requestFetch(EVENT_COALESCE_MS);
  }

  #requestFetch(delayMs: number): void {
    if (this.#fetchTimer !== null) return;
    this.#fetchTimer = setTimeout(() => {
      this.#fetchTimer = null;
      this.#fetchDue = true;
      void this.#pump();
    }, delayMs);
  }

  #demandManaged(key: string): void {
    if (this.#managedRequested.has(key)) return;
    this.#managedRequested.add(key);
    this.#managedDue.add(key);
    void this.#pump();
  }

  #clearTimer(which: 'push' | 'fetch'): void {
    if (which === 'push' && this.#pushTimer !== null) { clearTimeout(this.#pushTimer); this.#pushTimer = null; }
    if (which === 'fetch' && this.#fetchTimer !== null) { clearTimeout(this.#fetchTimer); this.#fetchTimer = null; }
  }

  #dropPending(): void {
    this.#generation++;
    this.#clearTimer('push');
    this.#clearTimer('fetch');
    this.#pushDue = false;
    this.#fetchDue = false;
    this.#managedDue.clear();
    this.#managedRequested.clear();
    this.#pumping = false;
  }

  /** Runs push, fetch and managed-field loads one at a time until nothing is due. */
  async #pump(): Promise<void> {
    if (this.#pumping) return;
    this.#pumping = true;
    const generation = this.#generation;
    const current = () => generation === this.#generation;
    try {
      while (current()) {
        if (this.#pushDue) {
          this.#pushDue = false;
          try { await this.#deps.push(); } catch { /* no layout open, or the backend refused: the fetch still reflects its state */ }
          if (!current()) return;
          this.#fetchDue = true;
        } else if (this.#fetchDue) {
          this.#fetchDue = false;
          const revision = Math.max(this.#latestRevision, mismatchesStore.revision);
          try {
            const check = await this.#deps.getLayoutMismatches();
            if (!current()) return;
            mismatchesStore.replace(check, revision);
          } catch {
            if (!current()) return;
          }
        } else if (this.#managedDue.size > 0) {
          const [key] = this.#managedDue;
          this.#managedDue.delete(key);
          const epoch = this.#managedEpoch;
          try {
            const summary = await this.#deps.getManagedFields(key);
            if (!current()) return;
            if (epoch === this.#managedEpoch) mismatchesStore.setManagedFields(key, summary);
          } catch {
            if (!current()) return;
            this.#managedRequested.delete(key);
          }
        } else {
          break;
        }
      }
    } finally {
      if (current()) this.#pumping = false;
    }
  }
}

export const mismatchRefreshOrchestrator = new MismatchRefreshOrchestrator();
