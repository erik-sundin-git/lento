// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt Quick Test runner: `lento-gui-qt --qmltest <dir>` runs every `tst_*.qml` in `<dir>`.
//! New QML tests go into `qml/pass/`; `qml/expected_fail/` only proves failures are reported.

use crate::harness::text;

/// One failed QML test: `test` is `case::function()`, `message` Qt's text (with Actual/Expected
/// and `Loc:` lines).
#[derive(Debug, PartialEq)]
pub struct QmlFailure {
    pub test: String,
    pub message: String,
}

/// Failures in Qt Test's plain-text log (`FAIL!  : lento::case::fn() message` plus indented
/// continuation lines).
pub fn parse_failures(log: &str) -> Vec<QmlFailure> {
    let mut out: Vec<QmlFailure> = Vec::new();
    let mut open = false;
    for line in log.lines() {
        if let Some(rest) = line.strip_prefix("FAIL!") {
            let rest = rest.trim_start().trim_start_matches(':').trim();
            let (test, msg) = rest.split_once(' ').unwrap_or((rest, ""));
            out.push(QmlFailure {
                test: test.trim_start_matches("lento::").to_owned(),
                message: msg.to_owned(),
            });
            open = true;
        } else if open && line.starts_with(char::is_whitespace) {
            if let Some(f) = out.last_mut() {
                f.message.push('\n');
                f.message.push_str(line.trim());
            }
        } else {
            open = false;
        }
    }
    out
}

/// Run the QML tests in `rel` (below `tests/gui-qt/qml/`); `Err` holds the failures.
pub fn run_qml_dir(rel: &str) -> Result<(), Vec<QmlFailure>> {
    let dir = format!("{}/tests/gui-qt/qml/{rel}", env!("CARGO_MANIFEST_DIR"));
    // The library tests read a seeded recent list: one song that exists, one that is gone.
    let data = std::env::temp_dir().join(format!("lento-gui-qt-qmltest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).expect("temp dir");
    let seeded = data.join("seed-a.wav");
    std::fs::write(&seeded, b"x").expect("seed file");
    let store = lento_session::Store::new(data.join("sessions"));
    store
        .touch_recent(&seeded, Some("Seed A"))
        .expect("seed recent");
    store
        .touch_recent(&data.join("seed-gone.wav"), None)
        .expect("seed recent");
    let out = crate::harness::run_app_env(
        &["--qmltest", &dir],
        &[
            ("LENTO_SESSION_DIR", data.join("sessions").as_os_str()),
            ("LENTO_PLAYLIST_DIR", data.join("playlists").as_os_str()),
            ("LENTO_CONFIG", data.join("config.toml").as_os_str()), // Q26: never the user's
        ],
    );
    let log = text(&out);
    let failures = parse_failures(&log);
    if out.status.code() == Some(0) && failures.is_empty() && log.contains("Totals:") {
        return Ok(());
    }
    if failures.is_empty() {
        // Crashed, timed out or never started: surface the raw log.
        return Err(vec![QmlFailure {
            test: "runner".into(),
            message: format!("exit {:?}:\n{log}", out.status.code()),
        }]);
    }
    Err(failures)
}

#[test]
fn qml_test_cases_pass() {
    if let Err(f) = run_qml_dir("pass") {
        panic!("QML tests failed: {f:#?}");
    }
}

#[test]
fn failing_qml_test_is_reported_with_its_message() {
    let failures = run_qml_dir("expected_fail").expect_err("tst_failing.qml must fail");
    assert_eq!(failures.len(), 1, "{failures:#?}");
    assert!(
        failures[0].test.contains("failing::test_wrong_sum"),
        "{failures:#?}"
    );
    assert!(
        failures[0]
            .message
            .contains("Compared values are not the same"),
        "{failures:#?}"
    );
}

#[test]
fn parses_fail_lines() {
    let log = "PASS   : lento::a::t()\nFAIL!  : lento::a::u() oops\n   Actual   (x): 1\n   Loc: [f.qml(3)]\nTotals: 1 passed";
    let f = parse_failures(log);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].test, "a::u()");
    assert!(f[0].message.starts_with("oops\nActual"));
}
