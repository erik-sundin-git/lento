// SPDX-License-Identifier: GPL-3.0-or-later
use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(
        QmlModule::new("org.lento.app")
            // `WaveformItem` derives from QQuickItem: tools (qmllint) resolve it through this.
            .depend("QtQuick")
            .qml_file("qml/Main.qml")
            .qml_file("qml/ThemedWindow.qml")
            .qml_file("qml/Shell.qml")
            .qml_file("qml/AppMenuBar.qml")
            .qml_file("qml/Sidebar.qml")
            .qml_file("qml/Drawer.qml")
            .qml_file("qml/ResizeEdge.qml")
            .qml_file("qml/MediaIcon.qml")
            .qml_file("qml/Transport.qml")
            .qml_file("qml/StageReadout.qml")
            .qml_file("qml/ValueControl.qml")
            .qml_file("qml/Help.qml")
            .qml_file("qml/Waveform.qml")
            .qml_file("qml/RecentList.qml")
            .qml_file("qml/Playlists.qml")
            .qml_file("qml/Relink.qml")
            .qml_file("qml/NameDialog.qml")
            .qml_file("qml/ConfirmDialog.qml")
            .qml_file("qml/FileDrop.qml")
            .qml_file("qml/WaveInput.qml")
            .qml_file("qml/Overview.qml")
            .qml_file("qml/LoopsPage.qml")
            .qml_file("qml/TrainerPage.qml")
            .qml_file("qml/MixPage.qml")
            .qml_file("qml/ToggleButton.qml")
            .qml_file("qml/ExportPage.qml")
            .qml_file("qml/StemsPanel.qml")
            .qml_file("qml/StemStrip.qml")
            .qml_file("qml/KeyLabel.qml")
            .qml_file("qml/SettingsForm.qml")
            .qml_file("qml/SettingsDialog.qml")
            .qml_file("qml/FirstRun.qml")
            .qml_file(QmlFile::from("qml/Actions.qml").singleton(true))
            .qml_file(QmlFile::from("qml/LentoStyle.qml").singleton(true))
            .qml_file(QmlFile::from("qml/Tr.qml").singleton(true)),
    )
    .qt_module("Quick")
    .qt_module("QuickTest")
    .qt_module("Test")
    // Never the crate dir: cxx-qt-build prints `rerun-if-changed=<include root>/` and Cargo
    // scans it recursively, `target/` included, so every build dirtied the next one (spike
    // S1, no-op rebuild 11 s instead of 0.1 s). Hand-written headers go in `cpp/` and are
    // included as `lento-gui-qt/<name>.h`.
    .crate_include_root(Some("cpp".to_owned()))
    .files([
        "src/bridge.rs",
        "src/export.rs",
        "src/settings.rs",
        "src/keys_help.rs",
        "src/style.rs",
        "src/tr.rs",
    ])
    .cpp_file("cpp/keyfilter.cpp")
    .cpp_file("cpp/qmltest.cpp")
    .file("src/player.rs")
    .file("src/wave.rs")
    .file("src/loops.rs")
    .file("src/files.rs")
    .files(["src/trainer.rs", "src/mix.rs", "src/stems.rs"])
    .cpp_files([
        "cpp/waveformitem.h",
        "cpp/waveformitem.cpp",
        "cpp/a11yprobe.h",
        "cpp/a11yprobe.cpp",
    ])
    .build();
}
