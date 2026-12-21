// SPDX-License-Identifier: GPL-3.0-or-later
//! `lento-gui-qt`: the Qt 6 / QML desktop GUI (ADR 0012). Q1 scaffold: an empty window.
//!
//! Arguments (read by `run` and `Main.qml`): `--smoke` (tests: load, round-trip a property,
//! exit), `--qml <url>` (load another QML root; tests use it to check the failure exit code),
//! `--shot <png> [--size WxH] [--frames N]` (save a deterministic screenshot, see `Main.qml`),
//! hidden `--qmltest <dir> [qt test args]` (run Qt Quick Test cases, tests only).

use lento_gui_qt::{MAIN_QML, run, run_qmltest};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--qmltest") {
        let dir = args.get(i + 1).map_or(".", String::as_str);
        std::process::exit(run_qmltest(dir, args.get(i + 2..).unwrap_or_default()));
    }
    let url = args
        .iter()
        .position(|a| a == "--qml")
        .and_then(|i| args.get(i + 1))
        .map_or(MAIN_QML, String::as_str);
    std::process::exit(run(url));
}
