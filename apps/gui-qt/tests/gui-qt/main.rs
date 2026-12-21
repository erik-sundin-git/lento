// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `lento-gui-qt`: the binary runs as a child process (Qt wants its
//! application object on the main thread), headless.
//!
//! Platform: `offscreen` by default, so `cargo xtask check` opens no window on a desktop. The
//! Qt CI job runs under Xvfb with `LENTO_QT_TEST_PLATFORM=xcb` and lavapipe (the RHI path the
//! snapshots need, spike S5).

// Links the library, and with it the cxx-qt C++ objects the test binary must resolve.
use lento_gui_qt as _;

mod smoke;
mod tr_style;

use std::process::{Command, Output};
use std::time::{Duration, Instant};

/// Desktop-session variables that change style, palette, font or scale (spike S5).
const SESSION_ENV: &[&str] = &[
    "WAYLAND_DISPLAY",
    "QT_QPA_PLATFORMTHEME",
    "QT_STYLE_OVERRIDE",
    "QT_QUICK_CONTROLS_STYLE",
    "QT_SCALE_FACTOR",
    "QT_SCREEN_SCALE_FACTORS",
    "QT_FONT_DPI",
    "QT_ENABLE_HIGHDPI_SCALING",
    "QT_AUTO_SCREEN_SCALE_FACTOR",
    "XDG_CURRENT_DESKTOP",
    "DESKTOP_SESSION",
    "KDE_FULL_SESSION",
    "GTK_THEME",
    "XDG_CONFIG_DIRS",
];

/// Run `lento-gui-qt` with `args`, headless, with the session theme cleared; kill it after 60 s.
pub fn run_app(args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lento-gui-qt"));
    cmd.args(args);
    for v in SESSION_ENV {
        cmd.env_remove(v);
    }
    let platform = std::env::var("LENTO_QT_TEST_PLATFORM").unwrap_or_else(|_| "offscreen".into());
    if platform == "offscreen" {
        cmd.env_remove("DISPLAY");
    }
    cmd.env("QT_QPA_PLATFORM", platform)
        .env("QT_QPA_PLATFORMTHEME", "")
        .env("QT_FORCE_STDERR_LOGGING", "1")
        .env(
            "XDG_CONFIG_HOME",
            std::env::temp_dir().join("lento-gui-qt-test-config"),
        );
    for (from, to) in [
        ("LENTO_QT_TEST_FONTCONFIG", "FONTCONFIG_FILE"),
        ("LENTO_QT_TEST_EGL_VENDOR", "MESA_EGL_VENDOR"),
    ] {
        if let Some(v) = std::env::var_os(from) {
            cmd.env(to, v);
        }
    }
    let child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("start lento-gui-qt");
    // Kill after 60 s from a watchdog thread while `wait_with_output` drains both pipes, so a
    // chatty child can never block on a full pipe.
    let pid = child.id();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watchdog = {
        let done = done.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                if start.elapsed() > Duration::from_secs(60) {
                    let _ = std::process::Command::new("kill")
                        .arg("-9")
                        .arg(pid.to_string())
                        .status();
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        })
    };
    let out = child.wait_with_output().expect("collect output");
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = watchdog.join();
    out
}
