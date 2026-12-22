// SPDX-License-Identifier: GPL-3.0-or-later
//! Q11: snapshots of the settings form in the light and dark themes (xcb only).

use crate::snapshot::assert_snapshot;

fn root_url() -> String {
    format!(
        "file://{}/tests/gui-qt/qml/settings/SettingsRoot.qml",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn settings_form_light_matches_golden() {
    assert_snapshot(
        "settings_light",
        &["--qml", &root_url(), "--theme", "light"],
    );
}

#[test]
fn settings_form_dark_matches_golden() {
    assert_snapshot("settings_dark", &["--qml", &root_url(), "--theme", "dark"]);
}
