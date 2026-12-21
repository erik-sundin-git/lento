// SPDX-License-Identifier: GPL-3.0-or-later
use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("org.lento.spike").qml_file("qml/main.qml"))
        .qt_module("Quick")
        // The default include root is the whole crate dir, which cxx-qt-build reports as
        // `rerun-if-changed=<crate>/`; Cargo then scans it recursively, `target/` included,
        // so every build dirtied the next one (no-op rebuild 11 s host, 47 s vps). Export
        // only `cpp/` (headers are `qt-spike/<name>.h`).
        .crate_include_root(Some("cpp".to_owned()))
        .files(["src/bridge.rs", "src/wave.rs"])
        .cpp_file("cpp/waveformitem.h")
        .cpp_file("cpp/waveformitem.cpp")
        .build();
}
