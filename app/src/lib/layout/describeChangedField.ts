import { nodeTreeStore } from '$lib/stores/nodeTree.svelte';
import { formatSnapshotValue } from '$lib/utils/formatters';
import { makeValueResolver } from '$lib/utils/displayResolution';
import { toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';
import { buildElementLabel, findLeafByPath } from '$lib/types/nodeTree';

/**
 * Describe one field a re-read found changed on the node: the element label
 * (as the Bowtie element links show it) and the old and new values formatted
 * through the leaf's option list. Returns null when the leaf is not in the live
 * tree (a removed field, or no tree path), so the caller can fall back to the
 * raw strings.
 */
export function describeChangedField(
  nodeId: NodeKeyInput,
  treePath: string[],
  oldValue: string | null,
  newValue: string | null,
): { label: string; was: string; now: string } | null {
  if (treePath.length === 0) return null;
  const canonical = toCanonicalNodeKey(nodeId);
  const tree = nodeTreeStore.getTree(canonical);
  const leaf = tree ? findLeafByPath(tree, treePath) : undefined;
  if (!tree || !leaf) return null;
  const mapEntries = leaf.constraints?.mapEntries;
  return {
    label: buildElementLabel(tree, leaf, makeValueResolver(canonical)),
    was: formatSnapshotValue(oldValue, leaf.elementType, mapEntries),
    now: formatSnapshotValue(newValue, leaf.elementType, mapEntries),
  };
}
