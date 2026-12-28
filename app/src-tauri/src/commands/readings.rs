//! IPC command for the published readings (Spec 025).

use crate::readings::ReadingsSnapshot;
use crate::state::AppState;

/// The latest `readings-changed` snapshot, for a screen that mounts after it.
/// Empty, with the current sequence, when not connected.
#[tauri::command]
pub async fn get_readings(
    state: tauri::State<'_, AppState>,
) -> Result<ReadingsSnapshot, String> {
    Ok(state.readings.current())
}
