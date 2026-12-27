//! Offline layout capture/open commands.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tauri::{Emitter, Manager};

use crate::layout::node_snapshot::{
    CaptureStatus, NodeSnapshot,
};
use crate::commands::cdi::ProfileInputs;
use crate::layout::pending_changes::PendingChange;
use crate::layout::types::LayoutFile;
use crate::state::{ActiveLayoutContext, ActiveLayoutMode, AppState};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureSummary {
    pub captured_at: String,
    pub node_count: usize,
    pub complete_count: usize,
    pub partial_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveLayoutResult {
    pub manifest_path: String,
    pub node_files_written: usize,
    pub cdi_files_copied: usize,
    pub warnings: Vec<String>,
    /// The persisted layout file data (ADR-0002: backend returns authoritative copy).
    pub layout: LayoutFile,
    /// Canonical (uppercase, no-dots) node IDs of every snapshot written to the
    /// companion `nodes/` directory after this save. Frontend uses this to
    /// distinguish saved nodes from unsaved discovered nodes (S8).
    pub persisted_node_ids: Vec<String>,
    /// Node snapshots written to disk. Frontend caches these so the disconnect
    /// transition can rehydrate the offline view without re-opening the layout.
    pub node_snapshots: Vec<NodeSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenLayoutResult {
    pub layout_id: String,
    pub captured_at: String,
    pub layout: LayoutFile,
    pub offline_mode: bool,
    pub node_count: usize,
    pub partial_nodes: Vec<String>,
    pub pending_change_count: usize,
    pub node_snapshots: Vec<NodeSnapshot>,
    /// True when the layout journal (ADR-0006) rolled back an
    /// interrupted prior save before this open. The frontend surfaces
    /// a one-line notice when set.
    pub recovery_occurred: bool,
    /// Human-readable warnings from load-time schema normalization
    /// (e.g. facility slot bindings referencing channels absent from
    /// `channels.yaml`). The frontend surfaces these as a toast on
    /// open; the cleaned documents reach disk on the next save.
    pub load_warnings: Vec<String>,
    pub panel_migration: Option<bowties_core::layout::panel_migration::PanelMigration>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseLayoutResult {
    pub closed: bool,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseLayoutDecision {
    Save,
    Discard,
    Cancel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewLayoutResult {
    pub layout_id: String,
    pub created_at: String,
}

/// Result of the three-phase `save_layout_with_bus_writes` command.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveWithBusWriteResult {
    /// Layout was successfully saved to disk in phase 1.
    pub layout_saved: bool,
    /// What the Save did with Pending Changes. `waiting` counts every row still
    /// waiting, whether this Save recorded it or an earlier one did.
    pub write_counts: bowties_core::sync::writer::SaveWriteCounts,
    /// Persistence or Update Complete failures from the bus-write phase. The
    /// per-row results (status and reason) are on the Pending Change rows.
    pub write_errors: Vec<String>,
    /// Phase 3 reconcile save completed (only true when ≥1 row was written or cleared).
    pub reconciled: bool,
    /// Catalog was rebuilt by the backend after save.
    pub catalog_rebuilt: bool,
    /// Partial-capture node IDs from the initial layout save (same semantics as SaveLayoutResult.warnings).
    pub warnings: Vec<String>,
    /// The persisted layout file data (ADR-0002: backend returns authoritative copy).
    pub layout: LayoutFile,
    /// Canonical node IDs persisted on disk after this save (S8).
    pub persisted_node_ids: Vec<String>,
    /// Node snapshots written to disk. Frontend caches these so the disconnect
    /// transition can rehydrate the offline view without re-opening the layout.
    pub node_snapshots: Vec<NodeSnapshot>,
    /// Nodes whose config trees the bus writes changed. The frontend reloads
    /// their trees before it clears the drafts.
    pub written_node_ids: Vec<String>,
}


use bowties_core::layout::capture::ProxySnapshotData;
use bowties_core::layout::state::LayoutState;

/// Fetch pre-computed data from a `NodeProxyHandle` and build the
/// `ProxySnapshotData` struct needed by the pure bowties-core snapshot builder.
///
/// When `layout_state` is provided and the proxy has no in-memory CDI data,
/// the CDI XML length is filled in from `LayoutState` (saved or captured
/// layer). This is the fix for the regression where a freshly-spawned
/// proxy after reconnect produced a snapshot with `fingerprint == "missing"`
/// even though the bytes were on disk or had just been downloaded
/// (see ADR-0015).
async fn proxy_snapshot_data(
    handle: &crate::node_proxy::NodeProxyHandle,
    layout_state: Option<&LayoutState>,
) -> Result<ProxySnapshotData, String> {
    let discovered = handle.get_snapshot().await?;
    // Config tree: prefer LayoutState (captured-over-saved) when available.
    let tree = if let Some(ls) = layout_state {
        if let Ok(key) = crate::node_key::NodeKey::parse(&handle.node_key()) {
            ls.config_tree(&key).cloned()
        } else {
            handle.get_config_tree().await?
        }
    } else {
        handle.get_config_tree().await?
    };

    let (is_synthesized, synthesized_node_key, profile_stem) = match handle {
        crate::node_proxy::NodeProxyHandle::Synthesized(synth) => {
            (true, Some(synth.node_key.clone()), Some(synth.profile_stem.clone()))
        }
        _ => (false, None, None),
    };

    let mut cdi_xml_len = discovered.cdi.as_ref().map(|c| c.xml_content.len());
    if cdi_xml_len.is_none() {
        if let Some(ls) = layout_state {
            if let Ok(key) = crate::node_key::NodeKey::parse(&handle.node_key()) {
                cdi_xml_len = ls.cdi_xml(&key).map(|s| s.len());
            }
        }
    }

    Ok(ProxySnapshotData {
        is_synthesized,
        synthesized_node_key,
        profile_stem,
        node_id: if is_synthesized { None } else { Some(discovered.node_id) },
        snip_data: discovered.snip_data,
        cdi_xml_len,
        pip_status: discovered.pip_status,
        pip_cdi_flag: discovered.pip_flags.as_ref().is_some_and(|f| f.cdi),
        config_tree: tree,
    })
}

/// Thin wrapper: fetch proxy data, call bowties-core snapshot builder,
/// relay log messages via `bwlog!`.
async fn build_node_snapshot(
    handle: &crate::node_proxy::NodeProxyHandle,
    captured_at: &str,
    producer_events: Vec<String>,
    state: &AppState,
    layout_state: Option<&LayoutState>,
) -> Result<NodeSnapshot, String> {
    let data = proxy_snapshot_data(handle, layout_state).await?;
    let (snapshot, log_messages) =
        bowties_core::layout::capture::build_node_snapshot(&data, captured_at, producer_events)?;
    for msg in &log_messages {
        crate::bwlog!(state, "{}", msg);
    }
    Ok(snapshot)
}

/// The tree a saved snapshot of a board describes. The profile is applied
/// before the values, so the fields it excludes from the layout get none, not
/// even a CDI default or a value an older version saved.
fn saved_tree(
    node_id: &str,
    cdi: &lcc_rs::cdi::Cdi,
    snapshot: &NodeSnapshot,
    profile_inputs: Option<&ProfileInputs>,
) -> (crate::node_tree::NodeConfigTree, Option<crate::profile::AnnotationReport>) {
    let mut tree = crate::node_tree::build_node_config_tree(node_id, cdi);
    let report = profile_inputs.map(|(profile, selections, shared_daughterboards)| {
        crate::commands::cdi::apply_profile_metadata_to_tree(
            &mut tree,
            node_id,
            profile,
            shared_daughterboards.as_ref(),
            cdi,
            selections,
        )
    });
    // CDI defaults are the only values here so far.
    let _ = bowties_core::layout::layout_values::split_live_values(&mut tree);
    crate::node_tree::merge_snapshot_path_values(&mut tree, &snapshot.config);
    (tree, report)
}

/// Leave the fields each board's tree excludes from the layout out of its
/// snapshot. Without a profile-annotated tree a snapshot stays as it is.
fn without_excluded_values<'a>(
    snapshots: &mut [NodeSnapshot],
    tree_of: impl Fn(&crate::node_key::NodeKey) -> Option<&'a crate::node_tree::NodeConfigTree>,
) {
    for snapshot in snapshots {
        let tree = crate::node_key::NodeKey::parse(&snapshot.node_key)
            .ok()
            .and_then(|key| tree_of(&key))
            .filter(|tree| tree.profile_applied);
        if let Some(tree) = tree {
            *snapshot = bowties_core::layout::layout_values::layout_snapshot(snapshot, tree);
        }
    }
}

/// Save writes no values for excluded fields, including in snapshots copied
/// from the previous save. `layout_state` is the layout being saved.
fn leave_excluded_values_unsaved(
    snapshots: &mut [NodeSnapshot],
    layout_state: Option<&LayoutState>,
) {
    if let Some(layout_state) = layout_state {
        without_excluded_values(snapshots, |key| layout_state.config_tree(key));
    }
}

#[tauri::command]
pub async fn capture_layout_snapshot(
    include_producer_events: bool,
    state: tauri::State<'_, AppState>,
) -> Result<CaptureSummary, String> {
    let _ = include_producer_events;

    let captured_at = chrono::Utc::now().to_rfc3339();
    let handles = state.node_registry.get_all_handles().await;

    let mut producer_events_by_node: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Some(catalog) = state.bowties_catalog.read().await.clone() {
        for bowtie in catalog.bowties {
            for producer in bowtie.producers {
                let key = producer.node_key.to_string();
                producer_events_by_node
                    .entry(key)
                    .or_default()
                    .push(bowtie.event_id_hex.clone());
            }
        }
    }

    let mut node_count = 0usize;
    let mut complete_count = 0usize;
    let mut partial_count = 0usize;

    let layout_state_snapshot = state.layout_state.read().await.clone();
    for handle in handles {
        let node_key = handle.node_key();
        let producer_events = producer_events_by_node
            .get(&node_key)
            .cloned()
            .unwrap_or_default();
        let snap = build_node_snapshot(
            &handle,
            &captured_at,
            producer_events,
            state.inner(),
            layout_state_snapshot.as_ref(),
        )
        .await?;
        node_count += 1;
        if snap.capture_status == CaptureStatus::Complete {
            complete_count += 1;
        } else {
            partial_count += 1;
        }
    }

    Ok(CaptureSummary {
        captured_at,
        node_count,
        complete_count,
        partial_count,
    })
}

/// The `captured_at` a saved node snapshot carries: when the node's values were
/// last read this session, else what the previous snapshot recorded, else the
/// save time (a node with no read time and no history has only just been seen).
fn resolve_node_captured_at(
    read_at: Option<&str>,
    previous: Option<&str>,
    save_time: &str,
) -> String {
    read_at.or(previous).unwrap_or(save_time).to_string()
}

#[tauri::command]
pub async fn save_layout_directory(
    path: String,
    overwrite: bool,
    deltas: Vec<crate::layout::types::LayoutEditDelta>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<SaveLayoutResult, String> {
    let target = std::path::Path::new(&path);
    if target.is_file() {
        return Err(format!(
            "Save target must be a layout directory path, not a file: {}",
            target.display()
        ));
    }
    if target.exists() && !overwrite {
        return Err(format!("Target layout directory already exists: {}", target.display()));
    }

    let captured_at = chrono::Utc::now().to_rfc3339();

    // Read existing layout data once (needed for layout_id, bowties, pending_changes,
    // and as fallback snapshot source when re-saving offline).
    let previous = if target.exists() {
        crate::layout::read_capture(target).ok()
    } else {
        None
    };

    // Resolve snapshots: live node registry takes priority (fresh data from bus),
    // otherwise fall back to existing companion dir snapshots (re-save while offline).
    //
    // S8: the layout is the durable source of truth for which nodes belong to it.
    // The permitted set is the union of (a) node IDs already saved in this layout
    // and (b) node IDs explicitly promoted via an `AddNode` delta in this save.
    // Discovered nodes that are not in either set are excluded — they remain
    // in-memory drafts on the frontend and do not pollute layout A when the user
    // accidentally connects to bus B.
    let previous_node_ids: std::collections::BTreeSet<String> = previous
        .as_ref()
        .map(|p| {
            p.node_snapshots
                .iter()
                .map(|s| s.node_key.clone())
                .collect()
        })
        .unwrap_or_default();
    // S8.11: `AddNode { node_key }` is the single delta variant for both
    // real nodes and placeholders.  All promoted node keys are unified.
    let added_node_keys: std::collections::BTreeSet<String> = deltas
        .iter()
        .filter_map(|d| d.as_add_node().map(|s| s.to_string()))
        .collect();
    // Symmetric to AddNode: a RemoveNode delta drops a previously-persisted
    // node from the permitted-write set. The companion nodes/ prune step
    // in `write_layout_capture` will then delete its `<key>.yaml` file.
    let removed_node_keys: std::collections::BTreeSet<String> = deltas
        .iter()
        .filter_map(|d| d.as_remove_node().map(|s| s.to_string()))
        .collect();
    let permitted_node_keys: std::collections::BTreeSet<String> = previous_node_ids
        .union(&added_node_keys)
        .filter(|k| !removed_node_keys.contains(*k))
        .cloned()
        .collect();

    let handles = state.node_registry.get_all_handles().await;
    let layout_state_snapshot = state.layout_state.read().await.clone();
    let mut snapshots = if !handles.is_empty() {
        let mut producer_events_by_node: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if let Some(catalog) = state.bowties_catalog.read().await.clone() {
            for bowtie in &catalog.bowties {
                for producer in &bowtie.producers {
                    let key = producer.node_key.to_string();
                    producer_events_by_node
                        .entry(key)
                        .or_default()
                        .push(bowtie.event_id_hex.clone());
                }
            }
        }

        let mut out = Vec::new();
        let mut covered: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        // Build a lookup from previous snapshots for fallback comparison.
        let previous_snap_by_key: std::collections::BTreeMap<String, &NodeSnapshot> = previous
            .as_ref()
            .map(|p| p.node_snapshots.iter().map(|s| (s.node_key.clone(), s)).collect())
            .unwrap_or_default();
        for handle in &handles {
            let node_key = handle.node_key();
            // S8 / ADR-0011 (2026-05-31 extension): the layout is the single
            // source of truth for which nodes belong to it. Every handle must
            // be either already saved in this layout or explicitly promoted
            // via an `AddNode` delta — including the brand-new-layout case.
            // The previous "no persisted layout ⇒ save every handle"
            // exception leaked stale registry entries (notably placeholders
            // surviving close_layout) into freshly-created layouts.
            if !permitted_node_keys.contains(&node_key) {
                continue;
            }
            let producer_events = producer_events_by_node
                .get(&node_key)
                .cloned()
                .unwrap_or_default();
            let node_captured_at = resolve_node_captured_at(
                crate::node_key::NodeKey::parse(&node_key)
                    .ok()
                    .and_then(|k| layout_state_snapshot.as_ref()?.captured_node(&k)?.captured_at.as_deref()),
                previous_snap_by_key.get(&node_key).map(|p| p.captured_at.as_str()),
                &captured_at,
            );
            let fresh = build_node_snapshot(
                handle,
                &node_captured_at,
                producer_events,
                state.inner(),
                layout_state_snapshot.as_ref(),
            )
            .await?;

            // Never persist a partial snapshot when a more-complete previous
            // snapshot exists. This prevents data loss when a previously-saved
            // node is on the bus but hasn't had its config re-read this session.
            if fresh.capture_status == CaptureStatus::Partial {
                if let Some(prev) = previous_snap_by_key.get(&node_key) {
                    if prev.capture_status == CaptureStatus::Complete {
                        crate::bwlog!(
                            state.inner(),
                            "[layout save] keeping previous Complete snapshot for {} (fresh is Partial)",
                            node_key,
                        );
                        out.push((*prev).clone());
                        covered.insert(node_key);
                        continue;
                    }
                }
            }

            out.push(fresh);
            covered.insert(node_key);
        }
        // S8: preserve previously-saved snapshots for permitted nodes that are
        // not currently on the bus (saved + off-bus case). Without this, a
        // re-save while one of the layout's nodes is offline would silently
        // drop that node from the layout.
        if let Some(ref prev) = previous {
            for snap in &prev.node_snapshots {
                let key = snap.node_key.clone();
                if permitted_node_keys.contains(&key) && !covered.contains(&key) {
                    out.push(snap.clone());
                }
            }
        }
        out
    } else if let Some(ref prev) = previous {
        prev.node_snapshots.clone()
    } else {
        Vec::new()
    };

    // After the proxy walk, any snapshot still carrying `fingerprint == "missing"`
    // means neither the proxy nor `LayoutState` has CDI bytes for this node —
    // the user has nothing meaningful to persist for it yet. Log and drop so
    // the save stays "no data ⇒ no snapshot" without silently destroying
    // previously-saved data (`LayoutState` fallback in `proxy_snapshot_data`
    // already covers the saved + captured cases; see ADR-0015).
    let dropped_for_missing: Vec<String> = snapshots
        .iter()
        .filter(|s| s.cdi_ref.fingerprint == "missing")
        .map(|s| s.node_key.clone())
        .collect();
    if !dropped_for_missing.is_empty() {
        crate::bwlog!(
            state.inner(),
            "[layout save] {} snapshot(s) had no CDI data in proxy or LayoutState; not persisted: {:?}",
            dropped_for_missing.len(),
            dropped_for_missing,
        );
    }

    // Filter out nodes that do not support CDI — they cannot be usefully saved
    // and cause "(Not captured)" banners on re-open. The "missing" branch is
    // still filtered as a safety net for the truly-no-data case above.
    snapshots.retain(|s| {
        s.cdi_ref.fingerprint != "not_supported" && s.cdi_ref.fingerprint != "missing"
    });

    leave_excluded_values_unsaved(&mut snapshots, layout_state_snapshot.as_ref());

    let partial_nodes: Vec<String> = snapshots
        .iter()
        .filter(|s| s.capture_status == CaptureStatus::Partial)
        .map(|s| s.node_key.clone())
        .collect();

    let mut manifest_captured_at = snapshots
        .first()
        .map(|s| s.captured_at.clone())
        .unwrap_or_else(|| captured_at.clone());
    // Layout ID defaults to the folder name.
    let mut layout_id = target
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("layout")
        .to_string();

    // ADR-0002: read disk-authoritative layout, apply frontend deltas.
    let mut bowties = previous.as_ref().map(|p| p.bowties.clone()).unwrap_or_default();
    let mut facilities = previous.as_ref().map(|p| p.facilities.clone()).unwrap_or_default();
    let mut channels_doc = previous
        .as_ref()
        .map(|p| p.channels.clone())
        .unwrap_or_default();
    crate::layout::facilities::apply_facility_deltas(&mut facilities, &deltas)
        .map_err(|e| format!("Failed to apply facility deltas: {}", e))?;
    crate::layout::channels::apply_channel_deltas(&mut channels_doc, &deltas)
        .map_err(|e| format!("Failed to apply channel deltas: {}", e))?;
    crate::layout::types::apply_layout_deltas(&mut bowties, deltas);
    let mut pending_changes = Vec::<PendingChange>::new();

    if let Some(prev) = previous.as_ref() {
        layout_id = prev.manifest.layout_id.clone();
        manifest_captured_at = prev.manifest.captured_at.clone();
        pending_changes = prev.pending_changes.clone();
    }

    // Single pre-save edit path: if saving the currently active offline layout,
    // persist the in-memory offline delta cache as the authoritative set.
    let active_context = state.active_layout.read().await.clone();
    if let Some(ctx) = active_context {
        if std::path::Path::new(&ctx.root_path) == target {
            pending_changes = state
                .layout_state
                .read()
                .await
                .as_ref()
                .map(|layout| layout.pending_changes_to_save())
                .unwrap_or(pending_changes);
        }
    }

    // Merge protocol-discovered role classifications from LayoutState.
    // These were recorded by the catalog rebuild sites via
    // LayoutState::record_discovered_roles(), not from a stale catalog cache.
    // or_insert_with ensures user-explicit classifications (from deltas or
    // saved baseline) are NOT overwritten by protocol discoveries.
    {
        let layout_guard = state.layout_state.read().await;
        if let Some(layout_state) = layout_guard.as_ref() {
            for (key, rc) in layout_state.discovered_roles() {
                bowties.role_classifications.entry(key.clone()).or_insert_with(|| rc.clone());
            }
        }
    }
    bowties.validate()?;

    let manifest = crate::layout::manifest::build_save_manifest(
        previous.as_ref().map(|p| &p.manifest),
        layout_id.clone(),
        manifest_captured_at.clone(),
        chrono::Utc::now().to_rfc3339(),
    );

    // Collect CDI files, skipping nodes that don't support CDI.
    //
    // S8.6: per snapshot, the CDI source path depends on provenance:
    //   * Bundled placeholder (`fingerprint == "bundled"`) — source from
    //     the bundled `profiles/` resource directory; never expected in
    //     `cdi_cache/`.
    //   * Live node — source from `cdi_cache/{cache_key}.cdi.xml`.
    //
    // Both paths flow through `CdiReference::from_snip` /
    // `CdiReference::from_profile_stem` at mint time, so the lookup here
    // reads `cache_key` directly without re-deriving from SNIP.
    let mut cdi_files: Vec<(String, std::path::PathBuf)> = Vec::new();
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {}", e))?;
    let bundled_search_dirs = crate::commands::cdi::bundled_cdi_search_dirs(&app);
    for snapshot in &snapshots {
        if snapshot.cdi_ref.fingerprint == "not_supported"
            || snapshot.cdi_ref.fingerprint == "missing"
        {
            continue;
        }
        let cdi_path = if snapshot.cdi_ref.is_bundled() {
            let file_name = format!("{}.cdi.xml", snapshot.cdi_ref.cache_key);
            bundled_search_dirs
                .iter()
                .map(|dir| dir.join(&file_name))
                .find(|candidate| candidate.exists())
                .ok_or_else(|| {
                    format!(
                        "Bundled CDI not found for placeholder {}: '{}' missing from every bundled-profiles directory",
                        snapshot.node_key, file_name
                    )
                })?
        } else {
            let path = crate::layout::io::cdi_cache_path(&snapshot, &app_data_dir);
            if !path.exists() {
                return Err(format!(
                    "CDI file not found in cache for node {}: expected at {} (cache key: {})",
                    snapshot.node_key,
                    path.display(),
                    snapshot.cdi_ref.cache_key
                ));
            }
            path
        };
        cdi_files.push((snapshot.cdi_ref.cache_key.clone(), cdi_path));
    }

    let cdi_files_count = cdi_files.len();
    let write_data = crate::layout::LayoutDirectoryWriteData {
        manifest,
        node_snapshots: snapshots,
        bowties,
        pending_changes,
        cdi_files,
        channels: channels_doc,
        facilities,
    };

    crate::layout::save_capture(target, &write_data)?;

    let _ = crate::commands::bowties::set_recent_layout(path.clone(), app.clone()).await;

    // Spec 018 / S6 bugfix — refresh `LayoutState.saved` to match what we
    // just wrote to disk, and drop the drafts layer. Otherwise subsequent
    // reads through `effective_facilities()` / `effective_channels()`
    // would base their merge on a stale saved layer (the pre-save state
    // captured at open time) — see ADR-0015 §"Draft-layer sync".
    {
        let mut layout_guard = state.layout_write().await;
        if let Some(layout_state) = layout_guard.as_mut() {
            commit_saved_layout(layout_state, &write_data);
        }
    }

    let layout_node_keys: Vec<crate::node_key::NodeKey> = write_data
        .node_snapshots
        .iter()
        .filter_map(|s| crate::node_key::NodeKey::parse(&s.node_key).ok())
        .collect();
    let context = ActiveLayoutContext {
        layout_id,
        root_path: path.clone(),
        mode: ActiveLayoutMode::OfflineFile,
        captured_at: Some(manifest_captured_at),
        pending_change_count: write_data.pending_changes.len(),
        layout_node_keys,
    };
    *state.active_layout.write().await = Some(context);

    Ok(SaveLayoutResult {
        manifest_path: target.to_string_lossy().to_string(),
        node_files_written: write_data.node_snapshots.len(),
        cdi_files_copied: cdi_files_count,
        warnings: partial_nodes,
        layout: write_data.bowties.clone(),
        persisted_node_ids: write_data
            .node_snapshots
            .iter()
            .map(|s| s.node_key.clone())
            .collect(),
        node_snapshots: write_data.node_snapshots,
    })
}

/// Fold what Save just wrote into the in-memory layout: the saved documents
/// and rows become the written ones, drafts and discovered roles are dropped,
/// and the saved nodes advance. Captured re-read dispositions were applied to
/// the written rows, so they are cleared last, once the saved rows match.
fn commit_saved_layout(
    layout_state: &mut bowties_core::layout::state::LayoutState,
    write_data: &crate::layout::LayoutDirectoryWriteData,
) {
    *layout_state.facilities_mut() = write_data.facilities.clone();
    *layout_state.channels_mut() = write_data.channels.clone();
    *layout_state.bowties_mut() = write_data.bowties.clone();
    layout_state.set_pending_changes(write_data.pending_changes.clone());
    layout_state.clear_drafts();
    layout_state.acknowledge_panel_migration();
    layout_state.clear_discovered_roles();
    layout_state.commit_saved_nodes(&write_data.node_snapshots);
    layout_state.commit_dispositions();
}

/// Save As: copy the open layout's folder to `path` and continue in the copy.
/// The caller then saves into `path` as usual.
#[tauri::command]
pub async fn switch_to_layout_copy(
    path: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<ActiveLayoutContext, String> {
    let context = switch_active_layout_to_copy(&state, &path).await?;
    let _ = crate::commands::bowties::set_recent_layout(path, app).await;
    Ok(context)
}

/// The state half of [`switch_to_layout_copy`]. Nothing changes unless the
/// copy succeeds.
async fn switch_active_layout_to_copy(
    state: &AppState,
    path: &str,
) -> Result<ActiveLayoutContext, String> {
    let source = state
        .active_layout
        .read()
        .await
        .as_ref()
        .map(|context| context.root_path.clone())
        .filter(|root| !root.is_empty())
        .ok_or_else(|| "No layout folder is open.".to_string())?;
    let target = std::path::Path::new(path);
    let layout_id = bowties_core::layout::copy_layout(std::path::Path::new(&source), target)?;

    if let Some(layout_state) = state.layout_write().await.as_mut() {
        layout_state.relocate(target.to_path_buf(), layout_id.clone());
    }
    let mut active = state.active_layout.write().await;
    let context = active
        .as_mut()
        .ok_or_else(|| "No layout folder is open.".to_string())?;
    context.root_path = path.to_string();
    context.layout_id = layout_id;
    Ok(context.clone())
}

#[cfg(test)]
mod tests {
    #[test]
    fn save_writes_dispositions_and_clears_them_after_commit() {
        use bowties_core::layout::pending_changes::PendingChangeStatus;
        let (mut ls, key) = crate::commands::test_support::state_with_unsaved_reread();
        let rows = ls.pending_changes_to_save();
        assert_eq!(rows.len(), 1, "the AlreadyApplied row is not written");
        assert_eq!(rows[0].change_id, "c2");
        assert_eq!(rows[0].status, PendingChangeStatus::Conflict);
        assert_eq!(rows[0].error.as_deref(), Some("changed on the node to 7"));
        let write_data = crate::layout::LayoutDirectoryWriteData {
            manifest: ls.manifest().clone(),
            node_snapshots: Vec::new(),
            bowties: ls.bowties().clone(),
            pending_changes: rows.clone(),
            cdi_files: Vec::new(),
            channels: ls.channels().clone(),
            facilities: ls.facilities().clone(),
        };

        super::commit_saved_layout(&mut ls, &write_data);

        assert!(ls.captured_node(&key).unwrap().dispositions.is_empty());
        assert!(!ls.has_unsaved_capture(&key) || ls.saved_node(&key).is_none());
        let summary = |rows: &[bowties_core::layout::pending_changes::PendingChange]| {
            rows.iter().map(|r| (r.change_id.clone(), r.status.clone(), r.error.clone())).collect::<Vec<_>>()
        };
        assert_eq!(summary(ls.pending_changes()), summary(&rows));
        assert_eq!(summary(&ls.effective_pending_changes()), summary(&rows));
    }

    #[tokio::test]
    async fn switching_to_a_copy_repoints_the_open_layout_or_changes_nothing() {
        use bowties_core::layout::state::LayoutState;

        let root = std::env::temp_dir().join(format!("bowties_switch_copy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let source = root.join("original");
        let target = root.join("renamed");
        let busy = root.join("busy");
        std::fs::create_dir_all(&busy).unwrap();
        std::fs::write(busy.join("theirs.txt"), "keep").unwrap();
        let manifest = crate::layout::manifest::LayoutManifest::new(
            "original".to_string(),
            "2026-05-23T00:00:00Z".to_string(),
            "2026-05-23T00:00:00Z".to_string(),
        );
        crate::layout::save_capture(
            &source,
            &crate::layout::LayoutDirectoryWriteData {
                manifest,
                node_snapshots: Vec::new(),
                bowties: Default::default(),
                pending_changes: Vec::new(),
                cdi_files: Vec::new(),
                channels: Default::default(),
                facilities: Default::default(),
            },
        )
        .unwrap();

        let state = AppState::new();
        let path = |p: &std::path::Path| p.to_string_lossy().to_string();
        let err = switch_active_layout_to_copy(&state, &path(&target)).await.unwrap_err();
        assert!(err.contains("No layout"), "{err}");

        let mut context = ActiveLayoutContext {
            layout_id: "original".to_string(),
            root_path: String::new(),
            mode: ActiveLayoutMode::OfflineFile,
            captured_at: Some("2026-05-23T00:00:00Z".to_string()),
            pending_change_count: 3,
            layout_node_keys: vec![crate::node_key::NodeKey::parse("0201570002D9").unwrap()],
        };
        *state.active_layout.write().await = Some(context.clone());
        let err = switch_active_layout_to_copy(&state, &path(&target)).await.unwrap_err();
        assert!(err.contains("No layout"), "unsaved layout: {err}");
        assert!(!target.exists());

        context.root_path = path(&source);
        *state.active_layout.write().await = Some(context.clone());
        *state.layout_write().await = Some(LayoutState::from_loaded(
            source.clone(),
            crate::layout::read_capture(&source).unwrap(),
            Default::default(),
            Default::default(),
        ));
        let open = || async {
            let active = state.active_layout.read().await.clone().unwrap();
            let guard = state.layout_state.read().await;
            let ls = guard.as_ref().unwrap();
            (
                (active.root_path, active.layout_id),
                (ls.root().to_path_buf(), ls.manifest().layout_id.clone()),
            )
        };

        let before = open().await;
        let err = switch_active_layout_to_copy(&state, &path(&busy)).await.unwrap_err();
        assert!(err.contains("is not empty"), "{err}");
        assert_eq!(open().await, before, "a failed copy changes nothing");

        let switched = switch_active_layout_to_copy(&state, &path(&target)).await.unwrap();

        assert_eq!(switched.root_path, path(&target));
        assert_eq!(switched.layout_id, "renamed");
        assert_eq!(switched.captured_at, context.captured_at);
        assert_eq!(switched.pending_change_count, 3);
        assert_eq!(switched.layout_node_keys, context.layout_node_keys);
        assert_eq!(
            open().await,
            (
                (path(&target), "renamed".to_string()),
                (target.clone(), "renamed".to_string()),
            )
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    // Connector-selection deltas were removed in Spec 014. The replacement
    // (placeholder boards + `node_mode_selections`) is exercised by
    // `layout::types::tests::s3_*`.

    use super::*;

    const STATUS_NODE: &str = "05.02.01.02.03.00";

    fn status_cdi() -> lcc_rs::cdi::Cdi {
        lcc_rs::cdi::parser::parse_cdi(
            r#"<cdi>
                <segment space="253" origin="0"><name>Config</name>
                    <int size="1"><name>Mode</name></int>
                    <int size="1"><name>Version</name></int>
                </segment>
                <segment space="249" origin="0"><name>Status</name>
                    <int size="1"><name>Volts</name></int>
                    <int size="1"><name>Amps</name><default>7</default></int>
                </segment>
            </cdi>"#,
        )
        .unwrap()
    }

    fn status_profile() -> ProfileInputs {
        let profile = serde_yaml_ng::from_str(concat!(
            "schemaVersion: \"2.0\"\n",
            "nodeType: { manufacturer: Test, model: Test }\n",
            "fieldAccess:\n",
            "  - { fieldPath: Config/Version, readOnly: true }\n",
            "  - { fieldPath: Status, readOnly: true, excludedFromLayout: true }\n",
        ))
        .unwrap();
        (profile, BTreeMap::new(), None)
    }

    /// A snapshot as an older version saved it, Status values included, with
    /// one Status field noted as unread.
    fn old_status_snapshot() -> NodeSnapshot {
        let tree = crate::node_tree::build_node_config_tree(STATUS_NODE, &status_cdi());
        let amps = match &tree.segments[1].children[1] {
            crate::node_tree::ConfigNode::Leaf(leaf) => leaf.clone(),
            _ => panic!("leaf"),
        };
        serde_json::from_value(serde_json::json!({
            "nodeId": STATUS_NODE,
            "capturedAt": "2026-06-01T00:00:00Z",
            "captureStatus": "partial",
            "missing": [crate::layout::node_snapshot::missing_detail(249, "0x00000001", &amps.path)],
            "snip": {
                "userName": "u", "userDescription": "d",
                "manufacturerName": "Test", "modelName": "Test"
            },
            "cdiRef": { "cacheKey": "k", "version": "1", "fingerprint": "len:1" },
            "config": {
                "Config": {
                    "Mode": { "value": "2", "space": 253, "offset": "0x00000000" },
                    "Version": { "value": "3", "space": 253, "offset": "0x00000001" }
                },
                "Status": {
                    "Volts": { "value": "14", "space": 249, "offset": "0x00000000" }
                }
            }
        }))
        .unwrap()
    }

    fn tree_values(tree: &crate::node_tree::NodeConfigTree) -> Vec<(String, Option<i64>)> {
        tree.segments
            .iter()
            .flat_map(|segment| &segment.children)
            .map(|node| match node {
                crate::node_tree::ConfigNode::Leaf(leaf) => (
                    leaf.name.clone(),
                    match leaf.value {
                        Some(crate::node_tree::ConfigValue::Int { value }) => Some(value),
                        _ => None,
                    },
                ),
                _ => panic!("leaf"),
            })
            .collect()
    }

    fn named(values: [(&str, Option<i64>); 4]) -> Vec<(String, Option<i64>)> {
        values.map(|(name, value)| (name.to_string(), value)).to_vec()
    }

    #[test]
    fn an_opened_board_has_no_old_values_for_fields_excluded_from_the_layout() {
        let cdi = status_cdi();
        let mut snapshots = vec![old_status_snapshot()];
        let key = crate::node_key::NodeKey::parse(&snapshots[0].node_key).unwrap();

        // No profile: the snapshot is used as it is.
        let (plain, _) = saved_tree(STATUS_NODE, &cdi, &snapshots[0], None);
        assert_eq!(
            tree_values(&plain),
            named([("Mode", Some(2)), ("Version", Some(3)), ("Volts", Some(14)), ("Amps", Some(7))])
        );
        without_excluded_values(&mut snapshots, |_| Some(&plain));
        assert!(snapshots[0].config.contains_key("Status"));

        let (tree, _) = saved_tree(STATUS_NODE, &cdi, &snapshots[0], Some(&status_profile()));
        assert!(tree.profile_applied);
        assert_eq!(
            tree_values(&tree),
            named([("Mode", Some(2)), ("Version", Some(3)), ("Volts", None), ("Amps", None)])
        );

        without_excluded_values(&mut snapshots, |k| (*k == key).then_some(&tree));
        assert!(!snapshots[0].config.contains_key("Status"));
        assert!(snapshots[0].config.contains_key("Config"));
        assert_eq!(snapshots[0].capture_status, CaptureStatus::Complete);
    }

    #[test]
    fn saving_a_layout_that_holds_excluded_values_removes_only_those() {
        let dir = std::env::temp_dir()
            .join(format!("bowties_s5_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut write_data = crate::layout::LayoutDirectoryWriteData {
            manifest: crate::layout::manifest::LayoutManifest::new(
                "id".into(),
                "t".into(),
                "t".into(),
            ),
            node_snapshots: vec![old_status_snapshot()],
            bowties: Default::default(),
            pending_changes: Vec::new(),
            cdi_files: Vec::new(),
            channels: Default::default(),
            facilities: Default::default(),
        };
        crate::layout::save_capture(&dir, &write_data).unwrap();

        // Open.
        let loaded = crate::layout::read_capture(&dir).unwrap();
        let key = crate::node_key::NodeKey::parse(STATUS_NODE).unwrap();
        let (tree, _) = saved_tree(
            STATUS_NODE,
            &status_cdi(),
            &loaded.node_snapshots[0],
            Some(&status_profile()),
        );
        // Save copies the previous snapshot as it is on disk.
        write_data.node_snapshots = loaded.node_snapshots.clone();
        let layout_state = LayoutState::from_loaded(
            dir.clone(),
            loaded,
            Default::default(),
            [(key, tree)].into_iter().collect(),
        );
        let node_files = || -> Vec<String> {
            std::fs::read_dir(dir.join(crate::layout::io::NODES_DIR))
                .unwrap()
                .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
                .collect()
        };
        assert!(node_files()[0].contains("\n  Status:"));

        // A board whose tree is unknown is copied unchanged.
        leave_excluded_values_unsaved(&mut write_data.node_snapshots, None);
        assert!(write_data.node_snapshots[0].config.contains_key("Status"));

        leave_excluded_values_unsaved(&mut write_data.node_snapshots, Some(&layout_state));
        crate::layout::save_capture(&dir, &write_data).unwrap();

        let saved = node_files();
        assert_eq!(saved.len(), 1);
        assert!(!saved[0].contains("\n  Status:"), "{}", saved[0]);
        let reread = crate::layout::read_capture(&dir).unwrap().node_snapshots;
        let settings: Vec<_> = reread[0]
            .flattened_config_entries()
            .iter()
            .map(|e| (e.path.join("/"), e.leaf.value.clone()))
            .collect();
        assert_eq!(
            settings,
            vec![
                ("Config/Mode".to_string(), "2".to_string()),
                ("Config/Version".to_string(), "3".to_string()),
            ]
        );
        assert_eq!(reread[0].captured_at, "2026-06-01T00:00:00Z");

        leave_excluded_values_unsaved(&mut write_data.node_snapshots, Some(&layout_state));
        crate::layout::save_capture(&dir, &write_data).unwrap();
        assert_eq!(node_files(), saved);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saved_node_captured_at_is_read_time_then_previous_then_save_time() {
        let save = "2026-12-13T12:00:00Z";
        // Read this session: the read time wins.
        assert_eq!(
            resolve_node_captured_at(Some("2026-12-13T10:00:00Z"), Some("2026-06-01T00:00:00Z"), save),
            "2026-12-13T10:00:00Z"
        );
        // Not read this session: keep what was saved before.
        assert_eq!(
            resolve_node_captured_at(None, Some("2026-06-01T00:00:00Z"), save),
            "2026-06-01T00:00:00Z"
        );
        // Never saved and never read: the save time.
        assert_eq!(resolve_node_captured_at(None, None, save), save);
    }

    /// Regression: a delta-deleted bowtie must not be resurrected.
    /// After the catalog merge elimination, the save flow only reads
    /// discovered roles from LayoutState (using or_insert_with, which
    /// won't re-add deleted bowtie entries). This test pins the invariant
    /// at the LayoutFile level: once DeleteBowtie removes an entry,
    /// role-classification merges via or_insert_with on
    /// `role_classifications` cannot create a bowtie entry.
    #[test]
    fn delta_deleted_bowtie_not_resurrected_by_catalog_merge() {
        use crate::layout::types::{BowtieMetadata, LayoutEditDelta, RoleClassification};

        let mut bowties = bowties_core::layout::types::LayoutFile::default();

        // Simulate a delta-created bowtie with facility provenance.
        bowties.bowties.insert(
            "01.02.03.04.05.06.07.08".to_string(),
            BowtieMetadata {
                name: Some("Signal A".to_string()),
                tags: vec!["yard".to_string()],
                created_by_facility: Some("f-1".to_string()),
            },
        );

        // User deletes the bowtie via a delta.
        let deltas = vec![LayoutEditDelta::DeleteBowtie {
            event_id_hex: "01.02.03.04.05.06.07.08".to_string(),
        }];
        bowties_core::layout::types::apply_layout_deltas(&mut bowties, deltas);
        assert!(
            bowties.bowties.get("01.02.03.04.05.06.07.08").is_none(),
            "delete delta must remove the bowtie"
        );

        // Simulate what the save flow does: merge discovered role
        // classifications using or_insert_with. This must NOT recreate
        // a bowtie entry — role_classifications is a separate map.
        let mut discovered = std::collections::BTreeMap::new();
        discovered.insert(
            "01.02.03.04.05.06.07.08:some/path".to_string(),
            RoleClassification { role: "Producer".to_string() },
        );
        for (key, rc) in &discovered {
            bowties.role_classifications.entry(key.clone()).or_insert_with(|| rc.clone());
        }

        // The bowtie entry must still be absent — role classification
        // merge must not create bowtie metadata entries.
        assert!(
            bowties.bowties.get("01.02.03.04.05.06.07.08").is_none(),
            "role classification merge must not resurrect a delta-deleted bowtie"
        );
        // Role classification IS present (separate map, fine).
        assert!(bowties.role_classifications.contains_key("01.02.03.04.05.06.07.08:some/path"));
    }

    #[tokio::test]
    async fn s9_build_node_snapshot_placeholder_uses_bundled_cdi_ref() {
        // Synthesized placeholders must produce a CdiReference with
        // from_profile_stem (fingerprint = "bundled") so the save flow
        // resolves CDI from the bundled profiles directory, not cdi_cache.
        let proxy = crate::node_proxy::SynthesizedNodeProxy {
            node_key: "placeholder:test-uuid".to_string(),
            profile_stem: "Mustangpeak-Engineering_TurnoutBoss".to_string(),
            snip: Some(lcc_rs::SNIPData {
                manufacturer: "Mustangpeak Engineering".to_string(),
                model: "TurnoutBoss".to_string(),
                hardware_version: String::new(),
                software_version: "1.0".to_string(),
                user_name: String::new(),
                user_description: String::new(),
            }),
            cdi_data: Some(lcc_rs::CdiData {
                xml_content: "<cdi/>".to_string(),
                retrieved_at: chrono::Utc::now(),
            }),
            cdi_parsed: None,
            config_tree: None,
            producer_identified_events: Vec::new(),
        };
        let handle = crate::node_proxy::NodeProxyHandle::Synthesized(proxy);
        let state = AppState::new();

        let snap = build_node_snapshot(&handle, "2026-05-31T00:00:00Z", vec![], &state, None)
            .await
            .expect("build_node_snapshot should succeed for placeholder");

        // node_key must be the placeholder key, not a canonical NodeID
        assert_eq!(snap.node_key, "placeholder:test-uuid");
        // node_id must be None for placeholders
        assert!(snap.node_id.is_none(), "placeholder snapshot must have node_id = None");
        // profile_stem must be set
        assert_eq!(
            snap.profile_stem.as_deref(),
            Some("Mustangpeak-Engineering_TurnoutBoss")
        );
        // CdiReference must use from_profile_stem, not from_snip
        assert!(snap.cdi_ref.is_bundled(), "placeholder CdiReference must be bundled");
        assert_eq!(snap.cdi_ref.cache_key, "Mustangpeak-Engineering_TurnoutBoss");
        assert_eq!(snap.cdi_ref.version, "bundled");
        assert_eq!(snap.cdi_ref.fingerprint, "bundled");
    }

    // Step 4d behavior pin: a fully-populated config tree produces a
    // `Complete` capture with an empty `missing` list. Pre-migration the
    // registry-miss bug left leaves with `value: None`, which surfaced as
    // "missing value" log spam and a `Partial` capture status.
    #[tokio::test]
    async fn populated_tree_yields_complete_capture_with_no_missing_values() {
        use crate::node_tree::{
            ConfigNode, ConfigValue, LeafNode, LeafType, NodeConfigTree, SegmentNode,
        };

        let tree = NodeConfigTree {
            node_id: "02.01.57.00.02.D9".into(),
            identity: None,
            connector_profile: None,
            connector_profile_warning: None,
            profile_applied: false,
            unknown_variants: Vec::new(),
            segments: vec![SegmentNode {
                name: "Config".into(),
                description: None,
                origin: 0,
                space: 0xFD,
                children: vec![ConfigNode::Leaf(LeafNode {
                    name: "Event ID".into(),
                    description: None,
                    element_type: LeafType::EventId,
                    address: 0,
                    size: 8,
                    space: 0xFD,
                    path: vec!["seg:0".into(), "elem:0".into()],
                    value: Some(ConfigValue::EventId {
                        bytes: [1, 2, 3, 4, 5, 6, 7, 8],
                        hex: "01.02.03.04.05.06.07.08".into(),
                    }),
                    event_role: None,
                    constraints: None,
                    button_text: None,
                    dialog_text: None,
                    action_value: 0,
                    hint_slider: None,
                    hint_radio: false,
                    read_only: false,
                    excluded_from_layout: false,
                })],
            }],
        };

        let proxy = crate::node_proxy::SynthesizedNodeProxy {
            node_key: "placeholder:populated-uuid".to_string(),
            profile_stem: "TestProfile".to_string(),
            snip: Some(lcc_rs::SNIPData {
                manufacturer: "Test".into(),
                model: "Node".into(),
                hardware_version: String::new(),
                software_version: "1.0".into(),
                user_name: String::new(),
                user_description: String::new(),
            }),
            cdi_data: Some(lcc_rs::CdiData {
                xml_content: "<cdi/>".into(),
                retrieved_at: chrono::Utc::now(),
            }),
            cdi_parsed: None,
            config_tree: Some(tree),
            producer_identified_events: Vec::new(),
        };
        let handle = crate::node_proxy::NodeProxyHandle::Synthesized(proxy);
        let state = AppState::new();

        let snap = build_node_snapshot(&handle, "2026-05-31T00:00:00Z", vec![], &state, None)
            .await
            .expect("build_node_snapshot");

        assert!(
            snap.missing.is_empty(),
            "populated tree must not surface 'missing value' entries, got: {:?}",
            snap.missing
        );
        assert_eq!(snap.capture_status, CaptureStatus::Complete);
        assert_eq!(snap.config.len(), 1, "one populated leaf must round-trip into config map");
    }
}

#[tauri::command]
pub async fn open_layout_directory(
    path: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<OpenLayoutResult, String> {
    let input_path = std::path::Path::new(&path);
    let mut loaded = crate::layout::read_capture(input_path)?;
    let recent_path = input_path.to_string_lossy().to_string();

    let _ = crate::commands::bowties::set_recent_layout(recent_path.clone(), app.clone()).await;

    // Build the per-node CDI XML + profile-annotated tree maps that feed
    // `LayoutState` (ADR-0015). Trees carry `event_role` annotations and
    // `profile_applied = true` so channel resolution works without a CDI
    // read (Spec 017 / S3 contract).
    let mut cdi_xml_by_key: std::collections::HashMap<crate::node_key::NodeKey, String> =
        std::collections::HashMap::new();
    let mut saved_trees_for_state: std::collections::HashMap<crate::node_key::NodeKey, crate::node_tree::NodeConfigTree> =
        std::collections::HashMap::new();
    {
        let app_data_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("Cannot resolve app data directory: {}", e))?;

        for snapshot in &loaded.node_snapshots {
            if snapshot.is_placeholder() {
                // Placeholders are excluded from the bowties catalog
                // (FR-015 — no binding enumeration for placeholder eventids).
                continue;
            }
            if snapshot.cdi_ref.fingerprint == "not_supported"
                || snapshot.cdi_ref.fingerprint == "missing"
            {
                continue;
            }
            let dotted_id = snapshot
                .node_id
                .as_ref()
                .expect("real-node snapshot has Some(node_id)")
                .to_hex_string();
            let nk = crate::node_key::NodeKey::from_node_id(
                *snapshot.node_id.as_ref().unwrap()
            );

            // Load CDI XML
            let xml = match crate::layout::resolve_cdi_xml_for_snapshot(
                input_path,
                snapshot,
                &app_data_dir,
            ) {
                Ok(xml) => xml,
                Err(_) => continue,
            };
            cdi_xml_by_key.insert(nk, xml.clone());

            // Parse CDI, then build the annotated tree holding the snapshot values
            let cdi = match lcc_rs::cdi::parser::parse_cdi(&xml) {
                Ok(cdi) => cdi,
                Err(_) => continue,
            };
            // Spec 017 / S3: apply profile annotations so the seeded saved tree
            // carries `event_role` on producer leaves + `profile_applied = true`.
            // Without this, `bowties_core::channel_events::resolve_channel_event_ids`
            // (which filters by `event_role == Some(Producer)`) returns empty for
            // every channel on a saved node, and indicators stay at 'no-config'
            // until the user forces a CDI read on the node. Mode selections come
            // from `loaded.bowties` directly because `state.active_layout` is not
            // yet set at this point in the open flow.
            let selections = async { loaded.bowties.selections_for_node(&snapshot.node_key) };
            let profile_inputs =
                crate::commands::cdi::load_profile_inputs_with(&cdi, selections, &app, &state).await;
            let (tree, _) = saved_tree(&dotted_id, &cdi, snapshot, profile_inputs.as_ref());

            // Cache the fully-populated tree so it can seed the live proxy
            // when this node is rediscovered on the bus.
            saved_trees_for_state.insert(nk, tree);
        }
    }

    // Older layouts hold values for fields excluded from the layout. Drop
    // them in memory only; the next save drops them from disk.
    without_excluded_values(&mut loaded.node_snapshots, |key| saved_trees_for_state.get(key));
    let partial_nodes: Vec<String> = loaded
        .node_snapshots
        .iter()
        .filter(|n| n.capture_status == CaptureStatus::Partial)
        .map(|n| n.node_key.clone())
        .collect();

    // Build the single-owner `LayoutState` from the same loaded data + per-node
    // CDI/tree maps assembled above. This is the in-memory home consulted by
    // the save flow's `proxy_snapshot_data` fallback and the offline catalog
    // rebuild (ADR-0015).
    {
        let layout_state = bowties_core::layout::state::LayoutState::from_loaded(
            input_path.to_path_buf(),
            loaded.clone(),
            cdi_xml_by_key,
            saved_trees_for_state,
        );
        *state.layout_write().await = Some(layout_state);
    }

    // S9: Reconstitute placeholder nodes into the registry so they're
    // available for tree queries and sidebar display during offline mode.
    for snapshot in &loaded.node_snapshots {
        if let Some(ref stem) = snapshot.profile_stem {
            match crate::placeholder::reconstitute(
                &snapshot.node_key,
                stem,
                &app,
                &state,
            )
            .await
            {
                Ok(proxy) => {
                    let parsed = match crate::node_key::NodeKey::parse(&snapshot.node_key) {
                        Ok(k) => k,
                        Err(e) => {
                            eprintln!(
                                "[layout open] invalid placeholder node_key {}: {}",
                                snapshot.node_key, e
                            );
                            continue;
                        }
                    };
                    state
                        .node_registry
                        .insert(
                            parsed,
                            crate::node_proxy::NodeProxyHandle::Synthesized(proxy),
                        )
                        .await;
                }
                Err(e) => {
                    eprintln!(
                        "[layout open] failed to reconstitute placeholder {}: {}",
                        snapshot.node_key, e
                    );
                }
            }
        }
    }

    let layout_node_keys: Vec<crate::node_key::NodeKey> = loaded
        .node_snapshots
        .iter()
        .filter_map(|s| crate::node_key::NodeKey::parse(&s.node_key).ok())
        .collect();
    let context = ActiveLayoutContext {
        layout_id: loaded.manifest.layout_id.clone(),
        root_path: recent_path.clone(),
        mode: ActiveLayoutMode::OfflineFile,
        captured_at: Some(loaded.manifest.captured_at.clone()),
        pending_change_count: loaded.pending_changes.len(),
        layout_node_keys,
    };
    *state.active_layout.write().await = Some(context);

    let _ = app.emit(
        "layout-opened",
        serde_json::json!({
            "layoutId": loaded.manifest.layout_id,
            "path": recent_path,
            "capturedAt": loaded.manifest.captured_at,
            "offlineMode": true,
            "nodeCount": loaded.node_snapshots.len(),
            "recoveryOccurred": loaded.recovery_occurred,
        }),
    );

    Ok(OpenLayoutResult {
        layout_id: loaded.manifest.layout_id,
        captured_at: loaded.manifest.captured_at,
        layout: loaded.bowties,
        offline_mode: true,
        node_count: loaded.node_snapshots.len(),
        partial_nodes,
        pending_change_count: loaded.pending_changes.len(),
        node_snapshots: loaded.node_snapshots,
        recovery_occurred: loaded.recovery_occurred,
        load_warnings: loaded.load_warnings,
        panel_migration: loaded.panel_migration,
    })
}

#[tauri::command]
pub async fn close_layout(
    decision: CloseLayoutDecision,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<CloseLayoutResult, String> {
    if matches!(decision, CloseLayoutDecision::Cancel) {
        return Ok(CloseLayoutResult {
            closed: false,
            reason: Some("cancelled".to_string()),
        });
    }

    *state.active_layout.write().await = None;
    *state.layout_write().await = None;
    state.node_registry.clear_layout_scope().await;
    crate::commands::bowties::clear_recent_layout(app).await?;

    Ok(CloseLayoutResult {
        closed: true,
        reason: None,
    })
}

#[tauri::command]
pub async fn create_new_layout_capture(
    state: tauri::State<'_, AppState>,
) -> Result<NewLayoutResult, String> {
    let created_at = chrono::Utc::now().to_rfc3339();
    let layout_id = format!("layout-{}", chrono::Utc::now().timestamp());

    let context = ActiveLayoutContext {
        layout_id: layout_id.clone(),
        root_path: String::new(),
        mode: ActiveLayoutMode::OfflineFile,
        captured_at: Some(created_at.clone()),
        pending_change_count: 0,
        layout_node_keys: Vec::new(),
    };
    *state.active_layout.write().await = Some(context);
    if let Some(layout) = state.layout_write().await.as_mut() {
        layout.set_pending_changes(Vec::new());
    }

    Ok(NewLayoutResult {
        layout_id,
        created_at,
    })
}

/// Save: layout first, then bus writes of the rows this Save recorded (if
/// connected), then reconcile.
///
/// Phase 1 — Persist layout to disk (with all resolved event roles from the live catalog),
///           including every Pending Change row in `LayoutState`.
/// Phase 2 — If connected, write the Config rows in `recorded_change_ids` through the one
///           writer (pre-read only when the node's baseline was not read this connection,
///           readback always) and record each row's result. Rows recorded by an earlier
///           Save, or skipped in the Sync Panel, are not written; they are counted as waiting.
/// Phase 3 — If any row was written or cleared, re-save the layout so snapshots hold the
///           written values and the cleared rows are gone.
/// Phase 4 — Rebuild the bowtie catalog.
///
/// Progress events (type `save-progress`) are emitted on the Tauri event bus before each phase.
#[tauri::command]
pub async fn save_layout_with_bus_writes(
    path: String,
    overwrite: bool,
    deltas: Vec<crate::layout::types::LayoutEditDelta>,
    recorded_change_ids: Vec<String>,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<SaveWithBusWriteResult, String> {
    use tauri::Emitter;

    let is_connected = state.is_connected().await;

    // Phase 1: Save layout (with resolved role persistence via save_layout_directory).
    let _ = app.emit("save-progress", serde_json::json!({ "phase": "saving-layout" }));
    let save_result = save_layout_directory(
        path.clone(),
        overwrite,
        deltas,
        app.clone(),
        state.clone(),
    ).await?;

    // Phase 2: Bus writes (only when connected).
    let mut write_errors = Vec::new();
    let mut written_node_ids = Vec::new();
    let mut write_counts = bowties_core::sync::writer::SaveWriteCounts::default();
    if is_connected {
        let _ = app.emit("save-progress", serde_json::json!({
            "phase": "writing-config",
            "current": 0,
            "total": recorded_change_ids.len(),
        }));
        let recorded: std::collections::HashSet<String> = recorded_change_ids.into_iter().collect();
        let report = super::sync_panel::write_recorded_rows(&state, &app, &path, &recorded).await;
        write_counts = report.counts;
        write_errors = report.errors;
        written_node_ids = report.written_node_ids;
        let _ = app.emit("save-progress", serde_json::json!({
            "phase": "writing-config",
            "current": recorded.len(),
            "total": recorded.len(),
        }));
    } else {
        write_counts.waiting = super::sync_panel::waiting_pending_change_count(&state).await;
    }

    // Phase 3: Reconcile — re-save if any row was written or cleared so the
    // snapshots and the rows file reflect the bus.
    let reconciled = if write_counts.written > 0 || write_counts.read_only > 0 {
        let _ = app.emit("save-progress", serde_json::json!({ "phase": "reconciling" }));
        // Reconcile re-save: no deltas needed, just re-persist current state.
        save_layout_directory(path.clone(), true, vec![], app.clone(), state.clone()).await?;
        true
    } else {
        false
    };

    // Phase 4: Rebuild bowtie catalog with saved layout metadata so user-added
    // bowties, names, tags, and role classifications survive the rebuild.
    // Re-read the layout just written in Phase 1/3 to get the authoritative metadata.
    let final_read = crate::layout::read_capture(std::path::Path::new(&path)).ok();
    let saved_layout = final_read.as_ref().map(|loaded| loaded.bowties.clone());
    let catalog_rebuilt = crate::commands::bowties::build_bowtie_catalog_command(
        saved_layout,
        app.clone(),
        state.clone(),
    ).await.is_ok();

    // ADR-0002: return the persisted layout to the frontend.
    let persisted_layout = final_read
        .map(|loaded| loaded.bowties)
        .unwrap_or_else(|| save_result.layout.clone());

    let failed_count = write_counts.failed;
    let _ = app.emit("save-progress", serde_json::json!({
        "phase": "complete",
        "failedCount": failed_count,
    }));

    Ok(SaveWithBusWriteResult {
        layout_saved: true,
        write_counts,
        write_errors,
        reconciled,
        catalog_rebuilt,
        warnings: save_result.warnings,
        layout: persisted_layout,
        persisted_node_ids: save_result.persisted_node_ids,
        node_snapshots: save_result.node_snapshots,
        written_node_ids,
    })
}

/// Build a fully CDI-structured `NodeConfigTree` for a node loaded from an
/// active offline layout context.
#[tauri::command]
pub async fn build_offline_node_tree(
    node_id: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<crate::node_tree::NodeConfigTree, String> {
    let context = {
        let guard = state.active_layout.read().await;
        guard
            .as_ref()
            .cloned()
            .filter(|c| c.mode == crate::state::ActiveLayoutMode::OfflineFile)
            .ok_or_else(|| "No offline layout is active".to_string())?
    };

    let base_file = std::path::Path::new(&context.root_path);
    let snapshot = crate::layout::read_node_snapshot(base_file, &node_id)?;

    if snapshot.cdi_ref.fingerprint == "not_supported"
        || snapshot.cdi_ref.fingerprint == "missing"
    {
        return Err(format!(
            "Node {} does not provide CDI; offline configuration is not available",
            node_id
        ));
    }

    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Cannot resolve app data directory: {}", e))?;
    let xml = crate::layout::resolve_cdi_xml_for_snapshot(base_file, &snapshot, &app_data_dir)
        .map_err(|e| format!("CDI not available for node {}: {}", node_id, e))?;

    let cdi = lcc_rs::cdi::parser::parse_cdi(&xml)
        .map_err(|e| format!("Cannot parse CDI for {}: {}", node_id, e))?;

    let parsed_nid = lcc_rs::NodeID::from_hex_string(&node_id)
        .map_err(|e| format!("Invalid node ID '{}': {}", node_id, e))?;
    let dotted_id = parsed_nid.to_hex_string();
    let profile_inputs =
        crate::commands::cdi::load_profile_inputs(&cdi, &node_id, &app, &state).await;
    let (tree, report) = saved_tree(&dotted_id, &cdi, &snapshot, profile_inputs.as_ref());
    if let Some(report) = report {
        eprintln!(
            "[offline profile] {} - {} event roles, {} rules applied, {} warnings",
            node_id,
            report.event_roles_applied,
            report.rules_applied,
            report.warnings.len()
        );
    }

    Ok(tree)
}
