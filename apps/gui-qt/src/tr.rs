// SPDX-License-Identifier: GPL-3.0-or-later
//! UI translations for QML (Q5): the Fluent `I18n` of `lento-control` (ADR 0010) behind the
//! `TrBackend` QObject. The `Tr` QML singleton (`qml/Tr.qml`) wraps it so that `Tr.t(id)`
//! re-evaluates its bindings when the language changes.

use std::sync::Arc;

use lento_control::i18n::{I18n, resolve_locale_env};

/// The locale for a start-up: `[gui] language` from the config, else the locale environment.
pub fn startup_locale() -> &'static str {
    resolve_locale_env(crate::style::gui_config().language.as_deref())
}

/// Translate `id` with `pairs` read as `[name, value, name, value, ...]`.
pub fn translate(i18n: &I18n, id: &str, pairs: &[String]) -> String {
    let args: Vec<(&str, &str)> = pairs
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| (p[0].as_str(), p[1].as_str()))
        .collect();
    i18n.tr_args(id, &args)
}

#[cxx_qt::bridge]
pub mod qobject {
    // SAFETY: only declares `QString`/`QStringList` as cxx-qt-lib's own types; no foreign
    // function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    extern "RustQt" {
        /// The translation state. QML uses it through the `Tr` singleton, not directly.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, language)]
        #[qproperty(i32, revision)]
        type TrBackend = super::TrBackendRust;

        /// The message `id` (the id itself when no locale has it).
        #[qinvokable]
        fn translate(self: &TrBackend, id: &QString) -> QString;

        /// The message `id` with `args` as `[name, value, ...]`.
        #[qinvokable]
        #[cxx_name = "translateArgs"]
        fn translate_args(self: &TrBackend, id: &QString, args: &QStringList) -> QString;

        /// Switch to `code` (`en`, `sv` or a `LANG` value) and bump `revision`.
        #[qinvokable]
        #[cxx_name = "switchLanguage"]
        fn switch_language(self: Pin<&mut TrBackend>, code: &QString);
    }
}

use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::{QString, QStringList};

/// Rust state behind `TrBackend`.
#[derive(Debug)]
pub struct TrBackendRust {
    language: QString,
    revision: i32,
    i18n: Arc<I18n>,
}

impl Default for TrBackendRust {
    fn default() -> Self {
        let code = startup_locale();
        let i18n = Arc::new(I18n::new(code));
        // The texts control and the Rust presenters build (status lines, errors) follow it.
        lento_control::i18n::set_current(Arc::clone(&i18n));
        Self {
            language: QString::from(code),
            revision: 0,
            i18n,
        }
    }
}

impl qobject::TrBackend {
    fn translate(&self, id: &QString) -> QString {
        QString::from(&self.rust().i18n.tr(&id.to_string()))
    }

    fn translate_args(&self, id: &QString, args: &QStringList) -> QString {
        let pairs: Vec<String> = args.iter().map(ToString::to_string).collect();
        QString::from(&translate(&self.rust().i18n, &id.to_string(), &pairs))
    }

    fn switch_language(mut self: Pin<&mut Self>, code: &QString) {
        let code = code.to_string();
        // "auto" follows the environment locale, like start-up.
        let resolved = resolve_locale_env(Some(&code));
        let i18n = Arc::new(I18n::new(resolved));
        lento_control::i18n::set_current(Arc::clone(&i18n));
        self.as_mut().rust_mut().i18n = i18n;
        self.as_mut().set_language(QString::from(resolved));
        let next = self.revision().wrapping_add(1);
        self.set_revision(next);
    }
}
