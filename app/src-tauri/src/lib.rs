//! Tauri LCC Configuration Tool
//! 
//! Backend implementation for the LCC visual configuration tool.

mod commands;
mod cdi;
mod connection_session;
mod menu;
mod state;
pub mod layout_access;
pub mod config_read;
pub mod config_read_guard;
pub mod reread;
mod board_write;
mod events;
mod live_values;
mod readings;
mod traffic;
pub mod layout;
pub mod node_tree;
pub mod node_proxy;
pub mod node_registry;
pub mod profile;
pub mod diagnostics;
pub mod placeholder;
pub mod node_key;
pub mod signaling;
pub mod panel;

use menu::MenuHandles;

use lcc_rs::{LccConnection, NodeID, GridConnectAsyncTransport, SlcanSerialTransport, SerialFlowControl, FrameEncoding};
use state::AppState;
use commands::{ConnectionConfig, AdapterType, FlowControl};
use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};

// Our Node ID (6 bytes)
const OUR_NODE_ID: [u8; 6] = [0x05, 0x01, 0x01, 0x01, 0xA2, 0xFF];

#[derive(Debug, Serialize, Deserialize)]
struct ConnectionInfo {
    connected: bool,
    config: Option<ConnectionConfig>,
}

/// Retry a fallible async port-open operation up to 3 times, with a 300 ms
/// delay between attempts, but only when the OS error looks like
/// "access denied" (port still claimed by a previous connection).
async fn open_with_retry<T, E, Fut, F>(mut f: F, label: &str) -> Result<T, String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, E>>,
    E: std::fmt::Display,
{
    let mut last_err = String::new();
    for attempt in 0..3u8 {
        match f().await {
            Ok(v) => return Ok(v),
            Err(e) => {
                last_err = format!("Failed to open {}: {}", label, e);
                let msg = e.to_string().to_lowercase();
                if attempt < 2 && (msg.contains("access") || msg.contains("denied")) {
                    tokio::time::sleep(tokio::time::Duration::from_millis(300)).await;
                } else {
                    break;
                }
            }
        }
    }
    Err(last_err)
}

/// Connect to an LCC network
#[tauri::command]
async fn connect_lcc(
    config: ConnectionConfig,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<ConnectionInfo, String> {
    // Disconnect existing connection if any
    state.disconnect().await;

    let node_id = NodeID::new(OUR_NODE_ID);

    let connection = match &config.adapter_type {
        AdapterType::Tcp => {
            let host = config.host.as_deref().unwrap_or("localhost");
            let port = config.port.unwrap_or(12021);
            LccConnection::connect_with_dispatcher(host, port, node_id)
                .await
                .map_err(|e| format!("Failed to connect via TCP: {}", e))?
        }

        AdapterType::GridConnectSerial => {
            let serial_port = config
                .serial_port
                .as_deref()
                .ok_or_else(|| "serial_port is required for GridConnect".to_string())?;
            let baud_rate = config.baud_rate.unwrap_or(57600);
            let flow = match &config.flow_control {
                FlowControl::None => SerialFlowControl::None,
                FlowControl::RtsCts => SerialFlowControl::Hardware,
                FlowControl::XonXoff => SerialFlowControl::Software,
            };
            let transport = open_with_retry(
                || GridConnectAsyncTransport::open(serial_port, baud_rate, flow, FrameEncoding::Standard),
                "GridConnect serial port",
            )
            .await?;
            LccConnection::connect_with_dispatcher_and_transport(
                Box::new(transport),
                node_id,
            )
            .await
            .map_err(|e| format!("Failed to connect via GridConnect serial: {}", e))?
        }
        AdapterType::MergGridConnectSerial => {
            let serial_port = config
                .serial_port
                .as_deref()
                .ok_or_else(|| "serial_port is required for MERG GridConnect".to_string())?;
            let baud_rate = config.baud_rate.unwrap_or(57600);
            let flow = match &config.flow_control {
                FlowControl::None => SerialFlowControl::None,
                FlowControl::RtsCts => SerialFlowControl::Hardware,
                FlowControl::XonXoff => SerialFlowControl::Software,
            };
            let transport = open_with_retry(
                || GridConnectAsyncTransport::open(serial_port, baud_rate, flow, FrameEncoding::MergCanRs),
                "MERG GridConnect serial port",
            )
            .await?;
            LccConnection::connect_with_dispatcher_and_transport(
                Box::new(transport),
                node_id,
            )
            .await
            .map_err(|e| format!("Failed to connect via MERG GridConnect serial: {}", e))?
        }
        AdapterType::SlcanSerial => {
            let serial_port = config
                .serial_port
                .as_deref()
                .ok_or_else(|| "serial_port is required for SLCAN".to_string())?;
            let baud_rate = config.baud_rate.unwrap_or(115200);
            let transport = open_with_retry(
                || SlcanSerialTransport::open(serial_port, baud_rate),
                "SLCAN serial port",
            )
            .await?;
            LccConnection::connect_with_dispatcher_and_transport(
                Box::new(transport),
                node_id,
            )
            .await
            .map_err(|e| format!("Failed to connect via SLCAN serial: {}", e))?
        }
    };

    state.set_connection_with_dispatcher(connection, config.clone(), app).await;

    // Log connection event.
    let adapter_label = match &config.adapter_type {
        AdapterType::Tcp => {
            let host = config.host.as_deref().unwrap_or("localhost");
            let port = config.port.unwrap_or(12021);
            format!("{}:{}", host, port)
        }
        AdapterType::GridConnectSerial | AdapterType::MergGridConnectSerial | AdapterType::SlcanSerial => {
            config.serial_port.clone().unwrap_or_default()
        }
    };
    bwlog!(state.inner(), "Connected: adapter={:?} label={}", config.adapter_type, adapter_label);
    {
        let mut stats = state.diag_stats.write().await;
        stats.connected_at = Some(chrono::Utc::now());
        stats.adapter_type = Some(format!("{:?}", config.adapter_type));
        stats.connection_label = Some(adapter_label);
        stats.baud_rate = config.baud_rate;
        stats.flow_control = Some(format!("{:?}", config.flow_control));
        stats.frame_encoding = Some(match &config.adapter_type {
            AdapterType::Tcp => "Tcp",
            AdapterType::GridConnectSerial => "GridConnect",
            AdapterType::MergGridConnectSerial => "MergGridConnect",
            AdapterType::SlcanSerial => "SLCAN",
        }.to_string());
        stats.discovery.probes.push(crate::diagnostics::ProbeRecord {
            triggered_by: "connect".to_string(),
            sent_at: chrono::Utc::now(),
            nodes_responded_count: 0,
        });
    }

    // Phase 1: For TCP connections, fire a second probe at T+2 s to pick up nodes
    // that were not yet visible when the initial probe fired (common behind JMRI hubs).
    if config.adapter_type == AdapterType::Tcp {
        let state_clone = state.inner().clone();
        tokio::spawn(async move {
            tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
            let conn_opt = state_clone.connection_arc().await;
            if let Some(conn_arc) = conn_opt {
                let node_count = state_clone.node_registry.len().await;
                bwlog!(state_clone, "TCP second probe fired at T+2s ({} nodes visible before probe)", node_count);
                {
                    let mut stats = state_clone.diag_stats.write().await;
                    stats.discovery.probes.push(crate::diagnostics::ProbeRecord {
                        triggered_by: "tcp-second-probe".to_string(),
                        sent_at: chrono::Utc::now(),
                        nodes_responded_count: node_count,
                    });
                }
                let mut conn = conn_arc.lock().await;
                let _ = conn.probe_nodes().await;
            }
        });
    }

    Ok(ConnectionInfo {
        connected: true,
        config: Some(config),
    })
}

/// Produce an S1 Automatic Block Signals preview.  This command is intentionally
/// read-only: it does not allocate, stage, write, or claim anything.
#[tauri::command]
async fn preview_block_signals(
    state: tauri::State<'_, AppState>,
    request: bowties_core::signaling::BlockSignalsRequest,
) -> Result<bowties_core::signaling::BlockSignalsPreview, String> {
    signaling::preview(state.inner(), request).await
}

/// Compose the Automatic Block Signals configuration edits for a Line and its
/// wiring. Read-only: the frontend stages the returned edits.
#[tauri::command]
async fn compose_block_signals(
    state: tauri::State<'_, AppState>,
    request: signaling::compose::ComposeBlockSignalsRequest,
) -> Result<signaling::compose::ComposeBlockSignalsResponse, String> {
    signaling::compose::compose(state.inner(), request).await
}

/// Pin-level wiring facts of the Signal LCC boards for the Panel wizard.
/// Read-only: owners come from the effective layout.
#[tauri::command]
async fn panel_wiring_facts(
    state: tauri::State<'_, AppState>,
    request: panel::PanelWiringFactsRequest,
) -> Result<panel::PanelWiringFactsResponse, String> {
    panel::wiring_facts(state.inner(), request).await
}

/// Compose the Direct Lamp Control edits for a panel's lamps. Read-only: the
/// frontend stages the returned edits.
#[tauri::command]
async fn compose_panel(
    state: tauri::State<'_, AppState>,
    request: panel::ComposePanelRequest,
) -> Result<panel::ComposePanelResponse, String> {
    panel::compose(state.inner(), request).await
}

/// Disconnect from the LCC network
#[tauri::command]
async fn disconnect_lcc(
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    state.disconnect().await;
    Ok(())
}

/// Update native menu item enabled states.
///
/// Called from the frontend whenever connection state, busy state, or node
/// selection changes — there is no "menu will open" event in Tauri v2, so
/// we push state eagerly at each well-defined change point.
#[tauri::command]
async fn update_menu_state(
    connected: bool,
    is_busy: bool,
    can_view_cdi: bool,
    can_redownload_cdi: bool,
    can_open_layout: bool,
    can_close_layout: bool,
    can_save_layout: bool,
    can_save_layout_as: bool,
    can_sync_to_bus: bool,
    can_add_placeholder_board: bool,
    can_delete_placeholder_board: bool,
    can_write_layout_to_boards: bool,
    handles: tauri::State<'_, MenuHandles>,
) -> Result<(), String> {
    handles.disconnect     .set_enabled(connected)                      .map_err(|e| e.to_string())?;
    handles.refresh_nodes  .set_enabled(connected && !is_busy)          .map_err(|e| e.to_string())?;
    handles.traffic_monitor.set_enabled(connected)                      .map_err(|e| e.to_string())?;
    handles.diagnostics    .set_enabled(connected)                      .map_err(|e| e.to_string())?;
    handles.view_cdi       .set_enabled(can_view_cdi)                   .map_err(|e| e.to_string())?;
    handles.redownload_cdi .set_enabled(can_redownload_cdi)             .map_err(|e| e.to_string())?;
    handles.open_layout    .set_enabled(can_open_layout)                .map_err(|e| e.to_string())?;
    handles.close_layout   .set_enabled(can_close_layout)               .map_err(|e| e.to_string())?;
    handles.save_layout    .set_enabled(can_save_layout)                .map_err(|e| e.to_string())?;
    handles.save_layout_as .set_enabled(can_save_layout_as)             .map_err(|e| e.to_string())?;
    handles.sync_to_bus    .set_enabled(can_sync_to_bus)                .map_err(|e| e.to_string())?;
    handles.add_placeholder_board
        .set_enabled(can_add_placeholder_board)                          .map_err(|e| e.to_string())?;
    handles.delete_placeholder_board
        .set_enabled(can_delete_placeholder_board)                       .map_err(|e| e.to_string())?;
    if let Some(item) = &handles.write_layout_to_boards {
        item.set_enabled(can_write_layout_to_boards)                     .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Get current connection status
#[tauri::command]
async fn get_connection_status(
    state: tauri::State<'_, AppState>,
) -> Result<ConnectionInfo, String> {
    Ok(ConnectionInfo {
        connected: state.is_connected().await,
        config: state.active_connection_config().await,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .setup(|app| {
            // Load tuning configuration from app data directory and construct state.
            let tuning = if let Ok(data_dir) = app.path().app_data_dir() {
                crate::state::TuningConfig::load_from_dir(&data_dir)
            } else {
                crate::state::TuningConfig::default()
            };
            let mut state = AppState::new();
            state.tuning = tuning;
            state.layout_changes.set_emitter(std::sync::Arc::new(
                crate::layout_access::TauriLayoutChangeEmitter(app.handle().clone()),
            ));
            state.readings.set_emitter(std::sync::Arc::new(
                crate::readings::TauriReadingsEmitter(app.handle().clone()),
            ));
            app.manage(state);

            // Build and set the native menu
            let advanced = menu::is_advanced_mode(std::env::var_os("BOWTIES_ADVANCED").as_deref());
            let (app_menu, menu_handles) = menu::build_app_menu(app.handle(), advanced)?;
            app.set_menu(app_menu)?;
            app.manage(menu_handles);

            // Forward native menu clicks to the frontend as Tauri events
            app.handle().on_menu_event(|app_h, event| {
                match event.id().as_ref() {
                    "menu-disconnect"     => { let _ = app_h.emit("menu-disconnect", ()); }
                    "menu-refresh"        => { let _ = app_h.emit("menu-refresh", ()); }
                    "menu-traffic"        => { let _ = app_h.emit("menu-traffic", ()); }
                    "menu-view-cdi"       => { let _ = app_h.emit("menu-view-cdi", ()); }
                    "menu-redownload-cdi" => { let _ = app_h.emit("menu-redownload-cdi", ()); }
                    "menu-open-layout"    => { let _ = app_h.emit("menu-open-layout", ()); }
                    "menu-close-layout"   => { let _ = app_h.emit("menu-close-layout", ()); }
                    "menu-save-layout"    => { let _ = app_h.emit("menu-save-layout", ()); }
                    "menu-save-layout-as" => { let _ = app_h.emit("menu-save-layout-as", ()); }
                    "menu-sync-to-bus"    => { let _ = app_h.emit("menu-sync-to-bus", ()); }
                    "menu-add-placeholder-board" => { let _ = app_h.emit("menu-add-placeholder-board", ()); }
                    "menu-delete-placeholder-board" => { let _ = app_h.emit("menu-delete-placeholder-board", ()); }
                    "menu-exit"           => { let _ = app_h.emit("menu-exit", ()); }
                    "menu-diagnostics"    => { let _ = app_h.emit("menu-diagnostics", ()); }
                    "menu-write-layout-to-boards" => { let _ = app_h.emit("menu-write-layout-to-boards", ()); }
                    "menu-about"          => { let _ = app_h.emit("menu-about", ()); }
                    _ => {}
                }
            });

            // Set window icon and show the window after state restoration
            if let Some(window) = app.get_webview_window("main") {
                // Load the icon from the bundled PNG
                let icon_bytes = include_bytes!("../icons/icon.png");
                if let Ok(icon) = tauri::image::Image::from_bytes(icon_bytes) {
                    let _ = window.set_icon(icon);
                }
                window.show().unwrap();

                // Window close is coordinated by the frontend: the
                // onCloseRequested JS listener shows an unsaved-changes
                // dialog when needed, then calls disconnect_lcc and
                // appWindow.close().  No backend close interception needed.
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            connect_lcc,
            disconnect_lcc,
            get_connection_status,
            commands::discover_nodes,
            commands::probe_nodes,
            commands::register_node,
            commands::query_snip_single,
            commands::query_snip_batch,
            commands::query_pip_single,
            commands::query_pip_batch,
            commands::verify_node_status,
            commands::refresh_all_nodes,
            commands::get_cdi_xml,
            commands::download_cdi,
            commands::get_discovered_nodes,
            commands::get_cdi_structure,
            commands::get_column_items,
            commands::get_element_details,
            commands::expand_replicated_group,
            commands::read_all_config_values,  // T055: Register read_all_config_values command
            commands::cancel_config_reading,
            commands::compare_layout_to_boards,  // Spec 023
            commands::write_layout_to_boards,    // Spec 023
            commands::reread_node_config,  // Spec 022: re-read a saved node
            commands::get_layout_mismatches,  // Spec 022: managed-field mismatches
            commands::get_managed_fields,  // Spec 022: node overview managed fields
            commands::cancel_cdi_download,
            commands::get_card_elements,
            commands::get_bowties,  // T011: Feature 006 bowtie catalog
            commands::set_bowtie_metadata,  // Spec 010: offline bowtie name/tags edit
            commands::build_bowtie_catalog_command,  // Feature 009: rebuild with layout merge
            commands::load_layout,  // Feature 009: layout file persistence
            commands::save_layout,  // Feature 009: layout file persistence
            commands::get_recent_layout,  // Feature 009: recent layout tracking
            commands::set_recent_layout,  // Feature 009: recent layout tracking
            commands::clear_recent_layout,  // Feature 009: recent layout tracking
            commands::capture_layout_snapshot,  // Spec 010: offline layout capture scaffolding
            commands::save_layout_directory,  // Spec 010: directory persistence scaffolding
            commands::switch_to_layout_copy,  // Save As: continue in a copy of the layout folder
            commands::open_layout_directory,  // Spec 010: offline open scaffolding
            commands::close_layout,  // Spec 010: layout context lifecycle scaffolding
            commands::create_new_layout_capture,  // Spec 010: new capture lifecycle scaffolding
            commands::save_layout_with_bus_writes,  // Spec 013: three-phase save with bus writes
            commands::build_offline_node_tree,  // Spec 010: CDI-structured offline tree
            commands::record_pending_changes,  // Spec 010: pending change scaffolding
            commands::revert_pending_change,  // Spec 010: pending change scaffolding
            commands::list_pending_changes,  // Spec 010: pending change scaffolding
            commands::get_connector_profile,
            commands::preview_connector_compatibility,
            commands::list_bundled_profiles_command,    // Spec 014 / S8: placeholder picker
            commands::add_placeholder_board,            // Spec 014 / S8.10: factory-backed placeholder synthesis
            commands::compute_layout_match_status,  // Spec 010: sync match scaffolding
            commands::build_sync_session,  // Spec 010: sync session scaffolding
            commands::set_sync_mode,  // Spec 010: sync mode scaffolding
            commands::apply_sync_changes,  // Spec 010: sync apply scaffolding
            cdi::bundle::export_cdi_bundle,  // Spec 010: CDI portability scaffolding
            cdi::bundle::import_cdi_bundle,  // Spec 010: CDI portability scaffolding
            commands::get_node_tree,  // Spec 007: unified node tree
            commands::trigger_action,         // Action element: fire-once write
            commands::list_serial_ports,
            commands::get_layout_connections,   // Spec 013 / S4: per-layout connection registry
            commands::save_layout_connections,  // Spec 013 / S4: per-layout connection registry
            commands::get_known_layouts,        // Spec 013 / S5: known-layout registry
            commands::add_known_layout,         // Spec 013 / S5: known-layout registry
            commands::remove_known_layout,      // Spec 013 / S5: known-layout registry
            commands::list_channels,               // Spec 015 / S1: information channel inventory (writes ride LayoutEditDelta via save_layout_directory)
            commands::list_behavior_templates,     // Spec 018 / S1: hardcoded behavior template registry
            preview_block_signals,
            compose_block_signals,
            commands::compose_facility_removal,
            panel_wiring_facts,
            compose_panel,
            commands::get_facility_edit_seed,      // Spec 022 S8: saved facility -> editor seed
            commands::list_facilities,             // Spec 018 / S1: facility inventory (read-only; CRUD via delta save)
            commands::sync_layout_drafts,          // Spec 018 / S6 bugfix: mirror frontend drafts into LayoutState
            commands::clear_layout_drafts,         // Spec 018 / S6 bugfix: drop LayoutState drafts on Discard / after Save
            commands::discard_captured_changes,    // Spec 022 S4: drop unsaved re-read captures
            commands::readings::get_readings,  // Spec 025: block, lamp and signal readings
            diagnostics::get_diagnostic_report,
            update_menu_state,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
