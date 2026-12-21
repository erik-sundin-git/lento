// SPDX-License-Identifier: GPL-3.0-or-later
//! Presenter harness pattern: test a Rust QObject without QML or an event loop. Create it
//! (`CxxQtType` gives the Rust side), call setters and invokables, read properties, and listen
//! to change signals with the generated `on_<property>_changed` connections. No window, no
//! `QGuiApplication`: plain `#[test]` functions, any thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use lento_gui_qt::bridge::{AppBridgeRust, qobject};

#[test]
fn app_bridge_status_property_and_change_signal() {
    let mut bridge = qobject::new_app_bridge();
    assert_eq!(bridge.status().to_string(), "");

    let changes = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&changes);
    // Direct connection: the slot runs inside `set_status`, so the count is exact.
    let _conn = bridge.pin_mut().on_status_changed(move |_| {
        seen.fetch_add(1, Ordering::Relaxed);
    });

    bridge.pin_mut().set_status(QString::from("playing"));
    assert_eq!(bridge.status().to_string(), "playing");
    assert_eq!(changes.load(Ordering::Relaxed), 1);

    // Same value: no second signal (Qt property contract).
    bridge.pin_mut().set_status(QString::from("playing"));
    assert_eq!(changes.load(Ordering::Relaxed), 1);

    // The Rust-side struct is reachable for state that is not a property.
    let _: &AppBridgeRust = bridge.rust();
}
