/**
 * Save As orchestrator — copy the open layout folder, continue in the copy,
 * then save the unsaved edits there. The original stays as last saved.
 *
 * ADR-0005 (Save As extension): the backend owns the folder copy. This module
 * owns the order of the frontend steps around it. The `save` it is given must
 * be the offline save: Save As never writes to the boards.
 */

import type { SwitchedLayoutContext } from '$lib/api/layout';
import type { KnownLayoutEntry } from '$lib/api/startup';
import type { ActiveLayoutContext } from '$lib/stores/layout.svelte';
import type { KnownLayoutsSink } from './startupOrchestrator';

export interface SaveLayoutAsArgs<R = unknown> {
  /** Name typed for the new layout. */
  name: string;
  /** Folder for the copy (new or empty). */
  path: string;
  /** Copy the open layout to `path` and repoint the backend to the copy. */
  switchToCopy: (path: string) => Promise<SwitchedLayoutContext>;
  setActiveContext: (context: ActiveLayoutContext) => void;
  api: { addKnownLayout: (entry: KnownLayoutEntry) => Promise<KnownLayoutEntry[]> };
  store: KnownLayoutsSink;
  /** Save the unsaved edits into the layout at `path`. */
  save: (path: string) => Promise<R>;
}

/**
 * Throws when the copy or the save fails. A failed copy changes nothing; a
 * failed save leaves the copy open, so a later Save cannot write the original.
 */
export async function saveLayoutAs<R>(args: SaveLayoutAsArgs<R>): Promise<R> {
  const { layoutNodeKeys, capturedAt, ...context } = await args.switchToCopy(args.path);
  args.setActiveContext({
    ...context,
    capturedAt: capturedAt ?? undefined,
    layoutNodeIds: layoutNodeKeys,
  });

  try {
    const entries = await args.api.addKnownLayout({
      name: args.name.trim(),
      path: args.path,
      lastOpened: new Date().toISOString(),
    });
    args.store.setEntries(entries);
  } catch {
    // The copy is open and usable without a list entry; the save matters more.
  }

  return args.save(args.path);
}
