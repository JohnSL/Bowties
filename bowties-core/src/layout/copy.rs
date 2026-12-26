//! Copying a whole layout folder to a new location (Save As).

use std::path::{Component, Path, PathBuf};

use super::io::{serialize_yaml, MANIFEST_FILE};
use super::journal::{self, MARKER_FILE, RESTORE_DIR};
use super::manifest::LayoutManifest;
use super::read_manifest;

/// Root entries that belong to version control or to the save journal, not to
/// the layout itself.
const EXCLUDED_ROOT_ENTRIES: [&str; 3] = [".git", MARKER_FILE, RESTORE_DIR];

/// Copy the layout folder at `source` to `target` and return the copy's
/// `layoutId`, which is the target folder name.
///
/// Everything in the folder is copied, including files Bowties does not know
/// about, except [`EXCLUDED_ROOT_ENTRIES`]. `target` must not exist yet or be
/// an empty folder, and must be neither `source` nor inside it. An interrupted
/// save on `source` is rolled back first (ADR-0006); `source` is otherwise left
/// unchanged. A copy that fails part-way removes what it created.
pub fn copy_layout(source: &Path, target: &Path) -> Result<String, String> {
    if !source.join(MANIFEST_FILE).is_file() {
        return Err(format!("{} is not a layout folder.", source.display()));
    }
    let target = std::path::absolute(target)
        .map_err(|e| format!("Cannot resolve folder {}: {}", target.display(), e))?;
    let layout_id = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{} does not name a folder.", target.display()))?
        .to_string();
    check_target(source, &target)?;

    // Journal markers hold absolute paths, so recovery must happen in place
    // before anything is copied.
    journal::recover_if_needed(source)?;
    let mut manifest = read_manifest(source)?;
    manifest.layout_id = layout_id;

    // The topmost folder this copy will have to create; `None` when `target`
    // is an existing empty folder.
    let created = target.ancestors().take_while(|p| !p.exists()).last();
    if let Err(error) = copy_contents(source, &target, &manifest) {
        remove_partial_copy(&target, created);
        return Err(error);
    }
    Ok(manifest.layout_id)
}

/// Reject a `target` that overlaps `source` or already holds something.
fn check_target(source: &Path, target: &Path) -> Result<(), String> {
    let source_key = comparison_key(source)?;
    let target_key = comparison_key(target)?;
    if target_key == source_key {
        return Err("The new folder is the same folder as the current layout.".to_string());
    }
    if target_key.starts_with(&source_key) {
        return Err("The new folder cannot be inside the current layout folder.".to_string());
    }
    if target.is_file() {
        return Err(format!(
            "{} is a file. Choose a new or empty folder.",
            target.display()
        ));
    }
    if target.is_dir() {
        let mut entries = std::fs::read_dir(target)
            .map_err(|e| format!("Cannot read folder {}: {}", target.display(), e))?;
        if entries.next().is_some() {
            return Err(format!(
                "Folder {} is not empty. Choose a new or empty folder.",
                target.display()
            ));
        }
    }
    Ok(())
}

/// The components of `path` in a form where two spellings of one folder
/// compare equal. Existing parts are resolved on disk (links, short names,
/// `..`); parts that do not exist yet are kept as written. Case is ignored on
/// platforms whose file systems usually ignore it.
fn comparison_key(path: &Path) -> Result<Vec<String>, String> {
    let absolute = std::path::absolute(path)
        .map_err(|e| format!("Cannot resolve folder {}: {}", path.display(), e))?;
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Normal(name) => {
                resolved.push(name);
                if let Ok(on_disk) = resolved.canonicalize() {
                    resolved = on_disk;
                }
            }
            Component::Prefix(_) | Component::RootDir => resolved.push(component),
        }
    }
    let ignore_case = cfg!(any(windows, target_os = "macos"));
    Ok(resolved
        .components()
        .map(|c| {
            let text = c.as_os_str().to_string_lossy();
            if ignore_case {
                text.to_lowercase()
            } else {
                text.into_owned()
            }
        })
        .collect())
}

fn copy_contents(source: &Path, target: &Path, manifest: &LayoutManifest) -> Result<(), String> {
    copy_dir(source, target, &EXCLUDED_ROOT_ENTRIES)?;
    // Written directly, not journaled: the copy is not a layout anyone reads
    // yet, and a failed copy is removed as a whole.
    let manifest_path = target.join(MANIFEST_FILE);
    std::fs::write(&manifest_path, serialize_yaml(manifest)?)
        .map_err(|e| format!("Cannot write {}: {}", manifest_path.display(), e))
}

/// Best-effort removal of a failed copy. A `target` that existed beforehand
/// was empty, so everything in it is ours; the folder itself stays.
fn remove_partial_copy(target: &Path, created: Option<&Path>) {
    let Some(created) = created else {
        for path in std::fs::read_dir(target).into_iter().flatten().flatten().map(|e| e.path()) {
            let _ = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
        }
        return;
    };
    let _ = std::fs::remove_dir_all(target);
    // Parents made on the way are removed only while they are empty.
    for parent in target.ancestors().skip(1).take_while(|p| p.starts_with(created)) {
        let _ = std::fs::remove_dir(parent);
    }
}

fn copy_dir(source: &Path, target: &Path, excluded: &[&str]) -> Result<(), String> {
    std::fs::create_dir_all(target)
        .map_err(|e| format!("Cannot create folder {}: {}", target.display(), e))?;
    let read_error = |e| format!("Cannot read folder {}: {}", source.display(), e);
    for entry in std::fs::read_dir(source).map_err(read_error)? {
        let entry = entry.map_err(read_error)?;
        let name = entry.file_name();
        if excluded.iter().any(|x| name.eq_ignore_ascii_case(x)) {
            continue;
        }
        let from = entry.path();
        let to = target.join(&name);
        if from.is_dir() {
            copy_dir(&from, &to, &[])?;
        } else {
            std::fs::copy(&from, &to)
                .map_err(|e| format!("Cannot copy {}: {}", from.display(), e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::io::{LayoutDirectoryWriteData, MANIFEST_FILE};
    use crate::layout::journal::{FAIL_MID_WRITES, MARKER_FILE, RESTORE_DIR};
    use crate::layout::{read_capture, read_manifest, save_capture};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn fresh_dir(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("bowties_copy_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn layout_data(last_saved_at: &str) -> LayoutDirectoryWriteData {
        LayoutDirectoryWriteData {
            manifest: LayoutManifest::new(
                "original".to_string(),
                "2026-05-23T00:00:00Z".to_string(),
                last_saved_at.to_string(),
            ),
            node_snapshots: Vec::new(),
            bowties: Default::default(),
            pending_changes: Vec::new(),
            cdi_files: Vec::new(),
            channels: Default::default(),
            facilities: Default::default(),
        }
    }

    fn seed_layout(dir: &Path) {
        save_capture(dir, &layout_data("2026-05-23T00:00:00Z")).unwrap();
    }

    fn put(path: PathBuf, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    /// Every file and directory under `root`, with file contents.
    fn tree(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut out = BTreeMap::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let key = path.strip_prefix(root).unwrap().to_path_buf();
                if path.is_dir() {
                    out.insert(key, None);
                    pending.push(path);
                } else {
                    out.insert(key, Some(std::fs::read(&path).unwrap()));
                }
            }
        }
        out
    }

    #[test]
    fn copy_recovers_the_source_then_copies_everything_but_vcs_and_journal_state() {
        let root = fresh_dir("full");
        let source = root.join("original");
        let target = root.join("renamed");
        seed_layout(&source);
        put(source.join("notes.txt"), "mine");
        put(source.join("photos/deep/yard.bin"), "pixels");
        std::fs::create_dir_all(source.join("empty-folder")).unwrap();
        let before = tree(&source);

        // An interrupted save leaves a marker, backups and a half-written file.
        FAIL_MID_WRITES.with(|c| c.set(true));
        let interrupted = save_capture(&source, &layout_data("2026-12-01T00:00:00Z"));
        FAIL_MID_WRITES.with(|c| c.set(false));
        assert!(interrupted.is_err());
        assert!(source.join(MARKER_FILE).is_file());
        put(source.join(".git/HEAD"), "ref");

        let layout_id = copy_layout(&source, &target).unwrap();

        assert_eq!(layout_id, "renamed");
        let mut source_after = tree(&source);
        source_after.retain(|path, _| !path.starts_with(".git"));
        assert_eq!(source_after, before, "source is only recovered");

        for excluded in [".git", MARKER_FILE, RESTORE_DIR] {
            assert!(!target.join(excluded).exists(), "{excluded} was copied");
        }
        let mut copied = tree(&target);
        let mut expected = before;
        copied.remove(Path::new(MANIFEST_FILE));
        expected.remove(Path::new(MANIFEST_FILE));
        assert_eq!(copied, expected);

        let manifest = read_manifest(&target).unwrap();
        assert_eq!(manifest.layout_id, "renamed");
        assert_eq!(manifest.last_saved_at, "2026-05-23T00:00:00Z");
        read_capture(&target).unwrap();

        let _ = std::fs::remove_dir_all(&root);
    }

    fn assert_refused(root: &Path, source: &Path, target: &Path, expected: &str) {
        let before = tree(root);
        let err = copy_layout(source, target).unwrap_err();
        assert!(err.contains(expected), "expected '{expected}', got: {err}");
        assert_eq!(tree(root), before, "a refusal touches nothing");
    }

    #[test]
    fn copy_refuses_a_source_that_is_not_a_layout_folder() {
        let root = fresh_dir("not_layout");
        put(root.join("plain/readme.txt"), "hi");
        put(root.join("a-file"), "hi");
        for source in ["plain", "missing", "a-file"] {
            assert_refused(&root, &root.join(source), &root.join("out"), "is not a layout folder");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_refuses_a_target_that_is_the_source_or_inside_it() {
        let root = fresh_dir("overlap");
        let source = root.join("original");
        seed_layout(&source);
        std::fs::create_dir_all(source.join("sub")).unwrap();

        let mut same = vec![source.clone(), source.join("."), source.join("sub").join("..")];
        let mut inside = vec![source.join("copy"), source.join("sub"), source.join("new/deeper")];
        inside.push(root.join("elsewhere").join("..").join("original").join("copy"));
        if cfg!(any(windows, target_os = "macos")) {
            same.push(root.join("ORIGINAL"));
            inside.push(root.join("Original").join("copy"));
        }
        for target in same {
            assert_refused(&root, &source, &target, "same folder");
        }
        for target in inside {
            assert_refused(&root, &source, &target, "inside the current layout");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_refuses_a_non_empty_target_or_a_file_and_accepts_an_empty_folder() {
        let root = fresh_dir("target_kind");
        let source = root.join("original");
        seed_layout(&source);
        put(root.join("busy/theirs.txt"), "keep");
        put(root.join("a-file"), "keep");
        std::fs::create_dir_all(root.join("empty")).unwrap();

        assert_refused(&root, &source, &root.join("busy"), "is not empty");
        assert_refused(&root, &source, &root.join("a-file"), "is a file");
        assert_eq!(copy_layout(&source, &root.join("empty")).unwrap(), "empty");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// Holds a source file open without sharing so that copying it fails.
    #[cfg(windows)]
    #[test]
    fn a_copy_that_fails_part_way_removes_only_what_it_created() {
        use std::os::windows::fs::OpenOptionsExt;

        let root = fresh_dir("part_way");
        let source = root.join("original");
        seed_layout(&source);
        put(source.join("zz/locked.bin"), "held");
        std::fs::create_dir_all(root.join("empty")).unwrap();
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(source.join("zz/locked.bin"))
            .unwrap();

        for target in ["empty", "new/nested/copy"] {
            let err = copy_layout(&source, &root.join(target)).unwrap_err();
            assert!(err.contains("locked.bin"), "{err}");
        }

        assert!(root.join("empty").is_dir(), "a folder that existed is kept");
        assert_eq!(std::fs::read_dir(root.join("empty")).unwrap().count(), 0);
        assert!(!root.join("new").exists());

        drop(lock);
        let _ = std::fs::remove_dir_all(&root);
    }
}
