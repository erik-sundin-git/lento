// SPDX-License-Identifier: GPL-3.0-or-later
//! The Open dialog. `rfd` reports a portal failure as "no file" (it only logs), so the
//! portal is used only when it can work (`libdbus` loadable, a session bus); otherwise
//! `zenity` or `kdialog` is run, and with none of them the user gets a message.

use std::path::{Path, PathBuf};
use std::process::Command;

/// `Ok(None)` = cancelled; `Err` = no dialog could be shown (text for the status line).
pub type Picked = Result<Option<PathBuf>, String>;

fn tr(id: &str) -> String {
    crate::i18n::tr(id)
}

fn no_dialog() -> String {
    tr!("dialog-no-dialog")
}

/// A named file-type choice in the dialog; an "All files" choice is always added.
pub struct Filter {
    /// Fluent id of the filter's name.
    pub name_id: &'static str,
    pub exts: &'static [&'static str],
}

/// Audio files the decoder opens (Symphonia's formats; others may still open via "All files").
pub const AUDIO: Filter = Filter {
    name_id: "dialog-audio-files",
    exts: &[
        // What lento-decode's Symphonia features open (crates/decode/Cargo.toml), video
        // containers included for their audio track (S17).
        "wav", "flac", "mp3", "ogg", "oga", "opus", "m4a", "mp4", "mov", "aac", "aif", "aiff",
        "mka", "mkv", "webm",
    ],
};

/// Playlist files.
pub const PLAYLIST: Filter = Filter {
    name_id: "dialog-playlists",
    exts: &["m3u", "m3u8"],
};

/// Shows the dialog and blocks until it closes (call from a helper thread).
pub fn pick_file() -> Picked {
    pick_one(&AUDIO)
}

/// One file, with `filter` plus "All files".
pub fn pick_one(filter: &Filter) -> Picked {
    pick_many_with(filter, false).map(|v| v.into_iter().next())
}

/// Several files in the order chosen (empty = cancelled).
pub fn pick_many(filter: &Filter) -> Result<Vec<PathBuf>, String> {
    pick_many_with(filter, true)
}

/// zenity `--file-filter` arguments: the type, then everything.
fn zenity_filters(f: &Filter) -> Vec<String> {
    let globs: Vec<String> = f
        .exts
        .iter()
        .map(|e| format!("*.{e} *.{}", e.to_uppercase()))
        .collect();
    vec![
        format!("--file-filter={} | {}", tr(f.name_id), globs.join(" ")),
        format!("--file-filter={} | *", tr!("dialog-all-files")),
    ]
}

/// kdialog filter text: `globs|Name` lines, then everything.
fn kdialog_filter(f: &Filter) -> String {
    let globs: Vec<String> = f
        .exts
        .iter()
        .map(|e| format!("*.{e} *.{}", e.to_uppercase()))
        .collect();
    format!(
        "{}|{}\n*|{}",
        globs.join(" "),
        tr(f.name_id),
        tr!("dialog-all-files")
    )
}

fn pick_many_with(filter: &Filter, multi: bool) -> Result<Vec<PathBuf>, String> {
    let env: Vec<_> = std::env::vars().collect();
    if !cfg!(target_os = "linux") || portal_usable(&env, Path::new("/")) {
        let d = rfd::FileDialog::new()
            .add_filter(tr(filter.name_id), filter.exts)
            .add_filter(tr!("dialog-all-files"), &["*"]);
        return Ok(if multi {
            d.pick_files().unwrap_or_default()
        } else {
            d.pick_file().into_iter().collect()
        });
    }
    let mut zen: Vec<String> = vec![
        "--file-selection".into(),
        format!("--title={}", tr!("dialog-open")),
    ];
    zen.extend(zenity_filters(filter));
    let mut kde: Vec<String> = vec!["--getopenfilename".into(), ".".into()];
    kde.push(kdialog_filter(filter));
    kde.extend(["--title".into(), tr!("dialog-open")]);
    if multi {
        // Zenity separates by `|` by default; a newline cannot be in a path we care about.
        zen.extend(["--multiple".into(), "--separator=\n".into()]);
        kde[0] = "--getopenfilename".into();
        kde.extend(["--multiple".into(), "--separate-output".into()]);
    }
    for (prog, args) in [("zenity", zen), ("kdialog", kde)] {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match run_many(prog, &args) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{prog}: {e}")),
            Ok(r) => return r,
        }
    }
    Err(no_dialog())
}

/// The same dialog to choose where to save (a playlist, M4-20).
pub fn pick_save() -> Picked {
    pick(
        "playlist.m3u8",
        Some((tr!("dialog-playlist"), &["m3u8", "m3u"])),
    )
}

/// The same dialog to choose where to save one file with a suggested name (an export whose
/// folder is read-only).
pub fn pick_save_as(file_name: &str) -> Picked {
    pick(file_name, None)
}

/// The same dialog to choose a folder (the export destination, M4-26).
pub fn pick_folder() -> Picked {
    let env: Vec<_> = std::env::vars().collect();
    if !cfg!(target_os = "linux") || portal_usable(&env, Path::new("/")) {
        return Ok(rfd::FileDialog::new().pick_folder());
    }
    let title = tr!("dialog-folder");
    let zen = [
        "--file-selection",
        "--directory",
        &format!("--title={title}"),
    ];
    let kde = ["--getexistingdirectory", ".", "--title", &title];
    for (prog, args) in [("zenity", &zen[..]), ("kdialog", &kde[..])] {
        match run(prog, args) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{prog}: {e}")),
            Ok(r) => return r,
        }
    }
    Err(no_dialog())
}

fn pick(file_name: &str, filter: Option<(String, &[&str])>) -> Picked {
    let env: Vec<_> = std::env::vars().collect();
    // Only Linux needs the portal check; elsewhere rfd uses the native dialog.
    if !cfg!(target_os = "linux") || portal_usable(&env, Path::new("/")) {
        let mut d = rfd::FileDialog::new().set_file_name(file_name);
        if let Some((name, exts)) = filter {
            d = d.add_filter(name, exts);
        }
        return Ok(d.save_file());
    }
    let name = format!("--filename={file_name}");
    let zen = ["--file-selection", "--save", "--confirm-overwrite", &name];
    let title = tr!("dialog-save");
    let kde = ["--getsavefilename", ".", "--title", &title];
    for (prog, args) in [("zenity", &zen[..]), ("kdialog", &kde[..])] {
        match run(prog, args) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{prog}: {e}")),
            Ok(r) => return r,
        }
    }
    Err(no_dialog())
}

fn run(prog: &str, args: &[&str]) -> std::io::Result<Picked> {
    Ok(run_many(prog, args)?.map(|v| v.into_iter().next()))
}

/// One path per output line (`Ok(vec![])` = cancelled).
fn run_many(prog: &str, args: &[&str]) -> std::io::Result<Result<Vec<PathBuf>, String>> {
    let out = Command::new(prog).args(args).output()?;
    Ok(match out.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .collect()),
        Some(1) => Ok(Vec::new()), // both tools: 1 = cancelled
        c => Err(tr!("dialog-failed", "prog" => prog, "code" => format!("{c:?}"))),
    })
}

/// A session bus is reachable and `libdbus-1.so` can be loaded (`rfd` dlopens it, so on
/// NixOS it must be on `LD_LIBRARY_PATH`). `root` is `/` (a parameter for tests).
fn portal_usable(env: &[(String, String)], root: &Path) -> bool {
    let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let bus = get("DBUS_SESSION_BUS_ADDRESS").is_some()
        || get("XDG_RUNTIME_DIR").is_some_and(|d| Path::new(d).join("bus").exists());
    let mut dirs: Vec<PathBuf> = get("LD_LIBRARY_PATH")
        .unwrap_or("")
        .split(':')
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .collect();
    for d in [
        "usr/lib",
        "usr/lib64",
        "lib",
        "lib64",
        "usr/lib/x86_64-linux-gnu",
        "usr/lib/aarch64-linux-gnu",
    ] {
        dirs.push(root.join(d));
    }
    let has_lib = dirs.iter().any(|d| {
        std::fs::read_dir(d).is_ok_and(|rd| {
            rd.flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("libdbus-1.so"))
        })
    });
    bus && has_lib
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(a, b)| ((*a).to_string(), (*b).to_string()))
            .collect()
    }

    #[test]
    fn portal_needs_bus_and_libdbus() {
        let d = tempfile::tempdir().unwrap();
        let lib = d.path().to_str().unwrap();
        let bus = ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/x");
        assert!(!portal_usable(
            &env(&[bus, ("LD_LIBRARY_PATH", lib)]),
            d.path()
        ));
        std::fs::write(d.path().join("libdbus-1.so.3"), b"").unwrap();
        assert!(portal_usable(
            &env(&[bus, ("LD_LIBRARY_PATH", lib)]),
            d.path()
        ));
        assert!(!portal_usable(&env(&[("LD_LIBRARY_PATH", lib)]), d.path()));
    }

    #[test]
    fn filters_list_types_then_everything() {
        let z = zenity_filters(&PLAYLIST);
        assert_eq!(z[0], "--file-filter=Playlists | *.m3u *.M3U *.m3u8 *.M3U8");
        assert_eq!(z[1], "--file-filter=All files | *");
        assert!(kdialog_filter(&PLAYLIST).ends_with("|Playlists\n*|All files"));
        assert!(AUDIO.exts.contains(&"flac") && AUDIO.exts.contains(&"mp3"));
    }

    #[test]
    fn many_paths_keep_order_and_cancel_is_empty() {
        assert_eq!(
            run_many("sh", &["-c", "printf '/b\\n/a\\n'"]).unwrap(),
            Ok(vec!["/b".into(), "/a".into()])
        );
        assert_eq!(run_many("sh", &["-c", "exit 1"]).unwrap(), Ok(vec![]));
    }

    #[test]
    fn exit_codes() {
        assert_eq!(
            run("sh", &["-c", "echo /a/b"]).unwrap(),
            Ok(Some("/a/b".into()))
        );
        assert_eq!(run("sh", &["-c", "exit 1"]).unwrap(), Ok(None));
        assert!(run("sh", &["-c", "exit 5"]).unwrap().is_err());
        assert!(run("no-such-dialog-tool", &[]).is_err());
    }
}
