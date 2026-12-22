// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings dialog and the first-run hint (Q11; SPEC-GUI-015, SPEC-GUI-030, SPEC-GUI-031).
//! `SettingsModel` holds the values the dialog shows; QML applies theme, scale and language
//! live (`LentoStyle`, `Tr`) and calls `save()`, which writes the config file on a short
//! thread through `lento_config::write_edits`, so the UI never waits for the disk.
//!
//! Q21: the playback section (default quality, loop crossfade, nudge step, pre-roll, count-in,
//! playhead offset; rewind on stop goes through `PlayerModel::setRewindOnStop`) is `PlayValues`:
//! `savePlayback()` writes it, `PlayerModel::applyPlayback` applies one value at run time.
//! Not ported: buffer size (the engine does not expose it; the dialog shows egui's hint).

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, mpsc};

use lento_config::{Edit, EditValue};
use lento_types::Quality;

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

/// The playback settings (egui's `Change::{OffsetMs, Quality, CrossfadeMs, NudgeMs, PreRoll,
/// CountIn}`, same ranges).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayValues {
    /// `[defaults] quality`.
    pub quality: Quality,
    /// `[practice] crossfade_ms`, 5..=20.
    pub crossfade_ms: f64,
    /// `[practice] nudge_ms`, 1..=100.
    pub nudge_ms: u32,
    /// `[practice] pre_roll` seconds, 0..=10.
    pub pre_roll: f64,
    /// `[practice] count_in` beats, 0..=8.
    pub count_in: u8,
    /// `[gui] playhead_offset_ms`, -500..=500.
    pub offset_ms: i32,
}

impl Default for PlayValues {
    fn default() -> Self {
        Self {
            quality: Quality::default(),
            crossfade_ms: 10.0,
            nudge_ms: 10,
            pre_roll: 0.0,
            count_in: 0,
            offset_ms: 0,
        }
    }
}

impl PlayValues {
    /// The names `with` and `PlayerModel::applyPlayback` know.
    pub const KEYS: [&'static str; 6] = [
        "quality",
        "crossfade",
        "nudge",
        "preroll",
        "countin",
        "offset",
    ];

    /// The config's values; unset keys keep the defaults.
    pub fn from_config(c: &lento_config::Config) -> Self {
        let d = Self::default();
        Self {
            quality: c.file.quality.unwrap_or(d.quality),
            crossfade_ms: c.practice.crossfade_ms.unwrap_or(d.crossfade_ms),
            nudge_ms: c.practice.nudge_ms.unwrap_or(d.nudge_ms),
            pre_roll: c.practice.pre_roll.unwrap_or(d.pre_roll),
            count_in: c.practice.count_in.unwrap_or(d.count_in),
            offset_ms: c.playhead_offset_ms(),
        }
        .normalised()
    }

    /// Everything clamped to its range.
    pub fn normalised(&self) -> Self {
        let f = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        Self {
            quality: self.quality,
            crossfade_ms: f(self.crossfade_ms, 5.0, 20.0, 10.0),
            nudge_ms: self.nudge_ms.clamp(1, 100),
            pre_roll: f(self.pre_roll, 0.0, 10.0, 0.0),
            count_in: self.count_in.min(8),
            offset_ms: self.offset_ms.clamp(-500, 500),
        }
    }

    /// These values with `key` set from a number (`quality`: 0 best, 1 fast); `None` for an
    /// unknown key or a value that is not a number.
    pub fn with(&self, key: &str, value: f64) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        let mut v = self.clone();
        match key {
            "quality" => {
                v.quality = if value >= 0.5 {
                    Quality::Fast
                } else {
                    Quality::Best
                }
            }
            "crossfade" => v.crossfade_ms = value,
            "nudge" => v.nudge_ms = value.round().max(0.0) as u32,
            "preroll" => v.pre_roll = value,
            "countin" => v.count_in = value.round().clamp(0.0, 255.0) as u8,
            "offset" => v.offset_ms = value.round().clamp(-1000.0, 1000.0) as i32,
            _ => return None,
        }
        Some(v.normalised())
    }

    /// The config edits, as egui's `Change::edit`.
    pub fn edits(&self) -> Vec<Edit> {
        let v = self.normalised();
        vec![
            Edit::new(
                "defaults",
                "quality",
                EditValue::Str(v.quality.name().into()),
            ),
            Edit::new("practice", "crossfade_ms", EditValue::Float(v.crossfade_ms)),
            Edit::new(
                "practice",
                "nudge_ms",
                EditValue::Int(i64::from(v.nudge_ms)),
            ),
            Edit::new("practice", "pre_roll", EditValue::Float(v.pre_roll)),
            Edit::new(
                "practice",
                "count_in",
                EditValue::Int(i64::from(v.count_in)),
            ),
            Edit::new(
                "gui",
                "playhead_offset_ms",
                EditValue::Int(i64::from(v.offset_ms)),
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
        // Q21: the playback section (`quality`: 0 best, 1 fast; `rewind` is shown only, the
        // player saves it).
        #[qproperty(i32, quality)]
        #[qproperty(f64, crossfade_ms, cxx_name = "crossfadeMs")]
        #[qproperty(i32, nudge_ms, cxx_name = "nudgeMs")]
        #[qproperty(f64, pre_roll, cxx_name = "preRoll")]
        #[qproperty(i32, count_in, cxx_name = "countIn")]
        #[qproperty(i32, offset_ms, cxx_name = "offsetMs")]
        #[qproperty(f64, rewind)]
        type SettingsModel = super::SettingsModelRust;

        /// Normalise the values (clamp, fall back) and write the config file.
        #[qinvokable]
        fn save(self: Pin<&mut SettingsModel>);

        /// Q21: normalise the playback values and write them to the config.
        #[qinvokable]
        #[cxx_name = "savePlayback"]
        fn save_playback(self: Pin<&mut SettingsModel>);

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
    quality: i32,
    crossfade_ms: f64,
    nudge_ms: i32,
    pre_roll: f64,
    count_in: i32,
    offset_ms: i32,
    rewind: f64,
}

impl Default for SettingsModelRust {
    fn default() -> Self {
        let v = initial();
        let (p, rewind) = lento_config::load(&lento_config::Overrides {
            config: crate::style::config_path(),
            ..Default::default()
        })
        .map(|l| {
            (
                PlayValues::from_config(&l.config),
                l.config.playback.rewind_on_stop.unwrap_or(0.0),
            )
        })
        .unwrap_or_default();
        Self {
            theme: QString::from(&v.theme),
            scale: v.scale,
            language: QString::from(&v.language),
            style: QString::from(&v.style),
            device: QString::from(&v.device),
            hint_pending: hint_wanted(),
            quality: i32::from(p.quality == Quality::Fast),
            crossfade_ms: p.crossfade_ms,
            nudge_ms: p.nudge_ms as i32,
            pre_roll: p.pre_roll,
            count_in: i32::from(p.count_in),
            offset_ms: p.offset_ms,
            rewind: rewind.clamp(0.0, 10.0),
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

    pub fn save_playback(mut self: Pin<&mut Self>) {
        let r = self.rust();
        let v = PlayValues::default()
            .with("quality", f64::from(r.quality))
            .and_then(|v| v.with("crossfade", r.crossfade_ms))
            .and_then(|v| v.with("nudge", f64::from(r.nudge_ms)))
            .and_then(|v| v.with("preroll", r.pre_roll))
            .and_then(|v| v.with("countin", f64::from(r.count_in)))
            .and_then(|v| v.with("offset", f64::from(r.offset_ms)))
            .unwrap_or_default();
        self.as_mut()
            .set_quality(i32::from(v.quality == Quality::Fast));
        self.as_mut().set_crossfade_ms(v.crossfade_ms);
        self.as_mut().set_nudge_ms(v.nudge_ms as i32);
        self.as_mut().set_pre_roll(v.pre_roll);
        self.as_mut().set_count_in(i32::from(v.count_in));
        self.as_mut().set_offset_ms(v.offset_ms);
        if let Some(path) = crate::style::config_path() {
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
