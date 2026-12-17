// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an output file may go when its folder is read-only (M6-04 review): an export asks with
//! a save dialog, a loop pack and a batch ask too. The decisions are pure; the one
//! probe that touches the disk is `is_writable`.

use std::path::Path;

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

/// A batch whose existing folder takes no new files asks for another folder.
pub fn batch_needs_folder(explicit: bool, dir_exists: bool, dir_writable: bool) -> bool {
    // A folder the user picked is reported, not second-guessed with a dialog.
    !explicit && dir_exists && !dir_writable
}

/// A loop pack whose folder is not writable asks where to save (same rule as an export).
pub fn pack_needs_dialog(dir_writable: bool) -> bool {
    export_needs_dialog(dir_writable)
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
    fn batch_and_pack_ask_only_for_an_unwritable_folder() {
        assert!(batch_needs_folder(false, true, false));
        assert!(!batch_needs_folder(false, true, true));
        assert!(!batch_needs_folder(false, false, false));
        assert!(!batch_needs_folder(true, true, false));
        assert!(pack_needs_dialog(false));
        assert!(!pack_needs_dialog(true));
    }

    #[cfg(unix)]
    #[test]
    fn read_only_folder_is_not_writable() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        std::fs::set_permissions(d.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        // Root ignores the mode bits: skip the assertion there.
        let root = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(d.path().join("x"))
            .is_ok();
        if !root {
            assert!(!is_writable(d.path()));
        }
        std::fs::set_permissions(d.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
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
