// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings dialog and the first-run hint (Q11; SPEC-GUI-015, SPEC-GUI-030, SPEC-GUI-031).
//! `SettingsModel` holds the values the dialog shows; QML applies theme, scale and language
//! live (`LentoStyle`, `Tr`) and calls `save()`, which writes the config file on a short
//! thread through `lento_config::write_edits`, so the UI never waits for the disk.
//!
//! Not ported from the egui window: buffer size (the engine does not expose it), the playhead
//! offset, the practice defaults (crossfade, nudge, pre-roll, count-in), the default quality
//! and rewind-on-stop. They come with the views that use them.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, mpsc};

use lento_config::{Edit, EditValue};

/// The themes of `[gui] theme`.
pub const THEMES: [&str; 4] = ["system", "light", "dark", "high-contrast"];
/// The languages of `[gui] language`.
pub const LANGUAGES: [&str; 3] = ["auto", "en", "sv"];
/// UI scale limits (SPEC-GUI-030 AC3).
pub const SCALE_RANGE: (f64, f64) = (0.75, 2.0);

/// What the dialog edits.
#[derive(Debug, Clone, PartialEq)]
pub struct Values {
    pub theme: String,
    pub scale: f64,
    pub language: String,
    /// `[gui] style`: `auto` or a Qt Quick Controls style name (applies after a restart).
    pub style: String,
    /// `[audio] device`; empty is the system default (applies after a restart).
    pub device: String,
}

impl Values {
    /// Unknown themes and languages fall back to `system` and `auto`, the scale is clamped to
    /// 0.75..=2.0 and rounded to 1 %, text is trimmed.
    pub fn normalised(&self) -> Values {
        let pick = |v: &str, all: &[&str], d: &str| {
            all.iter().find(|a| **a == v).unwrap_or(&d).to_string()
        };
        let style = self.style.trim();
        Values {
            theme: pick(&self.theme, &THEMES, "system"),
            scale: ((if self.scale.is_finite() {
                self.scale
            } else {
                1.0
            })
            .clamp(SCALE_RANGE.0, SCALE_RANGE.1)
                * 100.0)
                .round()
                / 100.0,
            language: pick(&self.language, &LANGUAGES, "auto"),
            style: if style.is_empty() { "auto" } else { style }.to_owned(),
            device: self.device.trim().to_owned(),
        }
    }

    /// The config edits for these values.
    pub fn edits(&self) -> Vec<Edit> {
        let v = self.normalised();
        vec![
            Edit::new("gui", "theme", EditValue::Str(v.theme)),
            Edit::new("gui", "ui_scale", EditValue::Float(v.scale)),
            Edit::new("gui", "language", EditValue::Str(v.language)),
            Edit::new("gui", "style", EditValue::Str(v.style)),
            Edit::new(
                "audio",
                "device",
                if v.device.is_empty() {
                    EditValue::Remove
                } else {
                    EditValue::Str(v.device)
                },
            ),
        ]
    }
}

/// The edit for "Don't show again" on the first-run hint.
pub fn dismiss_edit() -> Edit {
    Edit::new("gui", "first_run_hint", EditValue::Bool(false))
}

type Pending = (PathBuf, Vec<Edit>, Box<dyn FnOnce(String) + Send>);

/// Writes `edits` to `path` on the one `settings-writer` thread. Writes land in submit order;
/// pending writes to the same file are merged (later edits win), so a burst of saves is one
/// write with the newest values. A failed save is reported through `on_error` (on that thread).
pub fn write_async(
    path: PathBuf,
    edits: Vec<Edit>,
    on_error: impl FnOnce(String) + Send + 'static,
) {
    static WRITER: OnceLock<Option<Mutex<mpsc::Sender<Pending>>>> = OnceLock::new();
    let tx = WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Pending>();
        std::thread::Builder::new()
            .name("settings-writer".into())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    let mut batch = vec![first];
                    batch.extend(rx.try_iter());
                    // One write per file, files in first-submitted order.
                    let mut jobs: Vec<Pending> = Vec::new();
                    for (path, edits, err) in batch {
                        if let Some(j) = jobs.iter_mut().find(|j| j.0 == path) {
                            j.1.extend(edits);
                            let prev = std::mem::replace(&mut j.2, err);
                            drop(prev);
                        } else {
                            jobs.push((path, edits, err));
                        }
                    }
                    for (path, edits, on_error) in jobs {
                        if let Err(e) = lento_config::write_edits(&path, &edits) {
                            on_error(e.to_string());
                        }
                    }
                }
            })
            .ok()
            .map(|_| Mutex::new(tx))
    });
    if let Some(tx) = tx {
        let tx = tx.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = tx.send((path, edits, Box::new(on_error)));
    }
}

/// The values the config holds now.
pub fn initial() -> Values {
    let gui = crate::style::gui_config();
    let device = lento_config::load(&lento_config::Overrides::default())
        .ok()
        .and_then(|l| l.config.file.device)
        .unwrap_or_default();
    Values {
        theme: gui.theme.clone().unwrap_or_else(|| "system".into()),
        scale: gui.ui_scale.unwrap_or(1.0),
        language: gui.language.clone().unwrap_or_else(|| "auto".into()),
        style: gui.style.clone().unwrap_or_else(|| "auto".into()),
        device,
    }
    .normalised()
}

/// Whether the first-run hint is wanted (not dismissed for good).
pub fn hint_wanted() -> bool {
    crate::style::gui_config().first_run_hint != Some(false)
}

#[cxx_qt::bridge]
pub mod qobject {
    // SAFETY: only declares `QString` as cxx-qt-lib's own type; no foreign function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    // Creating a QObject from Rust (presenter tests).
    // SAFETY: cxx-qt-lib's `make_unique` takes no arguments and returns an owned object.
    #[namespace = "rust::cxxqtlib1"]
    unsafe extern "C++" {
        include!("cxx-qt-lib/common.h");
        #[cxx_name = "make_unique"]
        fn new_settings_model() -> UniquePtr<SettingsModel>;
    }

    extern "RustQt" {
        /// The settings dialog's values, seen by QML as `SettingsModel { }`. `save()` writes
        /// them to the config; `firstRunPending` is the first-run hint's "not dismissed".
        #[qobject]
        #[qml_element]
        #[qproperty(QString, theme)]
        #[qproperty(f64, scale, cxx_name = "uiScale")]
        #[qproperty(QString, language)]
        #[qproperty(QString, style)]
        #[qproperty(QString, device)]
        #[qproperty(bool, hint_pending, cxx_name = "firstRunPending")]
        type SettingsModel = super::SettingsModelRust;

        /// Normalise the values (clamp, fall back) and write the config file.
        #[qinvokable]
        fn save(self: Pin<&mut SettingsModel>);

        /// "Don't show again": the hint is off for good (`[gui] first_run_hint = false`).
        #[qinvokable]
        #[cxx_name = "dismissFirstRunHint"]
        fn dismiss_first_run_hint(self: Pin<&mut SettingsModel>);
    }

    impl cxx_qt::Initialize for SettingsModel {}
}

use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;

/// Rust state behind `SettingsModel`.
#[derive(Debug)]
pub struct SettingsModelRust {
    theme: QString,
    scale: f64,
    language: QString,
    style: QString,
    device: QString,
    hint_pending: bool,
}

impl Default for SettingsModelRust {
    fn default() -> Self {
        let v = initial();
        Self {
            theme: QString::from(&v.theme),
            scale: v.scale,
            language: QString::from(&v.language),
            style: QString::from(&v.style),
            device: QString::from(&v.device),
            hint_pending: hint_wanted(),
        }
    }
}

impl cxx_qt::Initialize for qobject::SettingsModel {
    fn initialize(self: Pin<&mut Self>) {}
}

impl qobject::SettingsModel {
    fn values(&self) -> Values {
        let r = self.rust();
        Values {
            theme: r.theme.to_string(),
            scale: r.scale,
            language: r.language.to_string(),
            style: r.style.to_string(),
            device: r.device.to_string(),
        }
    }

    pub fn save(mut self: Pin<&mut Self>) {
        let v = self.values().normalised();
        self.as_mut().set_theme(QString::from(&v.theme));
        self.as_mut().set_scale(v.scale);
        self.as_mut().set_language(QString::from(&v.language));
        self.as_mut().set_style(QString::from(&v.style));
        self.as_mut().set_device(QString::from(&v.device));
        if let Some(path) = crate::style::config_path() {
            // A failed save is not fatal: the values stay for this run.
            write_async(path, v.edits(), |_| {});
        }
    }

    pub fn dismiss_first_run_hint(mut self: Pin<&mut Self>) {
        self.as_mut().set_hint_pending(false);
        if let Some(path) = crate::style::config_path() {
            write_async(path, vec![dismiss_edit()], |_| {});
        }
    }
}
