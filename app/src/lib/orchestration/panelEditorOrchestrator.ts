import { composePanel, panelWiringFacts, type PanelLampRequest, type PanelWiringPin } from '$lib/api/panels';
import type { SelectedDetectedBlock } from '$lib/api/signaling';
import type { LitWhen, PanelRecord } from '$lib/api/facilities';
import { createPanelFacility, runFacilityCheck, syncDraftsForComposition, updatePanelFacility } from '$lib/orchestration/facilityOrchestrator';
import { getFacilityEditSeed } from '$lib/api/facilitySeed';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { panelEditorStore as store, type PanelEditorStep } from '$lib/stores/panelEditor.svelte';

/**
 * Sequences the transient Panel editor. The store owns the user's input; this
 * orchestrator loads wiring facts (once per editor session, after syncing
 * drafts so owners reflect the effective layout), decides what a pin click
 * means from each pin's owner, runs the Done check live once facts are loaded
 * (on open for a saved panel; the shared runFacilityCheck), and hands Done to
 * the facility workflow.
 * Cancel, Done and layout reset invalidate any request in flight.
 */
class PanelEditorOrchestrator {
  private requestGeneration = 0;
  private checkGeneration = 0;
  private finishing = false;
  /** The wiring-facts load in flight, shared by everyone who needs the facts (open, Next: Wiring). */
  private factsLoad: Promise<void> | null = null;

  start(name: string): void {
    this.requestGeneration += 1;
    this.checkGeneration += 1;
    this.factsLoad = null;
    store.start(name);
  }

  /** Open the editor on a saved panel's effective state, as core maps it (the backend seed). */
  async startEdit(facilityId: string): Promise<void> {
    const facility = facilitiesStore.facilities.find((f) => f.facilityId === facilityId);
    const record = facility?.panel;
    if (!facility || !record) return;
    const generation = ++this.requestGeneration;
    this.factsLoad = null;
    try {
      await syncDraftsForComposition();
      const seed = await getFacilityEditSeed(facilityId);
      if (generation !== this.requestGeneration || seed.kind !== 'panel') return;
      store.startEdit({ facilityId, name: facility.name, litWhen: record.litWhen, entries: seed.entries });
    } catch (error) {
      if (generation === this.requestGeneration) console.error('Could not open the Panel editor', error);
      return;
    }
    // A saved panel may already clash on the board: load its facts (drafts are synced above)
    // and run the check now, so the Wiring step reads "N blocked" before it is opened.
    await this.loadFacts({ draftsSynced: true });
    await this.refreshCheck();
  }

  addBlock(block: SelectedDetectedBlock): void {
    store.addBlock(block);
  }

  addBlocks(blocks: SelectedDetectedBlock[]): void { store.addBlocks(blocks); }
  moveEntry(entryId: string, direction: -1 | 1): void { store.moveEntry(entryId, direction); }
  moveEntryTo(entryId: string, toIndex: number): void { store.moveEntryTo(entryId, toIndex); }
  setLitWhen(value: LitWhen): void { store.setLitWhen(value); void this.refreshCheck(); }
  setEntryLitWhen(entryId: string, value: LitWhen | undefined): void { store.setEntryLitWhen(entryId, value); void this.refreshCheck(); }

  removeEntry(entryId: string): void {
    store.removeEntry(entryId);
    void this.refreshCheck();
  }

  async goTo(step: PanelEditorStep): Promise<void> {
    store.goTo(step);
    if (step === 'wiring') {
      await this.loadFacts();
      await this.refreshCheck();
    }
  }

  selectEntry(entryId: string): void {
    store.selectEntry(entryId);
  }

  chooseBoard(nodeKey: string): void {
    store.setBoard(nodeKey);
    void this.refreshCheck();
  }

  /** Act on a pin for the selected entry according to who holds it. */
  pinClick(nodeKey: string, output: number): void {
    const entryId = store.selectedEntryId;
    const entry = store.entries.find((e) => e.entryId === entryId);
    if (!entry) return;
    const pin = this.findPin(nodeKey, output);
    if (!pin) return;

    // The entry's own lamp is the one claimant it can always move, whoever else the board names.
    if (store.entryHolding(nodeKey, output)?.entryId === entry.entryId) {
      store.setPendingRelease(null);
      store.seatLamp(entry.entryId, nodeKey, output);
      store.setMessage(undefined);
      void this.refreshCheck();
      return;
    }
    const [owner] = pin.claimants;
    if (owner && !owner.facility) {
      store.setPendingRelease({
        owner: { nodeKey, owner: owner.kind === 'directLamp' ? `Direct lamp ${owner.row}` : `Mast ${owner.mast}` },
        nodeKey,
        output,
        description: owner.kind === 'directLamp' ? (owner.description ?? '') : '',
      });
      return;
    }
    store.setPendingRelease(null);
    if (owner?.facility && owner.facility.facilityId !== store.facilityId) return;

    store.seatLamp(entry.entryId, nodeKey, output);
    store.setMessage(undefined);
    void this.refreshCheck();
  }

  /** Release the pending outside owner, seat the lamp on its pin, and re-read facts with the release. */
  async confirmRelease(): Promise<void> {
    const pending = store.pendingRelease;
    const entryId = store.selectedEntryId;
    if (!pending || !entryId) return;
    store.releaseAndSeat(entryId, pending.owner, pending.nodeKey, pending.output);
    store.setMessage(undefined);
    await this.refreshFacts();
    await this.refreshCheck();
  }

  /** Create the panel from the editor's input; the editor closes only on success. */
  async finish(): Promise<void> {
    if (this.finishing || !store.open) return;
    this.finishing = true;
    const generation = ++this.requestGeneration;
    try {
      const save = store.mode === 'edit' ? updatePanelFacility : createPanelFacility;
      const result = await save({ facilityId: store.facilityId, name: store.name, release: store.releases, ...this.composeInput() });
      if (generation !== this.requestGeneration) return;
      if (result.ok) {
        this.requestGeneration += 1;
        store.reset();
      } else if ('issues' in result) {
        store.setFinishError(result.issues.map((i) => i.detail).join('\n'));
      } else {
        const { error } = result;
        store.setFinishError(error instanceof Error ? error.message : String(error));
      }
    } finally {
      this.finishing = false;
    }
  }

  cancel(): void {
    this.requestGeneration += 1;
    this.checkGeneration += 1;
    this.factsLoad = null;
    store.reset();
  }

  resetForNewLayout(): void {
    this.cancel();
  }

  /** The record and lamps the editor's input stands for: what Done composes and the live check dry-runs. */
  private composeInput(): { record: PanelRecord; lamps: PanelLampRequest[] } {
    return {
      record: {
        litWhen: store.litWhen,
        entries: store.entries.map((e) => ({ entryId: e.entryId, blockId: e.blockId, ...(e.litWhen ? { litWhen: e.litWhen } : {}) })),
      },
      lamps: store.entries
        .filter((e) => e.lamp)
        .map((e) => ({ entryId: e.entryId, nodeKey: e.lamp!.nodeKey, output: e.lamp!.output, name: e.blockName })),
    };
  }

  /** Dry-run the Done compose once facts are loaded (on either step); the newest answer wins. */
  private async refreshCheck(): Promise<void> {
    if (!store.open || !store.factsLoaded) return;
    const generation = ++this.checkGeneration;
    try {
      const check = await runFacilityCheck(
        () => composePanel({ facilityId: store.facilityId, release: store.releases, ...this.composeInput() }),
        () => generation === this.checkGeneration,
      );
      if (check) store.acceptCheck(check.issues, check.edits);
    } catch (error) {
      if (generation === this.checkGeneration) {
        store.clearCheck();
        store.setFinishError(error instanceof Error ? error.message : String(error));
      }
    }
  }

  private findPin(nodeKey: string, output: number): PanelWiringPin | undefined {
    return store.boards.find((b) => b.nodeKey === nodeKey)?.pins.find((p) => p.output === output);
  }

  /** Load the wiring facts once per editor session; a caller arriving mid-load waits on the same load. */
  private loadFacts(options: { draftsSynced?: boolean } = {}): Promise<void> {
    if (store.factsLoaded) return Promise.resolve();
    if (!this.factsLoad) {
      const load = this.fetchFacts(options.draftsSynced ?? false).finally(() => {
        if (this.factsLoad === load) this.factsLoad = null;
      });
      this.factsLoad = load;
    }
    return this.factsLoad;
  }

  private async fetchFacts(draftsSynced: boolean): Promise<void> {
    const generation = ++this.requestGeneration;
    try {
      if (!draftsSynced) await syncDraftsForComposition();
      await this.readFacts(generation);
    } catch (error) {
      this.failFacts(generation, error);
    }
  }

  /** Re-read facts with the releases chosen so far; the newest request wins. */
  private async refreshFacts(): Promise<void> {
    const generation = ++this.requestGeneration;
    try {
      await this.readFacts(generation);
    } catch (error) {
      this.failFacts(generation, error);
    }
  }

  private async readFacts(generation: number): Promise<void> {
    const facts = await panelWiringFacts(undefined, store.releases);
    if (generation !== this.requestGeneration) return;
    store.acceptFacts(facts.boards, facts.releaseIssues);
    if (!store.boardNodeKey) store.setBoard(facts.boards[0]?.nodeKey);
  }

  private failFacts(generation: number, error: unknown): void {
    if (generation === this.requestGeneration) {
      store.setFinishError(error instanceof Error ? error.message : String(error));
    }
  }
}

export const panelEditorOrchestrator = new PanelEditorOrchestrator();
const o = panelEditorOrchestrator;

/** The intents the Panel editor components emit. */
export const panelEditorActions = {
  startPanelEditor: (name: string): void => o.start(name),
  startPanelEdit: (facilityId: string): Promise<void> => o.startEdit(facilityId),
  addBlock: (block: SelectedDetectedBlock): void => o.addBlock(block),
  addBlocks: (blocks: SelectedDetectedBlock[]): void => o.addBlocks(blocks),
  moveEntry: (entryId: string, direction: -1 | 1): void => o.moveEntry(entryId, direction),
  moveEntryTo: (entryId: string, toIndex: number): void => o.moveEntryTo(entryId, toIndex),
  setLitWhen: (value: LitWhen): void => o.setLitWhen(value),
  setEntryLitWhen: (entryId: string, value: LitWhen | undefined): void => o.setEntryLitWhen(entryId, value),
  removeEntry: (entryId: string): void => o.removeEntry(entryId),
  goTo: (step: PanelEditorStep): Promise<void> => o.goTo(step),
  selectEntry: (entryId: string): void => o.selectEntry(entryId),
  chooseBoard: (nodeKey: string): void => o.chooseBoard(nodeKey),
  pinClick: (nodeKey: string, output: number): void => o.pinClick(nodeKey, output),
  confirmRelease: (): Promise<void> => o.confirmRelease(),
  finish: (): Promise<void> => o.finish(),
  cancel: (): void => o.cancel(),
};
export type PanelEditorActions = typeof panelEditorActions;
