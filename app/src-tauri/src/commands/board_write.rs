//! IPC boundary for "write layout to boards" (spec 023). The workflow lives in
//! [`crate::board_write`]; this module adapts the live connection to it and
//! translates its result.

use crate::board_write::{
    self, BoardOutcome, BoardPort, BoardReading, BoardResult, CompareOutcome, IdentityReply,
    ReadProgress,
};
use crate::config_read::ReadOutcome;
use crate::config_read_guard::ConfigReadToken;
use crate::state::AppState;
use bowties_core::board_compare::{BoardFields, FieldDifference};
use bowties_core::layout::node_snapshot::NodeSnapshot;
use bowties_core::node_tree::LeafType;
use serde::Serialize;
use std::path::PathBuf;
use tauri::Emitter;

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
    #[serde(rename_all = "camelCase")]
    Compared {
        differences: Vec<FieldDifferenceDto>,
        not_comparable_count: usize,
    },
    Skipped { reason: String },
    NotRead { reason: String },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDifferenceDto {
    pub path: Vec<String>,
    pub space: u8,
    pub offset: String,
    pub element_type: LeafType,
    pub board_value: String,
    pub layout_value: String,
}

/// `board-write-progress` event payload.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardWriteProgress {
    pub run_id: String,
    pub stage: &'static str,
    #[serde(flatten)]
    pub event: ProgressEventDto,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProgressEventDto {
    #[serde(rename_all = "camelCase")]
    Started { node_keys: Vec<String> },
    #[serde(rename_all = "camelCase")]
    Advanced { node_key: String, done: usize, total: usize },
    #[serde(rename_all = "camelCase")]
    Finished { node_key: String, succeeded: bool },
}

impl BoardWriteProgress {
    fn reading(run_id: &str, progress: ReadProgress) -> Self {
        BoardWriteProgress {
            run_id: run_id.to_string(),
            stage: "reading",
            event: progress.into(),
        }
    }
}

impl From<ReadProgress> for ProgressEventDto {
    fn from(progress: ReadProgress) -> Self {
        match progress {
            ReadProgress::Started { node_keys } => ProgressEventDto::Started { node_keys },
            ReadProgress::Advanced { node_key, done, total } => {
                ProgressEventDto::Advanced { node_key, done, total }
            }
            ReadProgress::Finished { node_key, succeeded } => {
                ProgressEventDto::Finished { node_key, succeeded }
            }
        }
    }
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
                BoardOutcome::Compared(BoardFields { differences, not_comparable }) => {
                    BoardStatusDto::Compared {
                        differences: differences.into_iter().map(FieldDifferenceDto::from).collect(),
                        not_comparable_count: not_comparable,
                    }
                }
                BoardOutcome::Skipped(reason) => BoardStatusDto::Skipped { reason },
                BoardOutcome::NotRead(reason) => BoardStatusDto::NotRead { reason },
            },
        }
    }
}

impl From<FieldDifference> for FieldDifferenceDto {
    fn from(difference: FieldDifference) -> Self {
        FieldDifferenceDto {
            path: difference.path,
            space: difference.space,
            offset: format!("0x{:08X}", difference.address),
            element_type: difference.element_type,
            board_value: difference.board_value,
            layout_value: difference.layout_value,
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

    async fn read_board(
        &self,
        board: &NodeSnapshot,
        token: &ConfigReadToken,
        on_progress: &(dyn Fn(usize, usize) + Send + Sync),
    ) -> BoardReading {
        let failed = |reason: &str| BoardReading::Failed(reason.to_string());
        let Some(root) = self.root_path.to_str() else {
            return failed("The layout folder name cannot be read.");
        };
        let cdi = match super::sync_panel::resolve_layout_cdi_from_snapshot(board, root, self.app) {
            Ok(cdi) => cdi,
            Err(error) => return BoardReading::Failed(error),
        };
        let Some(session) = self.session(&board.node_key).await else {
            return failed("The board went offline.");
        };

        let board_read = super::cdi::BoardRead::new(&cdi);
        let total = board_read.total_elements();
        on_progress(0, total);
        let buffer = board_read
            .run(
                self.state,
                &session,
                token,
                &board.node_key,
                lcc_rs::constants::READ_MEMORY_TIMEOUT_MS,
                // The start is already reported.
                |done, _, _, _| {
                    if done > 0 {
                        on_progress(done, total)
                    }
                },
            )
            .await;
        match &buffer.outcome {
            ReadOutcome::Complete => {}
            ReadOutcome::Failed { message, .. } => return BoardReading::Failed(message.clone()),
            ReadOutcome::Cancelled => return BoardReading::Cancelled,
        }
        // The stage reports before each batch, so the last one is still owed.
        on_progress(buffer.successful_elements, total);

        let profile_inputs =
            super::cdi::load_profile_inputs(&cdi, &board.node_key, self.app, self.state).await;
        let profile = profile_inputs
            .as_ref()
            .map(|(profile, selections, shared)| (profile, selections, shared.as_ref()));
        BoardReading::Read(crate::config_read::build_annotated_tree(
            &board.node_key,
            &cdi,
            &buffer.raw,
            profile,
        ))
    }
}

/// Compare every board in the open layout with the live board. Writes nothing
/// and reports `board-write-progress` while reading. Cancel with
/// `cancel_config_reading` and the same `run_id`.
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
        |progress| {
            let _ = app.emit("board-write-progress", BoardWriteProgress::reading(&run_id, progress));
        },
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
    use bowties_core::board_compare::FieldDifference;
    use bowties_core::node_tree::LeafType;
    use serde_json::{json, to_value};

    #[test]
    fn each_outcome_has_the_contract_json_shape() {
        let board = |node_key: &str, outcome| BoardResult {
            node_key: node_key.to_string(),
            outcome,
        };
        let complete = CompareOutcome::Complete(vec![
            board(
                "a",
                BoardOutcome::Compared(BoardFields {
                    differences: vec![FieldDifference {
                        path: vec!["Config".to_string(), "Event".to_string()],
                        space: 253,
                        address: 16,
                        element_type: LeafType::EventId,
                        board_value: "b".to_string(),
                        layout_value: "l".to_string(),
                    }],
                    not_comparable: 2,
                }),
            ),
            board("b", BoardOutcome::Skipped("s".to_string())),
            board("c", BoardOutcome::NotRead("n".to_string())),
        ]);

        for (outcome, expected) in [
            (
                complete,
                json!({ "kind": "complete", "boards": [
                    { "nodeKey": "a", "status": "compared", "notComparableCount": 2,
                      "differences": [{
                          "path": ["Config", "Event"], "space": 253, "offset": "0x00000010",
                          "elementType": "eventId", "boardValue": "b", "layoutValue": "l",
                      }] },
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

    #[test]
    fn reading_progress_has_the_contract_json_shape() {
        let node_key = || "a".to_string();
        for (progress, expected) in [
            (
                ReadProgress::Started { node_keys: vec![node_key()] },
                json!({ "runId": "run-1", "stage": "reading", "kind": "started", "nodeKeys": ["a"] }),
            ),
            (
                ReadProgress::Advanced { node_key: node_key(), done: 3, total: 4 },
                json!({ "runId": "run-1", "stage": "reading", "kind": "advanced",
                        "nodeKey": "a", "done": 3, "total": 4 }),
            ),
            (
                ReadProgress::Finished { node_key: node_key(), succeeded: false },
                json!({ "runId": "run-1", "stage": "reading", "kind": "finished",
                        "nodeKey": "a", "succeeded": false }),
            ),
        ] {
            assert_eq!(to_value(BoardWriteProgress::reading("run-1", progress)).unwrap(), expected);
        }
    }
}
