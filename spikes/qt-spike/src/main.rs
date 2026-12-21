// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt 6 spike (M7 S0). Modes, by the first argument:
//! - none: interactive window;
//! - `zoom`: ADR 0004's 8 s zoom run, prints frame stats and quits;
//! - `s2`: starts the worker, quits with code 0 when `workDone` arrives with the right total;
//! - `shot <file.png>`: waits for the full pyramid, saves a window screenshot, quits.

mod bridge;
mod peaks;
mod wave;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};

fn main() {
    let fill = wave::init();
    if std::env::args().nth(1).as_deref() == Some("shot") {
        fill.join().expect("pyramid fill");
    }
    let mut app = QGuiApplication::new();
    wave::ffi::register_waveform_item();
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/org/lento/spike/qml/main.qml"));
    }
    let code = app.as_mut().map(|a| a.exec()).unwrap_or(1);
    std::process::exit(code);
}
