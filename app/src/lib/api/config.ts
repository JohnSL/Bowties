/**
 * Tauri IPC wrappers for configuration write operations.
 *
 * Per contracts/tauri-ipc.md TypeScript signatures — spec 007.
 */

import { invoke } from '@tauri-apps/api/core';
import { toCanonicalNodeKey, type NodeKeyInput } from '$lib/utils/nodeKey';

/**
 * Trigger an action element: write `value` to the node's memory at the
 * given space/address. This is a fire-once write that bypasses the
 * Save / Pending Change pipeline.
 *
 * @param nodeId   Node ID in dotted-hex.
 * @param space    Address space byte.
 * @param address  Absolute memory address.
 * @param size     Size in bytes (1, 2, 4, or 8).
 * @param value    Integer value to write.
 */
export async function triggerAction(
  nodeId: NodeKeyInput,
  space: number,
  address: number,
  size: number,
  value: number,
): Promise<void> {
  return await invoke<void>('trigger_action', { nodeId: toCanonicalNodeKey(nodeId), space, address, size, value });
}
