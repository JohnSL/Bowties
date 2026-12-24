//! IPC boundary for "write layout to boards" (spec 023). The workflow lives in
//! [`crate::board_write`]; this module adapts the live connection to it and
//! translates its result.

use crate::board_write::{
    self, BoardOutcome, BoardPort, BoardResult, CompareOutcome, IdentityReply,
};
use crate::state::AppState;
use bowties_core::layout::node_snapshot::NodeSnapshot;
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CompareResult {
    Complete { boards: Vec<BoardDto> },
    Cancelled,
    Failed { message: String },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardDto {
    pub node_key: String,
    #[serde(flatten)]
    pub status: BoardStatusDto,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum BoardStatusDto {
    Ready,
    Skipped { reason: String },
    NotRead { reason: String },
}

impl From<CompareOutcome> for CompareResult {
    fn from(outcome: CompareOutcome) -> Self {
        match outcome {
            CompareOutcome::Complete(boards) => CompareResult::Complete {
                boards: boards.into_iter().map(BoardDto::from).collect(),
            },
            CompareOutcome::Cancelled => CompareResult::Cancelled,
            CompareOutcome::Failed(message) => CompareResult::Failed { message },
        }
    }
}

impl From<BoardResult> for BoardDto {
    fn from(board: BoardResult) -> Self {
        BoardDto {
            node_key: board.node_key,
            status: match board.outcome {
                BoardOutcome::Ready => BoardStatusDto::Ready,
                BoardOutcome::Skipped(reason) => BoardStatusDto::Skipped { reason },
                BoardOutcome::NotRead(reason) => BoardStatusDto::NotRead { reason },
            },
        }
    }
}

/// Adapts the CDI cache and the live connection to the workflow's `BoardPort`.
struct LiveBoards<'a> {
    state: &'a AppState,
    app: &'a tauri::AppHandle,
    root_path: PathBuf,
}

impl LiveBoards<'_> {
    /// `None` when the board is not on the bus or has no peer session.
    async fn session(&self, node_key: &str) -> Option<lcc_rs::PeerSessionHandle> {
        let key = crate::node_key::NodeKey::parse(node_key).ok()?;
        let node_id = self
            .state
            .node_registry
            .get_by_node_key(&key)
            .await?
            .node_id()?;
        self.state.peer_session(node_id).await.ok()
    }
}

impl BoardPort for LiveBoards<'_> {
    fn cdi_available(&self, snapshot: &NodeSnapshot) -> bool {
        self.root_path.to_str().is_some_and(|root| {
            super::sync_panel::resolve_layout_cdi_from_snapshot(snapshot, root, self.app).is_ok()
        })
    }

    async fn is_online(&self, node_key: &str) -> bool {
        self.session(node_key).await.is_some()
    }

    async fn identity(&self, node_key: &str) -> IdentityReply {
        let Some(session) = self.session(node_key).await else {
            return IdentityReply::Failed("The board went offline.".to_string());
        };
        match session.query_snip().await {
            Ok(lcc_rs::QueryOutcome::Complete(snip)) => IdentityReply::Reported(snip),
            Ok(lcc_rs::QueryOutcome::NotSupported) => IdentityReply::NotSupported,
            Ok(lcc_rs::QueryOutcome::Timeout) => IdentityReply::Timeout,
            Err(error) => IdentityReply::Failed(error.to_string()),
        }
    }
}

/// Compare every board in the open layout with its live identity. Writes
/// nothing. Cancel with `cancel_config_reading` and the same `run_id`.
#[tauri::command]
pub async fn compare_layout_to_boards(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    run_id: String,
) -> Result<CompareResult, String> {
    let connected = state.is_connected().await;
    let outcome = board_write::compare_layout(
        &state.config_read_guard,
        &state.layout_state,
        connected,
        &run_id,
        |root| LiveBoards {
            state: &state,
            app: &app,
            root_path: root.to_path_buf(),
        },
    )
    .await;
    Ok(outcome.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board_write::BoardOutcome;
    use serde_json::{json, to_value};

    #[test]
    fn each_outcome_has_the_contract_json_shape() {
        let board = |node_key: &str, outcome| BoardResult {
            node_key: node_key.to_string(),
            outcome,
        };
        let complete = CompareOutcome::Complete(vec![
            board("a", BoardOutcome::Ready),
            board("b", BoardOutcome::Skipped("s".to_string())),
            board("c", BoardOutcome::NotRead("n".to_string())),
        ]);

        for (outcome, expected) in [
            (
                complete,
                json!({ "kind": "complete", "boards": [
                    { "nodeKey": "a", "status": "ready" },
                    { "nodeKey": "b", "status": "skipped", "reason": "s" },
                    { "nodeKey": "c", "status": "notRead", "reason": "n" },
                ]}),
            ),
            (CompareOutcome::Cancelled, json!({ "kind": "cancelled" })),
            (
                CompareOutcome::Failed("m".to_string()),
                json!({ "kind": "failed", "message": "m" }),
            ),
        ] {
            assert_eq!(to_value(CompareResult::from(outcome)).unwrap(), expected);
        }
    }
}
