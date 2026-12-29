// SPDX-License-Identifier: GPL-3.0-or-later
//! Q1 smoke tests: the window loads headless, the bridge property round-trips, and a QML
//! root that fails to load gives a non-zero exit code.

use crate::harness::run_app;

#[test]
fn window_loads_headless_and_bridge_property_round_trips() {
    let out = run_app(&["--smoke"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "smoke run failed (3 = property mismatch, 4 = no frames); stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn missing_qml_root_exits_non_zero() {
    let out = run_app(&["--qml", "qrc:/qt/qml/org/lento/app/qml/DoesNotExist.qml"]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn window_with_playlist_has_no_binding_loops() {
    // A nonempty playlist name exercises the delete confirmation's implicit size.
    let dir = std::env::temp_dir().join(format!("lento-smoke-playlists-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create playlist directory");
    std::fs::write(dir.join("Practice.m3u8"), "practice.wav\n").expect("seed playlist");
    let out = crate::harness::run_app_env(
        &["--smoke"],
        &[
            ("LENTO_PLAYLIST_DIR", dir.as_os_str()),
            ("QT_QUICK_CONTROLS_STYLE", "Fusion".as_ref()),
        ],
    );
    let log = crate::harness::text(&out);
    assert!(out.status.success(), "{log}");
    assert!(!log.contains("Binding loop detected"), "{log}");
}
