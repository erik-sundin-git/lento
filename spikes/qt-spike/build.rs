// SPDX-License-Identifier: GPL-3.0-or-later
use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("org.lento.spike").qml_file("qml/main.qml"))
        .qt_module("Quick")
        .files(["src/bridge.rs", "src/wave.rs"])
        .cpp_file("cpp/waveformitem.h")
        .cpp_file("cpp/waveformitem.cpp")
        .build();
}
