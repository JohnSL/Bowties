import type { OpenLayoutResult, OfflineNodeSnapshot, SnapshotValueNode } from '$lib/api/layout';
import type { DiscoveredNode } from '$lib/api/tauri';
import type { LayoutFile } from '$lib/types/bowtie';
import type { ConfigNode, NodeConfigTree, TreeConfigValue } from '$lib/types/nodeTree';
import { isPlaceholderInput } from '$lib/utils/nodeKey';
import { canonicalEventIdHex, parseEventIdHex } from '$lib/utils/serialize';
import { buildBowtieCatalog } from '$lib/api/bowties';
import { bowtieCatalogStore } from '$lib/stores/bowties.svelte';
import { layoutStore } from '$lib/stores/layout.svelte';
import { pendingChangesStore } from '$lib/stores/pendingChanges.svelte';
import { facilitiesStore } from '$lib/stores/facilities.svelte';
import { layoutNodeSnapshotsStore } from '$lib/stores/layoutNodeSnapshots.svelte';
import {
  failLayoutOpen,
  finishLayoutHydration,
  finishOfflineReplay,
  startLayoutHydration,
  startLayoutOpen,
  startOfflineReplay,
} from '$lib/stores/layoutOpenLifecycle';

interface OpenOfflineLayoutWithReplayArgs {
  path: string;
  openLayout: (path: string) => Promise<OpenLayoutResult>;
  hydrateOfflineSnapshots: (snapshots: readonly OfflineNodeSnapshot[]) => Promise<void>;
  resetSidebar: () => void;
  hydrateConnectorSelections?: (layout: LayoutFile) => void;
  onOpened?: () => void;
}

interface BuildOfflineTreesFromSnapshotsArgs {
  snapshots: readonly OfflineNodeSnapshot[];
  buildOfflineNodeTree: (nodeId: string) => Promise<NodeConfigTree>;
  onTreeBuildWarning?: (message: string) => void;
}

interface RehydrateOfflineStateFromSnapshotsArgs extends BuildOfflineTreesFromSnapshotsArgs {
  nodeIdStringToBytes: (nodeId: string) => number[];
  publishNodes: (nodes: DiscoveredNode[]) => void;
  clearConfigReadStatus: () => void;
  resetNodeTrees: () => void;
  setTree: (nodeId: string, tree: NodeConfigTree) => void;
  markNodeConfigRead: (nodeId: string) => void;
}

interface ResetLayoutStateForNoLayoutArgs {
  connected: boolean;
  reprobeLiveNodes?: boolean;
  clearPartialCaptureNodes: () => void;
  clearCurrentLayoutSnapshots: () => void;
  clearNodes: () => void;
  clearConfigReadStatus: () => void;
  resetNodeTrees: () => void;
  clearMetadata: () => void;
  clearPendingChanges: () => void;
  resetLayoutStore: () => void;
  resetSyncSessionAutoTrigger: () => void;
  resetSidebar: () => void;
  probeForNodes: () => Promise<void>;
}

interface ResetFreshLiveSessionStateArgs {
  hasLayoutFile: boolean;
  clearNodes: () => void;
  clearConfigReadStatus: () => void;
  resetSidebar: () => void;
  resetNodeTrees: () => void;
  clearNodesWithCdi: () => void;
}

interface RestoreRecentOfflineLayoutArgs {
  getRecentLayout: () => Promise<{ path?: string | null } | null>;
  restoreLayout: (path: string) => Promise<OpenLayoutResult>;
  clearRecentLayout: () => Promise<void>;
  resetLayoutStateForNoLayout: (reprobeLiveNodes?: boolean) => Promise<void>;
  resetLayoutOpenPhase: () => void;
  onRestored: (result: OpenLayoutResult) => void;
  onWarning: (message: string, error: unknown) => void;
}

export function buildOfflineDiscoveryNodes(
  snapshots: readonly OfflineNodeSnapshot[],
  nodeIdStringToBytes: (nodeId: string) => number[],
): DiscoveredNode[] {
  return snapshots
    .filter((s) => !isPlaceholderInput(s.nodeKey))
    .map((snapshot, index) => ({
      node_id: nodeIdStringToBytes(snapshot.nodeId!),
      alias: 0x700 + index,
      snip_data: {
        manufacturer: snapshot.snip.manufacturerName,
        model: snapshot.snip.modelName,
        hardware_version: '',
        software_version: snapshot.cdiRef.version,
        user_name: snapshot.snip.userName,
        user_description: snapshot.snip.userDescription,
      },
      snip_status: 'Complete',
      connection_status: 'Unknown',
      last_verified: null,
      last_seen: snapshot.capturedAt,
      cdi: null,
      pip_flags: null,
      pip_status: 'Unknown',
    }));
}

export async function buildOfflineTreesFromSnapshots({
  snapshots,
  buildOfflineNodeTree,
  onTreeBuildWarning,
}: BuildOfflineTreesFromSnapshotsArgs): Promise<NodeConfigTree[]> {
  // Filter out placeholders — they're reconstituted via the placeholder
  // factory in the backend and don't go through the offline CDI cache path.
  const realSnapshots = snapshots.filter((s) => !isPlaceholderInput(s.nodeKey));

  const results = await Promise.allSettled(
    realSnapshots.map((snapshot) => buildOfflineNodeTree(snapshot.nodeId!)),
  );

  return realSnapshots.map((snapshot, index) => {
    const result = results[index];
    if (result?.status === 'fulfilled') {
      return result.value;
    }

    const reason = String(result?.status === 'rejected' ? result.reason : 'Unknown error');
    if (reason.includes('CDI not available') || reason.includes('CDI not in cache')) {
      onTreeBuildWarning?.(
        `[offline] CDI not available for node ${snapshot.nodeId} — configuration cannot be displayed`,
      );
      return cdiUnavailableTree(snapshot);
    }

    onTreeBuildWarning?.(
      `[offline] Could not build CDI tree for node ${snapshot.nodeId}: ${reason}`,
    );
    return cdiUnavailableTree(snapshot);
  });
}

export async function rehydrateOfflineStateFromSnapshots({
  snapshots,
  nodeIdStringToBytes,
  buildOfflineNodeTree,
  publishNodes,
  clearConfigReadStatus,
  resetNodeTrees,
  setTree,
  markNodeConfigRead,
  onTreeBuildWarning,
}: RehydrateOfflineStateFromSnapshotsArgs): Promise<void> {
  const offlineNodes = buildOfflineDiscoveryNodes(snapshots, nodeIdStringToBytes);
  publishNodes(offlineNodes);
  clearConfigReadStatus();
  resetNodeTrees();

  const trees = await buildOfflineTreesFromSnapshots({
    snapshots,
    buildOfflineNodeTree,
    onTreeBuildWarning,
  });

  for (const tree of trees) {
    setTree(tree.nodeId, tree);
    markNodeConfigRead(tree.nodeId);
  }
}

export async function resetLayoutStateForNoLayout({
  connected,
  reprobeLiveNodes = true,
  clearPartialCaptureNodes,
  clearCurrentLayoutSnapshots,
  clearNodes,
  clearConfigReadStatus,
  resetNodeTrees,
  clearMetadata,
  clearPendingChanges,
  resetLayoutStore,
  resetSyncSessionAutoTrigger,
  resetSidebar,
  probeForNodes,
}: ResetLayoutStateForNoLayoutArgs): Promise<void> {
  clearPartialCaptureNodes();
  clearCurrentLayoutSnapshots();
  clearNodes();
  clearConfigReadStatus();
  resetNodeTrees();
  clearMetadata();
  clearPendingChanges();
  resetLayoutStore();
  resetSyncSessionAutoTrigger();
  resetSidebar();

  if (connected && reprobeLiveNodes) {
    await probeForNodes();
  }
}

export function resetFreshLiveSessionState({
  hasLayoutFile,
  clearNodes,
  clearConfigReadStatus,
  resetSidebar,
  resetNodeTrees,
  clearNodesWithCdi,
}: ResetFreshLiveSessionStateArgs): void {
  if (hasLayoutFile) return;

  clearNodes();
  clearConfigReadStatus();
  resetSidebar();
  resetNodeTrees();
  clearNodesWithCdi();
}

export async function restoreRecentOfflineLayout({
  getRecentLayout,
  restoreLayout,
  clearRecentLayout,
  resetLayoutStateForNoLayout,
  resetLayoutOpenPhase,
  onRestored,
  onWarning,
}: RestoreRecentOfflineLayoutArgs): Promise<boolean> {
  const recent = await getRecentLayout().catch((error) => {
    onWarning('[layout] Failed to read persisted startup layout:', error);
    return null;
  });

  if (!recent?.path) {
    return false;
  }

  try {
    const restored = await restoreLayout(recent.path);
    onRestored(restored);
    return true;
  } catch (error) {
    onWarning('[layout] Failed to restore startup layout:', error);
    await clearRecentLayout().catch((clearError) => {
      onWarning('[layout] Failed to clear invalid startup layout:', clearError);
    });
    await resetLayoutStateForNoLayout(false);
    resetLayoutOpenPhase();
    return false;
  }
}

function parseOfflineValue(value: string): TreeConfigValue {
  if (/^[0-9]+$/.test(value)) {
    return { type: 'int', value: parseInt(value, 10) };
  }
  if (/^[0-9]+\.[0-9]+$/.test(value)) {
    return { type: 'float', value: parseFloat(value) };
  }
  const eventBytes = parseEventIdHex(value);
  if (eventBytes) {
    return { type: 'eventId', bytes: eventBytes, hex: canonicalEventIdHex(eventBytes) };
  }
  return { type: 'string', value };
}

function createOfflineLeaf(
  space: number,
  address: number,
  value: string,
  segIdx: number,
  leafIdx: number,
): ConfigNode {
  const parsed = parseOfflineValue(value);
  const elementType = parsed.type === 'eventId' ? 'eventId' : parsed.type;
  return {
    kind: 'leaf',
    name: `0x${address.toString(16).toUpperCase().padStart(8, '0')}`,
    description: null,
    elementType,
    address,
    size: 8,
    space,
    path: [`seg:${segIdx}`, `elem:${leafIdx}`],
    value: parsed,
    eventRole: null,
    constraints: null,
    actionValue: 0,
    hintSlider: null,
    hintRadio: false,
    readOnly: true,
  };
}

/**
 * Build a placeholder tree for a node whose CDI is not available.
 * Renders a single empty segment with a description explaining the situation.
 */
export function cdiUnavailableTree(snapshot: OfflineNodeSnapshot): NodeConfigTree {
  const dottedId = snapshot.nodeId?.match(/.{1,2}/g)?.join('.') ?? snapshot.nodeKey;
  return {
    nodeId: dottedId,
    identity: {
      manufacturer: snapshot.snip.manufacturerName || null,
      model: snapshot.snip.modelName || null,
      hardwareVersion: null,
      softwareVersion: null,
    },
    segments: [
      {
        name: 'CDI Not Available',
        description:
          'The CDI definition for this node was not found in the global cache or the layout folder. ' +
          'Connect to the bus and read this node\u2019s configuration to cache its CDI.',
        origin: 0,
        space: 253,
        children: [],
      },
    ],
  };
}

export function treeFromSnapshot(snapshot: OfflineNodeSnapshot): NodeConfigTree {
  const merged = new Map<string, Record<string, string>>();

  const flatten = (
    node: SnapshotValueNode,
    path: string[] = [],
  ): Array<{ path: string[]; value: string; space?: number; offset?: string }> => {
    if (node && typeof node === 'object' && 'value' in node) {
      const leaf = node as { value: string; space?: number; offset?: string };
      return [{ path, value: leaf.value, space: leaf.space, offset: leaf.offset }];
    }

    if (!node || typeof node !== 'object') return [];
    const out: Array<{ path: string[]; value: string; space?: number; offset?: string }> = [];
    for (const [key, value] of Object.entries(node as Record<string, SnapshotValueNode>)) {
      out.push(...flatten(value, [...path, key]));
    }
    return out;
  };

  for (const entry of flatten(snapshot.config ?? {})) {
    if (entry.space === undefined || !entry.offset) continue;
    const spaceKey = String(entry.space);
    const offsets = merged.get(spaceKey) ?? {};
    offsets[entry.offset.toUpperCase()] = entry.value;
    merged.set(spaceKey, offsets);
  }

  const segments = Array.from(merged.entries()).map(([spaceKey, offsets], segIdx) => {
    const space = Number(spaceKey);
    const children: ConfigNode[] = Object.entries(offsets)
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([offset, value], leafIdx) => {
        const address = Number.parseInt(offset.replace(/^0x/i, ''), 16) || 0;
        return createOfflineLeaf(space, address, value, segIdx, leafIdx);
      });

    return {
      name: `Space ${space}`,
      description: null,
      origin: 0,
      space,
      children,
    };
  });

  return {
    nodeId: snapshot.nodeId?.match(/.{1,2}/g)?.join('.') ?? snapshot.nodeKey,
    identity: {
      manufacturer: snapshot.snip.manufacturerName || null,
      model: snapshot.snip.modelName || null,
      hardwareVersion: null,
      softwareVersion: null,
    },
    segments,
  };
}

export async function openOfflineLayoutWithReplay({
  path,
  openLayout,
  hydrateOfflineSnapshots,
  resetSidebar,
  hydrateConnectorSelections,
  onOpened,
}: OpenOfflineLayoutWithReplayArgs): Promise<OpenLayoutResult> {
  startLayoutOpen();

  try {
    const result = await openLayout(path);

    facilitiesStore.beginOpen(result.panelMigration ?? null);
    resetSidebar();
    startLayoutHydration();
    await hydrateOfflineSnapshots(result.nodeSnapshots);
    finishLayoutHydration();

    const context = {
      layoutId: result.layoutId,
      rootPath: path,
      mode: 'offline_file',
      capturedAt: result.capturedAt,
      pendingChangeCount: result.pendingChangeCount,
      // S8/S9: seed the saved-node roster from the snapshots that just came
      // from disk. For real nodes, normalize to canonical (uppercase, no dots).
      // For placeholders, use nodeKey as-is (it's already canonical).
      layoutNodeIds: result.nodeSnapshots.map(
        (s) => isPlaceholderInput(s.nodeKey) ? s.nodeKey : s.nodeId!.replace(/\./g, '').toUpperCase(),
      ),
    } as const;

    layoutStore.hydrateOfflineLayout(result.layout, context);
    layoutNodeSnapshotsStore.replace(result.nodeSnapshots);
  hydrateConnectorSelections?.(result.layout);

    startOfflineReplay();
    await pendingChangesStore.reloadFromBackend();
    onOpened?.();
    finishOfflineReplay();

    // Build the bowtie catalog from offline data now that all trees are hydrated.
    // The backend's build_offline_node_tree accumulated config values + profile roles
    // during hydration; this call uses that data to build the catalog efficiently
    // and emits cdi-read-complete so bowtieCatalogStore is populated.
    const catalog = await buildBowtieCatalog(result.layout);
    bowtieCatalogStore.setCatalog(catalog);

    return result;
  } catch (error) {
    failLayoutOpen();
    throw error;
  }
}