//! Where a board's live values (spec 023, S5/D2) meet the layout tree.
//!
//! The values are held by the board's `LiveNodeProxy`; `LayoutState` never
//! holds them. A tree served to the editor is a copy with them overlaid.

use bowties_core::layout::layout_values::{overlay_live_values, LiveValues};
use bowties_core::node_tree::{count_leaves, NodeConfigTree};
use bowties_core::readings::BoardLoss;
use lcc_rs::{ConnectionStatus, NodeID};

use crate::node_key::NodeKey;
use crate::node_proxy::NodeProxyHandle;
use crate::node_registry::NodeRegistry;
use crate::readings::ReadingsBoard;
use crate::state::AppState;

/// The tree to serve for a board: the layout's `tree` with the values held by
/// its proxy. The result is for display; never write it back to `LayoutState`.
pub async fn with_live_values(
    mut tree: NodeConfigTree,
    proxy: Option<&NodeProxyHandle>,
) -> NodeConfigTree {
    if let Some(proxy) = proxy {
        overlay_live_values(&mut tree, &proxy.get_live_values().await);
    }
    tree
}

/// Keep the values a complete read returned on the board's proxy, replacing
/// any it had. The proxy is looked up now, so a board that went away during
/// the read keeps nothing. True when there are new values for the editor.
pub async fn store_live_values(registry: &NodeRegistry, key: &NodeKey, live: LiveValues) -> bool {
    let Some(proxy) = registry.get_by_node_key(key).await else {
        return false;
    };
    let has_values = !live.is_empty();
    proxy.set_live_values(live).await.is_ok() && has_values
}

/// Mark a board as not responding, which clears its live values (D4) and tells
/// the readings service the board is gone. True when there were live values to
/// clear.
pub async fn mark_not_responding(proxy: &NodeProxyHandle, readings: &ReadingsBoard) -> bool {
    let had_values = !proxy.get_live_values().await.is_empty();
    let _ = proxy
        .update_connection_status(ConnectionStatus::NotResponding, None)
        .await;
    if let Some(node_id) = proxy.node_id() {
        readings.board_lost(NodeKey::from_node_id(node_id), BoardLoss::NotResponding);
    }
    had_values
}

/// Tell a board's proxy the board restarted, which clears its live values.
/// True when there were values to clear.
pub async fn note_restarted(proxy: &NodeProxyHandle) -> bool {
    let had_values = !proxy.get_live_values().await.is_empty();
    let _ = proxy.node_reinitialised().await;
    had_values
}

/// Drop a board's proxy and tell the readings service the board is gone. True
/// when live values went with it.
pub async fn remove_board(
    registry: &NodeRegistry,
    node_id: &NodeID,
    readings: &ReadingsBoard,
) -> bool {
    let had_values = match registry.get(node_id).await {
        Some(proxy) => !proxy.get_live_values().await.is_empty(),
        None => false,
    };
    registry.remove(node_id).await;
    readings.board_lost(NodeKey::from_node_id(*node_id), BoardLoss::Removed);
    had_values
}

/// Tell the editor to reload a board's tree. Call without the layout lock held.
pub(crate) async fn emit_board_tree_updated(app: &tauri::AppHandle, state: &AppState, key: &NodeKey) {
    let leaf_count = state
        .layout_state
        .read()
        .await
        .as_ref()
        .and_then(|layout| layout.config_tree(key))
        .map_or(0, count_leaves);
    crate::commands::cdi::emit_node_tree_updated(app, &key.to_string(), leaf_count);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use bowties_core::layout::layout_values::split_live_values;
    use bowties_core::node_proxy::LiveNodeProxy;
    use bowties_core::node_tree::{build_node_config_tree, ConfigNode, ConfigValue, LeafNode};

    const NODE: &str = "05.02.01.02.03.00";

    fn leaf<'a>(tree: &'a mut NodeConfigTree, name: &str) -> &'a mut LeafNode {
        tree.segments[0]
            .children
            .iter_mut()
            .find_map(|node| match node {
                ConfigNode::Leaf(leaf) if leaf.name == name => Some(leaf),
                _ => None,
            })
            .expect("leaf")
    }

    /// Mode belongs to the layout; Volts is excluded from it.
    fn layout_tree() -> NodeConfigTree {
        let cdi = lcc_rs::cdi::parser::parse_cdi(
            r#"<cdi><segment space="253" origin="0"><name>Status</name>
                <int size="1"><name>Mode</name></int>
                <int size="1"><name>Volts</name></int>
            </segment></cdi>"#,
        )
        .unwrap();
        let mut tree = build_node_config_tree(NODE, &cdi);
        leaf(&mut tree, "Mode").value = Some(ConfigValue::Int { value: 1 });
        leaf(&mut tree, "Volts").excluded_from_layout = true;
        tree
    }

    pub(crate) fn live_proxy() -> NodeProxyHandle {
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        let (all_tx, _) = tokio::sync::broadcast::channel(1);
        let transport = lcc_rs::TransportHandle::from_parts(tx, all_tx, Default::default());
        let node_id = lcc_rs::NodeID::from_hex_string(NODE).unwrap();
        NodeProxyHandle::Live(LiveNodeProxy::spawn(node_id, 0x100, transport, 0x001))
    }

    fn read_values(volts: i64) -> LiveValues {
        let mut tree = layout_tree();
        leaf(&mut tree, "Volts").value = Some(ConfigValue::Int { value: volts });
        split_live_values(&mut tree)
    }

    fn values(tree: &mut NodeConfigTree) -> (Option<ConfigValue>, Option<ConfigValue>) {
        (leaf(tree, "Mode").value.clone(), leaf(tree, "Volts").value.clone())
    }

    fn int(value: i64) -> Option<ConfigValue> {
        Some(ConfigValue::Int { value })
    }

    #[tokio::test]
    async fn a_served_tree_is_the_layout_tree_with_the_boards_live_values() {
        let proxy = live_proxy();

        let mut served = with_live_values(layout_tree(), None).await;
        assert_eq!(values(&mut served), (int(1), None));
        let mut served = with_live_values(layout_tree(), Some(&proxy)).await;
        assert_eq!(values(&mut served), (int(1), None));

        proxy.set_live_values(read_values(14)).await.unwrap();
        let mut served = with_live_values(layout_tree(), Some(&proxy)).await;
        assert_eq!(values(&mut served), (int(1), int(14)));
    }

    #[tokio::test]
    async fn a_restarted_board_loses_its_live_values_and_says_whether_it_had_any() {
        let proxy = live_proxy();
        assert!(!note_restarted(&proxy).await);

        proxy.set_live_values(read_values(14)).await.unwrap();
        assert!(note_restarted(&proxy).await);
        assert!(proxy.get_live_values().await.is_empty());
    }

    #[tokio::test]
    async fn marking_or_removing_a_board_reports_whether_live_values_went_with_it() {
        let registry = NodeRegistry::new();
        let key = NodeKey::parse(NODE).unwrap();
        let node_id = key.as_node_id().unwrap();
        let proxy = live_proxy();
        let readings = ReadingsBoard::default();
        registry.insert(key, proxy.clone()).await;

        assert!(!mark_not_responding(&proxy, &readings).await);
        assert!(store_live_values(&registry, &key, read_values(14)).await);
        assert!(mark_not_responding(&proxy, &readings).await);
        assert!(proxy.get_live_values().await.is_empty());
        assert!(!store_live_values(&registry, &key, LiveValues::default()).await);

        assert!(store_live_values(&registry, &key, read_values(14)).await);
        assert!(remove_board(&registry, &node_id, &readings).await);
        assert!(registry.get(&node_id).await.is_none());
        assert!(!remove_board(&registry, &node_id, &readings).await);
    }
}
