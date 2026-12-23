/**
 * facilityEditorEntry — owns "open this facility's editor" (Spec 022 / S8): pick the
 * editor from the saved facility record and start it. Callers (the overview's
 * "Edit facility" action) only switch to the Railroad tab, where the editors render.
 */

import { facilitiesView } from '$lib/layout';
import { startEditBlockSignalsEditor } from '$lib/orchestration/blockSignalsEditorOrchestrator';
import { panelEditorActions } from '$lib/orchestration/panelEditorOrchestrator';

/** Start the editor that matches the facility's record. No-op for an unknown facility or one with no editor. */
export async function openFacilityEditor(facilityId: string): Promise<void> {
  const facility = facilitiesView.facilities.find((f) => f.facilityId === facilityId);
  if (!facility) return;
  if (facility.blockSignals) await startEditBlockSignalsEditor(facilityId);
  else if (facility.panel) await panelEditorActions.startPanelEdit(facilityId);
}
