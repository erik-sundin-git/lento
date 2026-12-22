// SPDX-License-Identifier: GPL-3.0-or-later
//! The EQ & Mix page's presenter (Q9; SPEC-GUI-014, SPEC-DSP-010..012, SPEC-PLAY-050..052,
//! SPEC-DSP-030 AC4): [`state`] and [`apply`] work on a [`Player`] (tests use them without
//! Qt); `MixModel` is the QObject QML binds to. Every change is a `MixAction` through
//! `lento_control`'s planner (`Player::apply_action`), as in the egui panel
//! (`apps/gui/src/mix_panel.rs`).

// cxx-qt 0.10 generates a public handler type per `#[qsignal]` without `Debug`.
#![allow(missing_debug_implementations)]

use lento_control::i18n::now;
use lento_control::mix::{MODES, MixAction, mode_label};
use lento_control::{Action, View};
use lento_engine::{EQ_BAND_HZ, EQ_BANDS, EQ_PRESETS};

use crate::player::Player;

/// Band gain range and step, dB.
pub const BAND_RANGE: (f64, f64) = (-12.0, 12.0);
pub const BAND_STEP: f64 = 0.5;
/// Preamp range and step, dB.
pub const PREAMP_RANGE: (f64, f64) = (-12.0, 6.0);
/// Volume range, dB; below the floor the volume is muted (as `put_volume`).
pub const VOLUME_RANGE: (f64, f64) = (-60.0, 12.0);
/// What `MixState::volume` shows while muted: one step below the floor.
pub const MUTE_DB: f64 = -61.0;
/// The gain-reduction meter's full scale, dB.
pub const METER_MAX_DB: f64 = 12.0;

/// `31.5 Hz`, `1 kHz`, `16 kHz`.
pub fn band_label(i: usize) -> String {
    let hz = EQ_BAND_HZ.get(i).copied().unwrap_or(0.0);
    if hz >= 1000.0 {
        format!("{} kHz", hz / 1000.0)
    } else {
        format!("{hz} Hz")
    }
}

/// The built-in preset's name in the current language; unknown names stay as they are.
pub fn preset_name(i: usize) -> String {
    let Some(p) = EQ_PRESETS.get(i) else {
        return String::new();
    };
    match p.name {
        "Flat" => now("mix-preset-flat"),
        "Bass boost" => now("mix-preset-bass-boost"),
        "Bass cut" => now("mix-preset-bass-cut"),
        "Guitar presence" => now("mix-preset-guitar-presence"),
        "Vocal cut" => now("mix-preset-vocal-cut"),
        "Bass focus" => now("mix-preset-bass-focus"),
        other => other.to_owned(),
    }
}

/// The channel mode's name in the current language.
pub fn mode_name(i: usize) -> String {
    MODES.get(i).map_or_else(String::new, |m| mode_label(*m))
}

/// What the page shows.
#[derive(Debug, Clone, PartialEq)]
pub struct MixState {
    /// The EQ is on (not bypassed).
    pub eq_on: bool,
    pub bypass: bool,
    pub formant: bool,
    pub mono: bool,
    pub limiter: bool,
    pub preamp: f64,
    pub balance: f64,
    /// dB; [`MUTE_DB`] when muted.
    pub volume: f64,
    pub muted: bool,
    /// Index into `MODES`.
    pub mode: i32,
    pub bands: Vec<f64>,
    /// Limiter gain reduction, dB (>= 0).
    pub gr: f64,
    pub clip: bool,
    /// The ten user preset slots' names, `\n` apart, empty for an empty slot (Q26).
    pub slots: String,
}

/// The page state of `p`.
pub fn state(p: &Player) -> MixState {
    let v: &View = p.view();
    let eq = v.eq();
    let vol = f64::from(v.volume_db());
    let snap = p.engine().snapshot();
    MixState {
        eq_on: !eq.bypass,
        bypass: v.session.playback.bypass,
        formant: v.session.playback.formant,
        mono: v.aux.mix.mono,
        limiter: v.aux.mix.limiter,
        preamp: f64::from(eq.preamp_db),
        balance: f64::from(v.balance()),
        volume: if vol.is_finite() { vol } else { MUTE_DB },
        muted: !vol.is_finite(),
        mode: MODES
            .iter()
            .position(|m| *m == v.channel_mode())
            .map_or(0, |i| i as i32),
        bands: eq.bands.iter().map(|b| f64::from(*b)).collect(),
        gr: f64::from(snap.limiter_gr_db.max(0.0)),
        clip: snap.clipping(),
        slots: v
            .aux
            .mix
            .presets
            .iter()
            .map(|p| p.as_ref().map_or("", |p| p.name.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// One page command. Toggles: `eqOn`, `bypass`, `formant`, `mono`, `limiter` (value
/// ignored). Absolute: `band<i>`, `preamp`, `balance`, `volume` (below -60 dB: mute).
/// Steps by `value`: `preampStep`, `balanceStep`, `volumeStep`. `preset` and `mode`
/// take an index; `autoPreamp` has no value. Returns false for an unknown name or index.
pub fn apply(p: &mut Player, name: &str, value: f64) -> bool {
    apply_with(p, name, value, crate::style::config_path())
}

/// [`apply`] with the config file the user preset slots are saved to (tests pass their own).
/// `storePreset` and `recallPreset` take the slot 1..=10.
pub fn apply_with(
    p: &mut Player,
    name: &str,
    value: f64,
    config: Option<std::path::PathBuf>,
) -> bool {
    let v = value as f32;
    let a = match name {
        "storePreset" | "recallPreset" if (1.0..=10.0).contains(&value) => {
            let n = value as u8;
            let a = if name == "storePreset" {
                MixAction::StorePreset(n)
            } else {
                MixAction::RecallPreset(n)
            };
            p.apply_action(Action::Mix(a));
            p.save_user_presets(config); // Q26
            return true;
        }
        "eqOn" => MixAction::ToggleEq,
        "bypass" => MixAction::ToggleBypass,
        "formant" => MixAction::ToggleFormant,
        "mono" => MixAction::ToggleMono,
        "limiter" => MixAction::ToggleLimiter,
        "autoPreamp" => MixAction::AutoPreamp,
        "preamp" => MixAction::Preamp(v),
        "balance" => MixAction::Balance(v),
        "volume" => MixAction::Volume(v),
        "preampStep" => MixAction::PreampStep(v),
        "balanceStep" => MixAction::BalanceStep(v),
        "volumeStep" => MixAction::VolumeStep(v),
        "preset" if (0.0..EQ_PRESETS.len() as f64).contains(&value) => {
            MixAction::Preset(value as u8)
        }
        "mode" if (0.0..MODES.len() as f64).contains(&value) => {
            MixAction::SetChannelMode(MODES[value as usize])
        }
        n => match n.strip_prefix("band").and_then(|i| i.parse::<usize>().ok()) {
            Some(band) if band < EQ_BANDS => MixAction::EqBand {
                band: band as u8,
                db: v,
            },
            _ => return false,
        },
    };
    p.apply_action(Action::Mix(a));
    true
}

#[cxx_qt::bridge]
pub mod qobject {
    // SAFETY: only declares cxx-qt-lib's own types; no foreign function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qlist.h");
        type QList_f64 = cxx_qt_lib::QList<f64>;
    }

    // SAFETY: declares `PlayerModel`, defined by the `player` bridge; no function here.
    unsafe extern "C++" {
        include!("lento-gui-qt/src/player.cxxqt.h");
        type PlayerModel = crate::player::qobject::PlayerModel;
    }

    // Creating a QObject from Rust (presenter tests).
    // SAFETY: cxx-qt-lib's `make_unique` takes no arguments and returns an owned object.
    #[namespace = "rust::cxxqtlib1"]
    unsafe extern "C++" {
        include!("cxx-qt-lib/common.h");
        #[cxx_name = "make_unique"]
        fn new_mix_model() -> UniquePtr<MixModel>;
    }

    extern "RustQt" {
        /// The EQ & Mix page's state, seen by QML as `MixModel { }`. Call `sync(player)` from
        /// `PlayerModel.ticked`; changes go through `PlayerModel`'s `trainerAct`/`mixAct`.
        #[qobject]
        #[qml_element]
        #[qproperty(bool, eq_on, cxx_name = "eqOn", READ, WRITE, NOTIFY)]
        #[qproperty(bool, bypass, READ, WRITE, NOTIFY)]
        #[qproperty(bool, formant, READ, WRITE, NOTIFY)]
        #[qproperty(bool, mono, READ, WRITE, NOTIFY)]
        #[qproperty(bool, limiter, READ, WRITE, NOTIFY)]
        #[qproperty(f64, preamp, READ, WRITE, NOTIFY)]
        #[qproperty(f64, balance, READ, WRITE, NOTIFY)]
        #[qproperty(f64, volume, READ, WRITE, NOTIFY)]
        #[qproperty(bool, muted, READ, WRITE, NOTIFY)]
        #[qproperty(i32, mode, READ, WRITE, NOTIFY)]
        #[qproperty(QList_f64, bands, READ, WRITE, NOTIFY)]
        #[qproperty(f64, gr, READ, WRITE, NOTIFY)]
        #[qproperty(bool, clip, READ, WRITE, NOTIFY)]
        #[qproperty(QString, slots, READ, WRITE, NOTIFY)]
        type MixModel = super::MixModelRust;

        /// Read the page state from `player`. Null: ignored.
        ///
        /// # Safety
        /// `player` is null or a live `PlayerModel` for the call (QML passes the object
        /// itself, synchronously, on the GUI thread, not from inside one of its own calls).
        #[qinvokable]
        unsafe fn sync(self: Pin<&mut MixModel>, player: *mut PlayerModel);

        /// `31.5 Hz`, `1 kHz` (constant text, by band index).
        #[qinvokable]
        #[cxx_name = "bandLabel"]
        fn band_label(self: &MixModel, index: i32) -> QString;
        /// The built-in preset's name in the current language.
        #[qinvokable]
        #[cxx_name = "presetName"]
        fn preset_name(self: &MixModel, index: i32) -> QString;
        /// The channel mode's name in the current language.
        #[qinvokable]
        #[cxx_name = "modeName"]
        fn mode_name(self: &MixModel, index: i32) -> QString;
        /// Number of built-in presets.
        #[qinvokable]
        #[cxx_name = "presetCount"]
        fn preset_count(self: &MixModel) -> i32;
        /// Number of channel modes.
        #[qinvokable]
        #[cxx_name = "modeCount"]
        fn mode_count(self: &MixModel) -> i32;
    }
}

use core::pin::Pin;
use cxx_qt_lib::{QList, QString};

/// Nothing is kept beside the properties.
#[derive(Debug)]
pub struct MixModelRust {
    eq_on: bool,
    bypass: bool,
    formant: bool,
    mono: bool,
    limiter: bool,
    preamp: f64,
    balance: f64,
    volume: f64,
    muted: bool,
    mode: i32,
    bands: QList<f64>,
    gr: f64,
    clip: bool,
    slots: QString,
}

impl Default for MixModelRust {
    fn default() -> Self {
        MixModelRust {
            eq_on: true,
            bypass: false,
            formant: false,
            mono: false,
            limiter: true,
            preamp: 0.0,
            balance: 0.0,
            volume: 0.0,
            muted: false,
            mode: 0,
            bands: QList::from(&[0.0; EQ_BANDS][..]),
            gr: 0.0,
            clip: false,
            slots: QString::from("\n\n\n\n\n\n\n\n\n"),
        }
    }
}

impl qobject::MixModel {
    pub fn band_label(&self, index: i32) -> QString {
        QString::from(&band_label(usize::try_from(index).unwrap_or(usize::MAX)))
    }

    pub fn preset_name(&self, index: i32) -> QString {
        QString::from(&preset_name(usize::try_from(index).unwrap_or(usize::MAX)))
    }

    pub fn mode_name(&self, index: i32) -> QString {
        QString::from(&mode_name(usize::try_from(index).unwrap_or(usize::MAX)))
    }

    pub fn preset_count(&self) -> i32 {
        EQ_PRESETS.len() as i32
    }

    pub fn mode_count(&self) -> i32 {
        MODES.len() as i32
    }

    /// Show `s`; the setters emit only for the properties that changed.
    pub fn show(mut self: Pin<&mut Self>, s: &MixState) {
        self.as_mut().set_eq_on(s.eq_on);
        self.as_mut().set_bypass(s.bypass);
        self.as_mut().set_formant(s.formant);
        self.as_mut().set_mono(s.mono);
        self.as_mut().set_limiter(s.limiter);
        self.as_mut().set_preamp(s.preamp);
        self.as_mut().set_balance(s.balance);
        self.as_mut().set_volume(s.volume);
        self.as_mut().set_muted(s.muted);
        self.as_mut().set_mode(s.mode);
        let bands = QList::from(&s.bands[..]);
        if *self.bands() != bands {
            self.as_mut().set_bands(bands);
        }
        self.as_mut().set_gr(s.gr);
        self.as_mut().set_clip(s.clip);
        let slots = QString::from(&s.slots);
        if *self.slots() != slots {
            self.set_slots(slots);
        }
    }

    /// # Safety
    /// See the bridge.
    pub unsafe fn sync(self: Pin<&mut Self>, player: *mut crate::player::qobject::PlayerModel) {
        use cxx_qt::CxxQtType;
        // SAFETY: null or live, GUI thread, shared access only (see the bridge).
        let Some(model) = (unsafe { player.as_ref() }) else {
            return;
        };
        let Some(p) = model.rust().player() else {
            return;
        };
        let s = state(p);
        self.show(&s);
    }
}
