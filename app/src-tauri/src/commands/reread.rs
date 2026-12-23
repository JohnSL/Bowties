//! IPC boundary for the node re-read workflow (Spec 022). Validation and
//! error translation only; sequencing lives in `crate::reread`.

use crate::reread::{
    layout_check_dto, managed_fields_dto, LayoutCheckDto, ManagedFieldSummaryDto, RereadFailure, RereadResult,
};
use crate::state::AppState;

/// Re-read one node's configuration and compare it with the saved values.
/// Failures are returned as `RereadResult::Failed`, never as an IPC error.
#[tauri::command]
pub async fn reread_node_config(
    state: tauri::State<'_, AppState>,
    app_handle: tauri::AppHandle,
    node_id: String,
    read_id: String,
    timeout_ms: Option<u64>,
) -> Result<RereadResult, String> {
    if node_id.trim().is_empty() || read_id.trim().is_empty() {
        return Ok(RereadResult::Failed {
            reason: RereadFailure::NotEligible,
            message: "A node id and a read id are required.".to_string(),
        });
    }
    Ok(crate::reread::run_reread(&state, &app_handle, node_id.trim(), read_id, timeout_ms).await)
}

/// The layout check: managed-field mismatches, facilities that could not be
/// checked, and panel pin clashes; empty when no layout is open.
#[tauri::command]
pub async fn get_layout_mismatches(state: tauri::State<'_, AppState>) -> Result<LayoutCheckDto, String> {
    let guard = state.layout_state.read().await;
    Ok(layout_check_dto(guard.as_ref()))
}

/// The node's managed fields grouped by owner (node overview list).
#[tauri::command]
pub async fn get_managed_fields(
    state: tauri::State<'_, AppState>,
    node_key: String,
) -> Result<ManagedFieldSummaryDto, String> {
    let guard = state.layout_state.read().await;
    Ok(managed_fields_dto(guard.as_ref(), &node_key))
}
