// SPDX-License-Identifier: GPL-3.0-or-later
//! Q13: snapshot of the shell in stage mode (xcb only; `qml/stage/StageRoot.qml`).

use crate::snapshot::assert_snapshot;

fn root_url() -> String {
    format!(
        "file://{}/tests/gui-qt/qml/stage/StageRoot.qml",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn stage_mode_matches_golden() {
    assert_snapshot("stage_mode", &["--qml", &root_url()]);
}
