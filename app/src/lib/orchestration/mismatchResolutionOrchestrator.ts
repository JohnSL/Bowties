/**
 * mismatchResolutionOrchestrator — owns the Restore workflow for a managed-field
 * mismatch (Spec 022): turn the expected value into an unsaved draft.
 *
 * Restore only stages a draft through `configEditor`; Save later promotes it to
 * a Pending Change. It runs on user action only, never from tree reloads or
 * config reads, and is unavailable while any node re-read is running.
 */

import type { MismatchDto } from '$lib/api/reread';
import { configEditor } from '$lib/stores/configEditor.svelte';
import { nodeRereadStore } from '$lib/stores/nodeReread.svelte';
import { nodeTreeStore } from '$lib/stores/nodeTree.svelte';
import { editKeyForLeaf, offsetHexToAddress, parseLeafValue } from '$lib/utils/editKey';

/** Stage the mismatch's restore value as a draft. Returns whether a draft was staged. */
export function restoreMismatch(mismatch: MismatchDto): boolean {
  if (nodeRereadStore.anyReading) return false;
  if (!mismatch.resolutions.includes('restore') || mismatch.restoreValue === null) return false;

  const leaf = nodeTreeStore.getLeafByLocation(
    mismatch.nodeKey,
    mismatch.space,
    offsetHexToAddress(mismatch.offset),
  );
  if (!leaf) return false;

  const value = parseLeafValue(mismatch.restoreValue, leaf);
  if (!value) return false;

  const key = editKeyForLeaf(mismatch.nodeKey, leaf.space, leaf.address);
  // A facility's Restore is staged by that facility, like its other generated edits.
  if (mismatch.owner.kind === 'facility') {
    configEditor.applyEdit(key, value, { facilityId: mismatch.owner.facilityId });
  } else {
    configEditor.applyEdit(key, value);
  }
  return true;
}
