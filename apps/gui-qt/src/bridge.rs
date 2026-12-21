// SPDX-License-Identifier: GPL-3.0-or-later
//! The Rust side of the QML bridge. Q1 has one QObject with one property, proving that QML
//! reads and writes state owned by Rust; the view layer over `lento-control` grows from here.

#[cxx_qt::bridge]
pub mod qobject {
    // SAFETY: only declares `QString` as cxx-qt-lib's own type; no foreign function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    // Creating a QObject from Rust (presenter tests, `tests/gui-qt/presenter.rs`).
    #[namespace = "rust::cxxqtlib1"]
    unsafe extern "C++" {
        include!("cxx-qt-lib/common.h");
        #[cxx_name = "make_unique"]
        fn new_app_bridge() -> UniquePtr<AppBridge>;
    }

    extern "RustQt" {
        /// Application state seen by QML as `AppBridge { }`.
        #[qobject]
        #[qml_element]
        // cxx-qt 0.10 does not camel-case: every QML-visible name needs `cxx_name` (ADR 0012).
        #[qproperty(QString, status)]
        type AppBridge = super::AppBridgeRust;
    }
}

use cxx_qt_lib::QString;

/// Rust state behind `AppBridge`.
#[derive(Debug, Default)]
pub struct AppBridgeRust {
    status: QString,
}
