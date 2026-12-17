// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an output file may go when its folder is read-only (M6-04 review): an export asks with
//! a save dialog, a loop pack falls back to the session store. The decisions are pure; the one
//! probe that touches the disk is `is_writable`.

use std::path::{Path, PathBuf};

/// Whether `dir` takes new files: it exists as a folder and a probe file could be created.
pub fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".lento-write-test-{}", std::process::id()));
    let ok = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok();
    if ok {
        let _ = std::fs::remove_file(&probe);
    }
    ok
}

/// The folder a path would be written into (the current folder for a bare file name).
pub fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}

/// An export whose folder is not writable asks where to save instead of failing.
pub fn export_needs_dialog(dir_writable: bool) -> bool {
    !dir_writable
}

/// Where a loop pack goes: `wanted` when its folder is writable, else the file name inside
/// `fallback_dir` (the session store). The flag says the fallback was used.
pub fn pack_target(
    wanted: &Path,
    dir_writable: bool,
    fallback_dir: Option<&Path>,
) -> (PathBuf, bool) {
    match (dir_writable, fallback_dir, wanted.file_name()) {
        (false, Some(dir), Some(name)) => (dir.join(name), true),
        _ => (wanted.to_path_buf(), false),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn export_asks_only_when_the_folder_is_not_writable() {
        assert!(!export_needs_dialog(true));
        assert!(export_needs_dialog(false));
    }

    #[test]
    fn pack_falls_back_to_the_store_only_when_not_writable() {
        let want = Path::new("/ro/song.loops.json");
        let store = Path::new("/data/sessions");
        assert_eq!(
            pack_target(want, true, Some(store)),
            (want.to_path_buf(), false)
        );
        assert_eq!(
            pack_target(want, false, Some(store)),
            (PathBuf::from("/data/sessions/song.loops.json"), true)
        );
        // No store known: keep the wanted path and let the write report the error.
        assert_eq!(pack_target(want, false, None), (want.to_path_buf(), false));
    }

    #[test]
    fn probe_sees_a_real_folder_and_a_missing_one() {
        let d = tempfile::tempdir().unwrap();
        assert!(is_writable(d.path()));
        assert!(!is_writable(&d.path().join("missing")));
        assert_eq!(parent_dir(Path::new("a.wav")), Path::new("."));
        assert_eq!(parent_dir(Path::new("/m/a.wav")), Path::new("/m"));
    }
}
