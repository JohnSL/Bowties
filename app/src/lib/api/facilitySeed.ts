import { invoke } from '@tauri-apps/api/core';
import type { LitWhen } from '$lib/api/facilities';
import type { BlockSignalsPreviewRequest } from '$lib/api/signaling';

/** One panel entry as the Panel editor holds it (bowties-core `facility_check`, via `get_facility_edit_seed`). */
export interface SeedPanelEntry {
  entryId: string;
  blockId: string;
  blockName: string;
  /** The entry's own lit-when override. */
  litWhen?: LitWhen;
  /** Omitted when the row's Lamp Selection is unset or unreadable. */
  lamp?: { nodeKey: string; output: number };
}

/** A saved signal's wiring as the board shows it; a pin is omitted when the board does not show that lamp on a single pin. */
export interface SavedSignalWiring {
  signalId: string;
  nodeKey: string;
  redOutput?: number;
  greenOutput?: number;
}

/** What an editor opens on for a saved facility. */
export type FacilityEditSeed =
  | { kind: 'blockSignals'; line: BlockSignalsPreviewRequest; wiring: SavedSignalWiring[] }
  | { kind: 'panel'; entries: SeedPanelEntry[] };

/**
 * Read-only: the saved facility's editor input, mapped by core over the
 * backend effective view. Callers sync drafts first
 * (`syncDraftsForComposition`) so that view includes unsaved changes.
 */
export async function getFacilityEditSeed(facilityId: string): Promise<FacilityEditSeed> {
  return invoke<FacilityEditSeed>('get_facility_edit_seed', { facilityId });
}
