//! Emit stage of the panel compiler.
//!
//! A pure function of resolved per-lamp data: the plan stage in
//! [`super::compiler`] chooses each lamp's row and checks pin owners; this stage
//! only writes the recipe for those choices. It holds no output owners, claimed
//! rows or board row lists, so the same input always produces the same edits.
//! It also declares which written paths are inputs read back from the node.

use crate::signaling::compiler::{direct_lamp_path, EditValue, FieldRole, NodeConfigEdit, PanelLampField};

/// Every lamp of a panel, resolved, in entry order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelEmitInput {
    pub lamps: Vec<LampEmit>,
}

/// One lamp's resolved board data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LampEmit {
    /// The panel entry the lamp belongs to, carried onto every edit it writes.
    pub entry_id: String,
    pub node_key: String,
    /// 1-based Direct Lamp row the lamp occupies.
    pub row: u32,
    /// 1-based physical output pin written to the row's Lamp Selection; `None` when the
    /// pin is unknown (unreadable), which writes no Lamp Selection edit but still reads it.
    pub pin: Option<u32>,
    pub on: [u8; 8],
    pub off: [u8; 8],
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelEmit {
    pub edits: Vec<NodeConfigEdit>,
    /// `(node_key, path)` of written paths whose value is also read from the
    /// node: each row's Lamp Selection (the pin is the row's effective selection).
    pub node_read: Vec<(String, String)>,
}

/// Write the recipe for every resolved lamp; each node's edits are contiguous,
/// nodes in order of first appearance.
pub fn emit_panel(input: &PanelEmitInput) -> PanelEmit {
    let mut out = PanelEmit::default();
    for lamp in &input.lamps {
        let path = direct_lamp_path(lamp.row);
        let mut push = |leaf: &str, field: PanelLampField, value: EditValue| {
            out.edits.push(NodeConfigEdit {
                node_key: lamp.node_key.clone(),
                path: format!("{path}/{leaf}"),
                value,
                part_id: Some(lamp.entry_id.clone()),
                role: Some(FieldRole::PanelLamp { field }),
            });
        };
        if let Some(pin) = lamp.pin {
            push("Lamp Selection", PanelLampField::Pin, EditValue::Int { value: i64::from(pin) });
        }
        push("Lamp On", PanelLampField::OnEvent, EditValue::EventId { bytes: lamp.on });
        push("Lamp Off", PanelLampField::OffEvent, EditValue::EventId { bytes: lamp.off });
        push("Lamp Description", PanelLampField::Description, EditValue::String { value: lamp.name.clone() });
        out.node_read.push((lamp.node_key.clone(), format!("{path}/Lamp Selection")));
    }
    group_edits_by_node(&mut out.edits);
    out
}

/// Stable-group edits so each node's edits are contiguous, nodes in order of first appearance.
fn group_edits_by_node(edits: &mut [NodeConfigEdit]) {
    let mut order: Vec<String> = Vec::new();
    for edit in edits.iter() {
        if !order.contains(&edit.node_key) {
            order.push(edit.node_key.clone());
        }
    }
    edits.sort_by_key(|e| order.iter().position(|k| *k == e.node_key));
}
