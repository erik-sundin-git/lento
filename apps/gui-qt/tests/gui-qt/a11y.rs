// SPDX-License-Identifier: GPL-3.0-or-later
//! Q16 (SPEC-GUI-031): accessibility of the shell. The checks run in `qml/a11y/tst_a11y.qml`
//! against the real `QAccessible` tree (through the test-only `A11yProbe`), with a generated
//! song next to it; this module runs that directory and reports Qt's failures.

use crate::harness::{run_app, text};
use crate::player::{temp_dir, wav};
use crate::qmltest::parse_failures;

#[test]
fn shell_accessibility_tree_and_tab_order() {
    let dir = temp_dir("a11y");
    wav(&dir, 12);
    let src = format!(
        "{}/tests/gui-qt/qml/a11y/tst_a11y.qml",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::copy(src, dir.join("tst_a11y.qml")).expect("copy qml test");
    let out = run_app(&["--qmltest", dir.to_str().expect("utf-8")]);
    let log = text(&out);
    let failures = parse_failures(&log);
    assert!(
        out.status.code() == Some(0) && failures.is_empty() && log.contains("Totals:"),
        "exit {:?}, failures {failures:#?}\n{log}",
        out.status.code()
    );
    let _ = std::fs::remove_dir_all(dir);
}
