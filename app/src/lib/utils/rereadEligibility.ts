/**
 * rereadEligibility — pure rule for whether Re-Read Node Configuration may
 * start for a node (Spec 022). Callers gather the facts from their stores and
 * show the message for the returned code; this module owns the precedence.
 */

export interface RereadFacts {
  isPlaceholder: boolean;
  isOffline: boolean;
  /** This node is being re-read. */
  isReading: boolean;
  /** Any node is being re-read. */
  anyReading: boolean;
  /** The first configuration read of the layout is running. */
  firstReadRunning: boolean;
  isWriting: boolean;
  /** This node holds edits not yet saved. */
  hasUnsavedEdits: boolean;
}

export type RereadBlockReason =
  | 'placeholder'
  | 'offline'
  | 'reading'
  | 'otherReading'
  | 'firstRead'
  | 'writing'
  | 'unsavedEdits';

export const REREAD_BLOCK_MESSAGES: Record<RereadBlockReason, string> = {
  placeholder: 'Placeholder boards have no node to read',
  offline: 'Node is offline',
  reading: 'A re-read is already in progress',
  otherReading: 'Another node is being read',
  firstRead: 'Configuration is being read for the first time',
  writing: 'Configuration is being written to the nodes',
  unsavedEdits: 'Save or discard your edits to this node first',
};

/** Tooltip for actions (Apply, Restore) that are unavailable while any re-read runs. */
export const REREAD_IN_PROGRESS_MESSAGE = 'Configuration re-read in progress';

export function rereadBlockMessage(code: RereadBlockReason): string {
  return REREAD_BLOCK_MESSAGES[code];
}

/** The first reason a re-read is blocked, or null when it may start. */
export function rereadEligibility(facts: RereadFacts): RereadBlockReason | null {
  if (facts.isPlaceholder) return 'placeholder';
  if (facts.isOffline) return 'offline';
  if (facts.isReading) return 'reading';
  if (facts.anyReading) return 'otherReading';
  if (facts.firstReadRunning) return 'firstRead';
  if (facts.isWriting) return 'writing';
  if (facts.hasUnsavedEdits) return 'unsavedEdits';
  return null;
}
