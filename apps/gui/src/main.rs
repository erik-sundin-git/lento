// SPDX-License-Identifier: GPL-3.0-or-later

fn main() -> eframe::Result {
    // `lento-gui FILE` opens a file (SPEC-GUI-012).
    let file = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    lento_gui::run(file)
}
