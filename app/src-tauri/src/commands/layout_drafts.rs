//! Tauri commands for LayoutState draft-layer sync (Spec 018 / S6 bugfix).
//!
//! Bridges the frontend's collected `LayoutEditDelta`s into
//! `LayoutState.drafts` so backend read paths (today: facility bowtie
//! composition) can observe frontend-side pending edits before save.
//!
//! See ADR-0015 (`0015-backend-layout-state-single-owner.md`) — the
//! drafts layer was designed for exactly this seam; S6 activated it.
//!
//! Contract:
//! * `sync_layout_drafts(deltas, configDrafts)` — the frontend sends its
//!   *complete* current delta set (matches `collectDeltas()` semantics) and
//!   its complete unsaved configuration edits; the backend clones the saved
//!   documents and applies the deltas into the drafts layer, and keeps the
//!   config drafts for `LayoutState::effective_config_tree`. Idempotent
//!   w.r.t. any given input. `configDrafts` may be omitted (empty).
//! * `clear_layout_drafts()` — called on Discard and after Save (the
//!   save flow also folds drafts into the saved layer as part of the
//!   same write).

use crate::state::AppState;

#[tauri::command]
pub async fn sync_layout_drafts(
    deltas: Vec<crate::layout::types::LayoutEditDelta>,
    config_drafts: Option<Vec<bowties_core::signaling::slots::DraftEdit>>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let mut layout_guard = state.layout_state.write().await;
    let layout_state = layout_guard
        .as_mut()
        .ok_or_else(|| "no layout is open".to_string())?;
    layout_state
        .sync_drafts(&deltas)
        .map_err(|e| e.to_string())?;
    layout_state.sync_config_drafts(config_drafts.unwrap_or_default());
    Ok(())
}

#[tauri::command]
pub async fn clear_layout_drafts(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let mut layout_guard = state.layout_state.write().await;
    if let Some(layout_state) = layout_guard.as_mut() {
        layout_state.clear_drafts();
    }
    Ok(())
}

/// Discard every node's unsaved captured changes (the re-read "Discard" path)
/// and tell the frontend to reload each dropped node's tree. No open layout is
/// a no-op.
#[tauri::command]
pub async fn discard_captured_changes(
    state: tauri::State<'_, AppState>,
    app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let reloads: Vec<(String, usize)> = {
        let mut layout_guard = state.layout_state.write().await;
        let Some(layout_state) = layout_guard.as_mut() else {
            return Ok(());
        };
        discard_captured(layout_state)
            .into_iter()
            .map(|key| {
                let leaf_count = layout_state
                    .config_tree(&key)
                    .map(bowties_core::node_tree::count_leaves)
                    .unwrap_or(0);
                (key.to_string(), leaf_count)
            })
            .collect()
    };
    for (node_id, leaf_count) in reloads {
        crate::commands::cdi::emit_node_tree_updated(&app_handle, &node_id, leaf_count);
    }
    Ok(())
}

/// Drop every node's unsaved captured state (tree, read time, dispositions)
/// and return the keys that were dropped, so the caller can tell the frontend
/// to reload them. Owner of the testable logic behind `discard_captured_changes`.
pub(crate) fn discard_captured(layout_state: &mut bowties_core::layout::state::LayoutState) -> Vec<bowties_core::node_key::NodeKey> {
    layout_state.discard_unsaved_captures()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::test_support::state_with_unsaved_reread;
    use bowties_core::layout::pending_changes::PendingChangeStatus;

    #[test]
    fn discard_returns_the_dropped_keys_and_effective_rows_fall_back_to_saved() {
        let (mut ls, key) = state_with_unsaved_reread();
        assert_eq!(ls.effective_pending_changes()[0].status, PendingChangeStatus::AlreadyApplied);
        assert!(ls.has_unsaved_capture(&key));

        let dropped = discard_captured(&mut ls);

        assert_eq!(dropped, vec![key]);
        assert!(!ls.has_unsaved_capture(&key));
        assert_eq!(ls.effective_pending_changes()[0].status, PendingChangeStatus::Pending);
        assert!(discard_captured(&mut ls).is_empty());
    }
}
