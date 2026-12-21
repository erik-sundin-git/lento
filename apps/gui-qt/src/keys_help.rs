// SPDX-License-Identifier: GPL-3.0-or-later
//! The shortcut table for `qml/Help.qml`: `KeyHelp.json()` is `keys::help_json()`.

#[cxx_qt::bridge]
pub mod qobject {
    // SAFETY: only declares `QString` as cxx-qt-lib's own type; no foreign function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type KeyHelp = super::KeyHelpRust;

        /// `[{"group": id, "rows": [{"keys": text, "what": id}]}]` from the control help table.
        #[qinvokable]
        fn json(self: &KeyHelp) -> QString;
    }
}

use cxx_qt_lib::QString;

/// Rust state behind `KeyHelp` (none).
#[derive(Debug, Default)]
pub struct KeyHelpRust;

impl qobject::KeyHelp {
    pub fn json(&self) -> QString {
        QString::from(crate::keys::help_json())
    }
}
