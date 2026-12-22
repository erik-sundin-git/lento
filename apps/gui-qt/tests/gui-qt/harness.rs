// SPDX-License-Identifier: GPL-3.0-or-later
//! Start `lento-gui-qt` headless with arguments, collect its output, enforce a timeout.
//! Platform: `offscreen` by default; `LENTO_QT_TEST_PLATFORM=xcb` runs under Xvfb (CI).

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
    run_app_env(args, &[])
}

/// The dev shell's test fontconfig includes the machine's `/etc/fonts/conf.d`, which turns
/// subpixel (RGB) text on some machines (Ubuntu CI runners) and not on others, so the goldens
/// differed. Wrap it in a config that forces grayscale antialiasing; written once per process.
fn grayscale_fontconfig(base: &std::path::Path) -> std::path::PathBuf {
    static FILE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    FILE.get_or_init(|| {
        let path =
            std::env::temp_dir().join(format!("lento-qt-test-fonts-{}.conf", std::process::id()));
        let conf = format!(
            "<?xml version=\"1.0\"?>\n<!DOCTYPE fontconfig SYSTEM \"fonts.dtd\">\n<fontconfig>\n\
             <include ignore_missing=\"no\">{}</include>\n\
             <match target=\"font\">\n\
             <edit name=\"rgba\" mode=\"assign\"><const>none</const></edit>\n\
             <edit name=\"antialias\" mode=\"assign\"><bool>true</bool></edit>\n\
             <edit name=\"lcdfilter\" mode=\"assign\"><const>lcdnone</const></edit>\n\
             </match>\n</fontconfig>\n",
            base.display()
        );
        std::fs::write(&path, conf).expect("write test fontconfig");
        path
    })
    .clone()
}

/// [`run_app`] with extra environment variables. Without `LENTO_SESSION_DIR` and
/// `LENTO_PLAYLIST_DIR` in `env` the app gets empty temp directories, never the user's own.
pub fn run_app_env(args: &[&str], env: &[(&str, &std::ffi::OsStr)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lento-gui-qt"));
    cmd.args(args);
    for v in SESSION_ENV {
        cmd.env_remove(v);
    }
    let platform = std::env::var("LENTO_QT_TEST_PLATFORM").unwrap_or_else(|_| "offscreen".into());
    if platform == "offscreen" {
        cmd.env_remove("DISPLAY");
    }
    // A fresh config file per run: the app saves panel widths, and a later run must not see them.
    static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let config = std::env::temp_dir().join(format!(
        "lento-gui-qt-test-config-{}-{n}.toml",
        std::process::id()
    ));
    cmd.env("LENTO_CONFIG", config);
    let data =
        std::env::temp_dir().join(format!("lento-gui-qt-test-data-{}-{n}", std::process::id()));
    cmd.env("LENTO_SESSION_DIR", data.join("sessions"))
        .env("LENTO_PLAYLIST_DIR", data.join("playlists"));
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.env("QT_QPA_PLATFORM", platform)
        .env("QT_QPA_PLATFORMTHEME", "")
        .env("QT_FORCE_STDERR_LOGGING", "1")
        .env("LENTO_QT_NO_AUDIO", "1")
        .env("QML_DISABLE_DISTANCEFIELD", "1")
        .env(
            "XDG_CONFIG_HOME",
            std::env::temp_dir().join("lento-gui-qt-test-config"),
        );
    if let Some(v) = std::env::var_os("LENTO_QT_TEST_FONTCONFIG") {
        cmd.env(
            "FONTCONFIG_FILE",
            grayscale_fontconfig(std::path::Path::new(&v)),
        );
    }
    for (from, to) in [("LENTO_QT_TEST_EGL_VENDOR", "MESA_EGL_VENDOR")] {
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

/// True when tests run on a real (Xvfb) X platform: the RHI path the snapshots need.
pub fn is_xcb() -> bool {
    std::env::var("LENTO_QT_TEST_PLATFORM").is_ok_and(|p| p == "xcb")
}

/// Stdout and stderr of `out`, lossily decoded and joined.
pub fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}
