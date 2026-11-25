// SPDX-License-Identifier: GPL-3.0-or-later
//! The Open dialog. `rfd` reports a portal failure as "no file" (it only logs), so the
//! portal is used only when it can work (`libdbus` loadable, a session bus); otherwise
//! `zenity` or `kdialog` is run, and with none of them the user gets a message.

use std::path::{Path, PathBuf};
use std::process::Command;

/// `Ok(None)` = cancelled; `Err` = no dialog could be shown (text for the status line).
pub type Picked = Result<Option<PathBuf>, String>;

const NO_DIALOG: &str = "No file dialog: install xdg-desktop-portal (with libdbus), zenity or \
                         kdialog. Drop a file on the window instead.";

/// Shows the dialog and blocks until it closes (call from a helper thread).
pub fn pick_file() -> Picked {
    let env: Vec<_> = std::env::vars().collect();
    // Only Linux needs the portal check; elsewhere rfd uses the native dialog.
    if !cfg!(target_os = "linux") || portal_usable(&env, Path::new("/")) {
        return Ok(rfd::FileDialog::new().pick_file());
    }
    for (prog, args) in [
        ("zenity", &["--file-selection", "--title=Open"][..]),
        (
            "kdialog",
            &["--getopenfilename", ".", "--title", "Open"][..],
        ),
    ] {
        match run(prog, args) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{prog}: {e}")),
            Ok(r) => return r,
        }
    }
    Err(NO_DIALOG.into())
}

fn run(prog: &str, args: &[&str]) -> std::io::Result<Picked> {
    let out = Command::new(prog).args(args).output()?;
    Ok(match out.status.code() {
        Some(0) => {
            let s = String::from_utf8_lossy(&out.stdout);
            Ok(Some(PathBuf::from(s.trim_end_matches('\n'))).filter(|p| !p.as_os_str().is_empty()))
        }
        Some(1) => Ok(None), // both tools: 1 = cancelled
        c => Err(format!("{prog} failed ({c:?})")),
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
