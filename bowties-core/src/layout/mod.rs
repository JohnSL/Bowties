//! Layout file persistence for bowtie metadata.
//!
//! Manages loading and saving user-managed YAML layout files (single-file
//! `.bowties.yaml` documents and folder-based layout captures), and
//! is the sole owner of the layout directory file structure.
//!
//! Code outside `layout/` must use only the intent-shaped functions exposed
//! here (or the single-file helpers in [`io`]). It must not compute
//! layout-directory paths, node-snapshot filenames, or write YAML directly
//! into a layout directory — every mutation must flow through this module so
//! that the journaled-write protocol in [`journal`] (ADR-0006) covers
//! every persistence path.

use std::path::Path;

pub mod capture;
pub mod channels;
mod copy;
pub mod facilities;
pub mod io;
pub(crate) mod journal;
pub mod known_layouts;
pub mod layout_values;
pub mod manifest;
pub mod node_snapshot;
pub mod pending_changes;
pub mod panel_migration;
pub mod serde_node_id;
pub mod state;
pub mod types;

use node_snapshot::NodeSnapshot;
use pending_changes::PendingChange;

pub use copy::copy_layout;
pub use io::{LayoutDirectoryReadData, LayoutDirectoryWriteData};

/// Save a complete layout: manifest + directory contents
/// (bowtie metadata, node snapshots, pending changes, CDI files).
///
/// Persistence goes through the layout journal (ADR-0006): files are
/// written in place under a `.save-in-progress` marker so an
/// interrupted save can be rolled back on the next read, and so that
/// no `MoveFileEx` on a directory contends with Dropbox / OneDrive /
/// antivirus handles.
pub fn save_capture(layout_dir: &Path, data: &LayoutDirectoryWriteData) -> Result<(), String> {
    io::write_layout_capture(layout_dir, data)
}

/// Read a complete layout: manifest + directory contents.
pub fn read_capture(layout_dir: &Path) -> Result<LayoutDirectoryReadData, String> {
    io::read_layout_capture(layout_dir)
}

/// Read a single node snapshot from the layout directory.
///
/// `canonical_node_id` is the hex-string node id (with or without dots);
/// case is normalized to upper-case internally.
pub fn read_node_snapshot(
    layout_dir: &Path,
    canonical_node_id: &str,
) -> Result<NodeSnapshot, String> {
    let nodes_dir = layout_dir.join(io::NODES_DIR);
    let path = io::derive_node_file_path(&nodes_dir, canonical_node_id);
    io::read_yaml_file::<NodeSnapshot>(&path)
        .map_err(|e| format!("Cannot load snapshot {}: {}", path.display(), e))
}

/// Replace the offline-changes file in the layout directory.
///
/// The layout directory must already exist (the layout must have been
/// saved at least once). Routed through the layout journal so a crash
/// mid-write is recoverable on the next read.
pub fn update_pending_changes(
    layout_dir: &Path,
    changes: &[PendingChange],
) -> Result<(), String> {
    if !layout_dir.exists() {
        return Err(format!(
            "Layout directory not found: {}",
            layout_dir.display()
        ));
    }
    let path = layout_dir.join(io::OFFLINE_CHANGES_FILE);
    let bytes = io::serialize_yaml(&changes.to_vec())?;
    journal::execute(journal::SavePlan {
        layout_dir: layout_dir.to_path_buf(),
        writes: vec![journal::PlannedWrite {
            abs_path: path,
            op: journal::WriteOp::Bytes(bytes),
        }],
        prune_dirs: Vec::new(),
    })
}

/// Replace the channels file in the layout directory.
///
/// The layout directory must already exist. Routed through the layout
/// journal so a crash mid-write is recoverable (ADR-0006).
pub fn update_channels(
    layout_dir: &Path,
    doc: &channels::ChannelsDocument,
) -> Result<(), String> {
    if !layout_dir.exists() {
        return Err(format!(
            "Layout directory not found: {}",
            layout_dir.display()
        ));
    }
    let path = layout_dir.join(io::CHANNELS_FILE);
    let bytes = io::serialize_yaml(doc)?;
    journal::execute(journal::SavePlan {
        layout_dir: layout_dir.to_path_buf(),
        writes: vec![journal::PlannedWrite {
            abs_path: path,
            op: journal::WriteOp::Bytes(bytes),
        }],
        prune_dirs: Vec::new(),
    })
}

/// Read the channels document from the layout directory.
///
/// Returns an empty `ChannelsDocument` when the file does not exist
/// (pre-015 layouts), matching the backward-compatibility rule.
pub fn read_channels(layout_dir: &Path) -> Result<channels::ChannelsDocument, String> {
    let path = layout_dir.join(io::CHANNELS_FILE);
    if !path.exists() {
        return Ok(channels::ChannelsDocument::default());
    }
    io::read_yaml_file(&path)
}

/// Replace the facilities file in the layout directory.
///
/// The layout directory must already exist. Routed through the layout
/// journal so a crash mid-write is recoverable (ADR-0006).
pub fn update_facilities(
    layout_dir: &Path,
    doc: &facilities::FacilitiesDocument,
) -> Result<(), String> {
    if !layout_dir.exists() {
        return Err(format!(
            "Layout directory not found: {}",
            layout_dir.display()
        ));
    }
    let path = layout_dir.join(io::FACILITIES_FILE);
    let bytes = io::serialize_yaml(doc)?;
    journal::execute(journal::SavePlan {
        layout_dir: layout_dir.to_path_buf(),
        writes: vec![journal::PlannedWrite {
            abs_path: path,
            op: journal::WriteOp::Bytes(bytes),
        }],
        prune_dirs: Vec::new(),
    })
}

/// Read the facilities document from the layout directory.
///
/// Returns an empty `FacilitiesDocument` when the file does not exist
/// (pre-018 layouts), matching the backward-compatibility rule.
pub fn read_facilities(layout_dir: &Path) -> Result<facilities::FacilitiesDocument, String> {
    read_capture(layout_dir).map(|loaded| loaded.facilities)
}

/// Write the given node snapshots into the layout directory.
///
/// Snapshots for nodes not in the list are left untouched. Creates the
/// `nodes/` subdirectory if it does not already exist. The layout
/// directory itself must already exist. Routed through the layout
/// journal so a crash mid-write is recoverable.
pub fn update_node_snapshots(
    layout_dir: &Path,
    snapshots: &[NodeSnapshot],
) -> Result<(), String> {
    if !layout_dir.exists() {
        return Err(format!(
            "Layout directory not found: {}",
            layout_dir.display()
        ));
    }
    let nodes_dir = layout_dir.join(io::NODES_DIR);
    std::fs::create_dir_all(&nodes_dir)
        .map_err(|e| format!("Cannot create nodes dir {}: {}", nodes_dir.display(), e))?;
    let mut writes = Vec::with_capacity(snapshots.len());
    for snapshot in snapshots {
        let canonical = snapshot.filename_basis();
        let path = io::derive_node_file_path(&nodes_dir, &canonical);
        let bytes = io::serialize_yaml(snapshot)?;
        writes.push(journal::PlannedWrite {
            abs_path: path,
            op: journal::WriteOp::Bytes(bytes),
        });
    }
    journal::execute(journal::SavePlan {
        layout_dir: layout_dir.to_path_buf(),
        writes,
        prune_dirs: Vec::new(),
    })
}

/// Set only `captured_at` on one node's snapshot file and return the
/// persisted snapshot. Errors (writing nothing) when the node file is missing.
/// Written through [`update_node_snapshots`], so it is journaled.
pub fn update_node_captured_at(
    layout_dir: &Path,
    canonical_node_id: &str,
    captured_at: &str,
) -> Result<NodeSnapshot, String> {
    let mut snapshot = read_node_snapshot(layout_dir, canonical_node_id)?;
    snapshot.captured_at = captured_at.to_string();
    update_node_snapshots(layout_dir, std::slice::from_ref(&snapshot))?;
    Ok(snapshot)
}

/// Resolve CDI XML for a node snapshot, checking the global app-data cache
/// first, then falling back to the layout directory.
pub fn resolve_cdi_xml_for_snapshot(
    layout_dir: &Path,
    snapshot: &NodeSnapshot,
    app_data_dir: &Path,
) -> Result<String, String> {
    io::resolve_cdi_xml(snapshot, app_data_dir, layout_dir)
}

/// Read just the layout manifest file (the `manifest.yaml` inside the
/// layout directory), without loading the rest of the contents. Useful
/// when callers only need a small piece of manifest data such as the
/// saved connections list (Spec 013 / S4).
pub fn read_manifest(layout_dir: &Path) -> Result<manifest::LayoutManifest, String> {
    let manifest_path = layout_dir.join(io::MANIFEST_FILE);
    let m: manifest::LayoutManifest = io::read_yaml_file(&manifest_path)?;
    m.validate()?;
    Ok(m)
}

/// Replace the saved connections list on a layout's manifest.
///
/// Loads the existing manifest, swaps in the new connections list,
/// and writes the manifest back through the layout journal so a
/// crash mid-write is recoverable (ADR-0006). The layout directory
/// must already exist (i.e. the layout must have been saved at least
/// once).
pub fn update_manifest_connections(
    layout_dir: &Path,
    connections: Vec<types::ConnectionConfig>,
) -> Result<(), String> {
    let manifest_path = layout_dir.join(io::MANIFEST_FILE);
    let mut manifest: manifest::LayoutManifest = io::read_yaml_file(&manifest_path)?;
    manifest.validate()?;
    manifest.connections = connections;

    if !layout_dir.exists() {
        return Err(format!(
            "Layout directory not found: {}",
            layout_dir.display()
        ));
    }
    let bytes = io::serialize_yaml(&manifest)?;
    journal::execute(journal::SavePlan {
        layout_dir: layout_dir.to_path_buf(),
        writes: vec![journal::PlannedWrite {
            abs_path: manifest_path,
            op: journal::WriteOp::Bytes(bytes),
        }],
        prune_dirs: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::manifest::LayoutManifest;
    use crate::layout::node_snapshot::{
        CaptureStatus, CdiReference, NodeSnapshot, SnapshotLeafValue, SnipSnapshot,
    };
    use crate::layout::pending_changes::{
        PendingChange, PendingChangeKind, PendingChangeStatus,
    };
    use crate::layout::types::LayoutFile;
    use lcc_rs::NodeID;
    use std::collections::BTreeMap;

    fn fresh_dir(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn make_snapshot(node_hex: &str) -> NodeSnapshot {
        let nid = NodeID::from_hex_string(node_hex).unwrap();
        let mut snap = NodeSnapshot {
            node_key: nid.to_canonical(),
            node_id: Some(nid),
            profile_stem: None,
            lifecycle: crate::layout::node_snapshot::NodeSnapshotLifecycle::Persisted,
            captured_at: "2026-05-23T00:00:00Z".to_string(),
            capture_status: CaptureStatus::Complete,
            missing: Vec::new(),
            snip: SnipSnapshot {
                user_name: "n".to_string(),
                user_description: String::new(),
                manufacturer_name: "Acme".to_string(),
                model_name: "ModelX".to_string(),
            },
            cdi_ref: CdiReference {
                cache_key: "acme_modelx_1.0".to_string(),
                version: "1.0".to_string(),
                fingerprint: "len:123".to_string(),
            },
            config: BTreeMap::new(),
            producer_identified_events: Vec::new(),
        };
        snap.add_config_leaf(
            &["seg:0".to_string(), "elem:1".to_string()],
            SnapshotLeafValue {
                value: "1".to_string(),
                space: Some(253),
                offset: Some("0x00000010".to_string()),
            },
        );
        snap
    }

    fn make_change(change_id: &str) -> PendingChange {
        PendingChange {
            change_id: change_id.to_string(),
            kind: PendingChangeKind::Config,
            node_key: Some("050101011402".to_string()),
            space: Some(253),
            offset: Some("0x00000010".to_string()),
            baseline_value: "0".to_string(),
            planned_value: "1".to_string(),
            status: PendingChangeStatus::Pending,
            error: None,
            updated_at: "2026-05-23T00:00:00Z".to_string(),
            origin: None,
        }
    }

    fn seed_layout(layout_dir: &Path, snapshots: Vec<NodeSnapshot>) {
        let manifest = LayoutManifest::new(
            "layout".to_string(),
            "2026-05-23T00:00:00Z".to_string(),
            "2026-05-23T00:00:00Z".to_string(),
        );
        let data = LayoutDirectoryWriteData {
            manifest,
            node_snapshots: snapshots,
            bowties: LayoutFile::default(),
            pending_changes: Vec::new(),
            cdi_files: Vec::new(),
            channels: crate::layout::channels::ChannelsDocument::default(),
            facilities: crate::layout::facilities::FacilitiesDocument::default(),
        };
        save_capture(layout_dir, &data).unwrap();
    }

    #[test]
    fn read_node_snapshot_returns_value_written_by_save_capture() {
        let root = fresh_dir("bowties_s2d_read_after_save");
        let layout_dir = root.join("my-layout");
        let snap = make_snapshot("050101011402");
        seed_layout(&layout_dir, vec![snap.clone()]);

        let loaded = read_node_snapshot(&layout_dir, "050101011402").unwrap();
        assert_eq!(loaded.node_id, snap.node_id);
        assert_eq!(loaded.cdi_ref.cache_key, "acme_modelx_1.0");
        assert!(!loaded.config.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_pending_changes_roundtrips_through_read_capture() {
        let root = fresh_dir("bowties_s2d_pending_changes_roundtrip");
        let layout_dir = root.join("my-layout");
        seed_layout(&layout_dir, vec![make_snapshot("050101011402")]);

        let changes = vec![make_change("c1"), make_change("c2")];
        update_pending_changes(&layout_dir, &changes).unwrap();

        let loaded = read_capture(&layout_dir).unwrap();
        assert_eq!(loaded.pending_changes.len(), 2);
        assert_eq!(loaded.pending_changes[0].change_id, "c1");
        assert_eq!(loaded.pending_changes[1].change_id, "c2");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pending_change_origin_roundtrips_and_a_legacy_file_without_it_loads() {
        use crate::layout::pending_changes::PendingChangeOrigin;
        let root = fresh_dir("bowties_e5t3_origin_roundtrip");
        let layout_dir = root.join("my-layout");
        seed_layout(&layout_dir, vec![make_snapshot("050101011402")]);

        let mut staged = make_change("c1");
        staged.origin = Some(PendingChangeOrigin { facility_id: "fac-1".to_string() });
        update_pending_changes(&layout_dir, &[staged, make_change("c2")]).unwrap();

        let loaded = read_capture(&layout_dir).unwrap();
        assert_eq!(
            loaded.pending_changes[0].origin,
            Some(PendingChangeOrigin { facility_id: "fac-1".to_string() })
        );
        assert_eq!(loaded.pending_changes[1].origin, None);
        let text = std::fs::read_to_string(layout_dir.join(io::OFFLINE_CHANGES_FILE)).unwrap();
        assert_eq!(text.matches("origin").count(), 1, "origin is omitted when None: {text}");

        // A file written before origin existed still loads.
        let legacy: String = text
            .lines()
            .filter(|l| !l.contains("origin") && !l.contains("facilityId"))
            .collect::<Vec<_>>()
            .join("
");
        std::fs::write(layout_dir.join(io::OFFLINE_CHANGES_FILE), legacy).unwrap();
        let reloaded = read_capture(&layout_dir).unwrap();
        assert_eq!(reloaded.pending_changes.len(), 2);
        assert!(reloaded.pending_changes.iter().all(|c| c.origin.is_none()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_node_captured_at_changes_only_captured_at_on_disk() {
        let root = fresh_dir("bowties_s2_captured_at_only");
        let layout_dir = root.join("my-layout");
        let other = make_snapshot("050101011403");
        seed_layout(&layout_dir, vec![make_snapshot("050101011402"), other.clone()]);
        let path = io::derive_node_file_path(&layout_dir.join(io::NODES_DIR), "050101011402");
        let before = std::fs::read_to_string(&path).unwrap();

        let returned =
            update_node_captured_at(&layout_dir, "050101011402", "2026-12-13T10:00:00Z").unwrap();
        assert_eq!(returned.captured_at, "2026-12-13T10:00:00Z");

        let after = std::fs::read_to_string(&path).unwrap();
        let strip = |t: &str| {
            t.lines().filter(|l| !l.contains("capturedAt")).collect::<Vec<_>>().join("
")
        };
        assert_ne!(before, after);
        assert_eq!(strip(&before), strip(&after), "only the capturedAt line changes");
        let reread = read_node_snapshot(&layout_dir, "050101011402").unwrap();
        assert_eq!(reread.captured_at, "2026-12-13T10:00:00Z");
        assert_eq!(
            read_node_snapshot(&layout_dir, "050101011403").unwrap().captured_at,
            other.captured_at
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_node_captured_at_for_missing_node_errs_and_writes_nothing() {
        let root = fresh_dir("bowties_s2_captured_at_missing");
        let layout_dir = root.join("my-layout");
        seed_layout(&layout_dir, vec![make_snapshot("050101011402")]);

        let err = update_node_captured_at(&layout_dir, "050101011499", "2026-12-13T10:00:00Z");
        assert!(err.is_err());
        let path = io::derive_node_file_path(&layout_dir.join(io::NODES_DIR), "050101011499");
        assert!(!path.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_node_snapshots_preserves_other_nodes() {
        let root = fresh_dir("bowties_s2d_node_snapshots_partial");
        let layout_dir = root.join("my-layout");
        let snap_a = make_snapshot("050101011402");
        seed_layout(&layout_dir, vec![snap_a.clone()]);

        // Add a second snapshot via partial update.
        let snap_b = make_snapshot("050101011403");
        update_node_snapshots(&layout_dir, &[snap_b.clone()]).unwrap();

        // Both snapshots should be readable.
        let read_a = read_node_snapshot(&layout_dir, "050101011402").unwrap();
        assert_eq!(read_a.node_id, snap_a.node_id);
        let read_b = read_node_snapshot(&layout_dir, "050101011403").unwrap();
        assert_eq!(read_b.node_id, snap_b.node_id);

        let loaded = read_capture(&layout_dir).unwrap();
        assert_eq!(loaded.node_snapshots.len(), 2);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn read_node_snapshot_returns_value_written_by_partial_update() {
        let root = fresh_dir("bowties_s2d_read_after_partial_update");
        let layout_dir = root.join("my-layout");
        seed_layout(&layout_dir, vec![make_snapshot("050101011402")]);

        let mut updated = make_snapshot("050101011402");
        updated.captured_at = "2026-06-01T12:00:00Z".to_string();
        update_node_snapshots(&layout_dir, &[updated]).unwrap();

        let loaded = read_node_snapshot(&layout_dir, "050101011402").unwrap();
        assert_eq!(loaded.captured_at, "2026-06-01T12:00:00Z");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_apis_error_when_layout_dir_missing() {
        let root = fresh_dir("bowties_s2d_missing_layout_dir");
        let layout_dir = root.join("nope");
        // No seed_layout — directory doesn't exist.
        let err = update_pending_changes(&layout_dir, &[]).unwrap_err();
        assert!(err.contains("not found"), "got: {}", err);
        let err = update_node_snapshots(&layout_dir, &[]).unwrap_err();
        assert!(err.contains("not found"), "got: {}", err);

        let _ = std::fs::remove_dir_all(&root);
    }

    // ── S2: Channel persistence ───────────────────────────────────────────

    fn make_channel(id: &str, name: &str, input: u32) -> crate::layout::channels::InformationChannel {
        crate::layout::channels::InformationChannel {
            id: id.to_string(),
            name: name.to_string(),
            role: crate::layout::channels::ChannelRole::BlockOccupancy,
            style: "bod-block-detector-input".to_string(),
            ownership: crate::layout::channels::ChannelOwnership::HardwareOwned,
            binding: crate::layout::channels::ChannelBinding::ConnectorInput {
                node_key: "05010101FF000001".to_string(),
                connector: "connector-a".to_string(),
                input,
            },
        }
    }

    #[test]
    fn channels_roundtrip_through_save_and_read_capture() {
        let root = fresh_dir("bowties_s2_channels_roundtrip");
        let layout_dir = root.join("my-layout");

        let channels = vec![
            make_channel("ch-001", "Block 1", 1),
            make_channel("ch-002", "Block 2", 2),
        ];
        let doc = crate::layout::channels::ChannelsDocument::new(channels.clone());

        let manifest = LayoutManifest::new(
            "layout".to_string(),
            "2026-06-24T00:00:00Z".to_string(),
            "2026-06-24T00:00:00Z".to_string(),
        );
        let data = LayoutDirectoryWriteData {
            manifest,
            node_snapshots: Vec::new(),
            bowties: LayoutFile::default(),
            pending_changes: Vec::new(),
            cdi_files: Vec::new(),
            channels: doc.clone(),
            facilities: crate::layout::facilities::FacilitiesDocument::default(),
        };
        save_capture(&layout_dir, &data).unwrap();

        let loaded = read_capture(&layout_dir).unwrap();
        assert_eq!(loaded.channels.channels.len(), 2);
        assert_eq!(loaded.channels.channels[0].id, "ch-001");
        assert_eq!(loaded.channels.channels[1].name, "Block 2");
        assert_eq!(loaded.channels.schema_version, "2.0");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn read_capture_returns_empty_channels_when_file_missing() {
        let root = fresh_dir("bowties_s2_channels_missing_file");
        let layout_dir = root.join("my-layout");

        // Seed a layout without channels (simulates pre-015 layout)
        let manifest = LayoutManifest::new(
            "layout".to_string(),
            "2026-06-24T00:00:00Z".to_string(),
            "2026-06-24T00:00:00Z".to_string(),
        );
        let data = LayoutDirectoryWriteData {
            manifest,
            node_snapshots: Vec::new(),
            bowties: LayoutFile::default(),
            pending_changes: Vec::new(),
            cdi_files: Vec::new(),
            channels: crate::layout::channels::ChannelsDocument::default(),
            facilities: crate::layout::facilities::FacilitiesDocument::default(),
        };
        save_capture(&layout_dir, &data).unwrap();

        // Remove channels.yaml to simulate pre-015 layout
        let channels_path = layout_dir.join("channels.yaml");
        let _ = std::fs::remove_file(&channels_path);

        let loaded = read_capture(&layout_dir).unwrap();
        assert!(loaded.channels.channels.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_channels_roundtrips_through_read_capture() {
        let root = fresh_dir("bowties_s2_update_channels");
        let layout_dir = root.join("my-layout");
        seed_layout(&layout_dir, vec![]);

        let doc = crate::layout::channels::ChannelsDocument::new(vec![
            make_channel("ch-100", "Yard Lead", 1),
        ]);
        update_channels(&layout_dir, &doc).unwrap();

        let loaded = read_capture(&layout_dir).unwrap();
        assert_eq!(loaded.channels.channels.len(), 1);
        assert_eq!(loaded.channels.channels[0].name, "Yard Lead");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn read_capture_normalizes_dangling_facility_channel_refs_and_reports_warnings() {
        use crate::layout::facilities::{Facility, FacilitiesDocument};
        use std::collections::BTreeMap;

        let root = fresh_dir("bowties_dangling_facility_refs");
        let layout_dir = root.join("my-layout");

        // Persist a layout whose facility slot binding references a channel
        // id that never made it to `channels.yaml` (mirrors the state left
        // behind by the pre-fix split-write channel save bug).
        let channels = crate::layout::channels::ChannelsDocument::new(vec![
            make_channel("ch-real", "Real Channel", 1),
        ]);
        let mut slot_bindings = BTreeMap::new();
        slot_bindings.insert("input".to_string(), vec!["ch-real".to_string()]);
        slot_bindings.insert("output".to_string(), vec!["ch-ghost".to_string()]);
        let facilities = FacilitiesDocument::new(vec![Facility {
            facility_id: "f-1".to_string(),
            template_id: "block-indicator".to_string(),
            name: "Block 5".to_string(),
            slot_bindings,
            block_signals: None,
            panel: None,
        }]);

        let manifest = LayoutManifest::new(
            "layout".to_string(),
            "2026-07-03T00:00:00Z".to_string(),
            "2026-07-03T00:00:00Z".to_string(),
        );
        let data = LayoutDirectoryWriteData {
            manifest,
            node_snapshots: Vec::new(),
            bowties: LayoutFile::default(),
            pending_changes: Vec::new(),
            cdi_files: Vec::new(),
            channels,
            facilities,
        };
        save_capture(&layout_dir, &data).unwrap();

        let loaded = read_capture(&layout_dir).unwrap();
        // Dangling binding removed from the in-memory facility.
        let out_bindings = &loaded.facilities.facilities[0].slot_bindings["lamps"];
        assert!(out_bindings.is_empty(), "dangling output binding was not cleared: {:?}", out_bindings);
        // Valid binding preserved.
        assert_eq!(
            loaded.facilities.facilities[0].panel.as_ref().unwrap().entries[0].block_id,
            "ch-real"
        );
        // Warning surfaced to the caller.
        assert_eq!(loaded.load_warnings.len(), 1);
        assert!(loaded.load_warnings[0].contains("Block 5"));
        assert!(loaded.load_warnings[0].contains("ch-ghost"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn read_capture_reports_no_warnings_on_a_clean_layout() {
        let root = fresh_dir("bowties_clean_read_no_warnings");
        let layout_dir = root.join("my-layout");
        seed_layout(&layout_dir, vec![]);

        let loaded = read_capture(&layout_dir).unwrap();
        assert!(loaded.load_warnings.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }
}
