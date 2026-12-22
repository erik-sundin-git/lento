// SPDX-License-Identifier: GPL-3.0-or-later
//! Q11: snapshots of the settings form in the light and dark themes (xcb only).

use crate::snapshot::assert_snapshot_tol;

/// 0.2 %: the form's glyph edges vary by about 0.03 % between runs; a colour or layout change
/// differs in far more pixels.
const TEXT_TOLERANCE: f64 = 0.002;

fn root_url() -> String {
    format!(
        "file://{}/tests/gui-qt/qml/settings/SettingsRoot.qml",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn settings_form_light_matches_golden() {
    assert_snapshot_tol(
        "settings_light",
        &["--qml", &root_url(), "--theme", "light"],
        TEXT_TOLERANCE,
    );
}

#[test]
fn settings_form_dark_matches_golden() {
    assert_snapshot_tol(
        "settings_dark",
        &["--qml", &root_url(), "--theme", "dark"],
        TEXT_TOLERANCE,
    );
}
