// SPDX-License-Identifier: GPL-3.0-or-later
//! `lento-gui-qt`: the Qt 6 / QML desktop GUI (ADR 0012). The binary is `src/main.rs`; the code
//! lives in this library so the integration tests link the same C++ objects (cxx-qt-build links
//! its initializers into every target of the package).

pub mod bridge;
pub mod errtext;
pub mod export;
pub mod files;
pub mod json;
pub mod keys;
pub mod keys_help;
pub mod loops;
pub mod mix;
pub mod player;
pub mod playlist;
pub mod settings;
pub mod stems;
pub mod style;
pub mod tick;
pub mod tr;
pub mod trainer;
pub mod wave;
pub mod wave_input;
pub mod worker;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QQuickStyle, QString, QUrl};

/// The root QML file, compiled into the binary by `build.rs`.
pub const MAIN_QML: &str = "qrc:/qt/qml/org/lento/app/qml/Main.qml";

/// Exit code when the QML root fails to load.
pub const EXIT_QML_LOAD_FAILED: i32 = 2;

/// Run the Qt Quick Test cases (`tst_*.qml`) in `dir` and return the number of failures (tests
/// only; the hidden `--qmltest <dir> [qttest args]` flag). Qt makes its own application object.
pub fn run_qmltest(dir: &str, extra: &[String]) -> i32 {
    use std::ffi::CString;
    unsafe extern "C" {
        fn lento_qmltest(
            argc: i32,
            argv: *mut *mut std::ffi::c_char,
            dir: *const std::ffi::c_char,
        ) -> i32;
    }
    let mut owned: Vec<CString> = vec![c"lento-gui-qt".to_owned()];
    owned.extend(extra.iter().filter_map(|a| CString::new(a.as_str()).ok()));
    let mut argv: Vec<*mut std::ffi::c_char> =
        owned.iter().map(|a| a.as_ptr().cast_mut()).collect();
    argv.push(std::ptr::null_mut());
    let Ok(dir) = CString::new(dir) else {
        return EXIT_QML_LOAD_FAILED;
    };
    let argc = i32::try_from(owned.len()).unwrap_or(1);
    // SAFETY: `argv` is a null-terminated array of `argc` valid C strings that outlive the call;
    // `dir` is a valid C string; Qt copies what it keeps.
    unsafe { lento_qmltest(argc, argv.as_mut_ptr(), dir.as_ptr()) }
}

/// Start Qt, load the QML root at `url` and run the event loop. Returns the exit code:
/// [`EXIT_QML_LOAD_FAILED`] when the root does not load, else what the app exits with.
pub fn run(url: &str) -> i32 {
    // `org.kde.desktop` when installed, else Fusion; `[gui] style` overrides and the user's
    // `QT_QUICK_CONTROLS_STYLE` always wins (`style::choose_style`).
    if let Some(style) = style::startup_style() {
        QQuickStyle::set_style(&QString::from(style.as_str()));
        QQuickStyle::set_fallback_style(&QString::from(style::FALLBACK_STYLE));
    }
    let mut app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    let Some(mut engine_pin) = engine.as_mut() else {
        eprintln!("lento-gui-qt: could not create the QML engine");
        return EXIT_QML_LOAD_FAILED;
    };
    // Local and qrc URLs load synchronously, so the flag is final once `load` returns.
    let failed = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&failed);
    let _guard = engine_pin
        .as_mut()
        .on_object_creation_failed(move |_, url| {
            eprintln!("lento-gui-qt: failed to load QML root {url}");
            flag.store(true, Ordering::Relaxed);
        });
    engine_pin.as_mut().load(&QUrl::from(url));
    if failed.load(Ordering::Relaxed) {
        return EXIT_QML_LOAD_FAILED;
    }
    app.as_mut().map_or(EXIT_QML_LOAD_FAILED, |a| a.exec())
}
