// SPDX-License-Identifier: GPL-3.0-or-later
//! The Trainer page's presenter (Q9; SPEC-GUI-014, SPEC-TRAIN-001/002): the plain-Rust
//! [`state`] and [`apply`] work on a [`Player`] (tests use them without Qt); `TrainerModel` is
//! the thin QObject QML binds to. Everything goes through `lento_control`'s `View` and
//! `TrainerDriver`, as the egui panel does (`apps/gui/src/trainer_panel.rs`).

// cxx-qt 0.10 generates a public handler type per `#[qsignal]` without `Debug`.
#![allow(missing_debug_implementations)]

use lento_control::i18n::now_args;
use lento_control::{AtTarget, Speed};

use crate::player::Player;

/// Start and target speed range, percent (as the egui panel).
pub const SPEED_RANGE: (f64, f64) = (20.0, 200.0);
/// Step range, percentage points.
pub const STEP_RANGE: (f64, f64) = (0.1, 50.0);
/// Passes-per-step range.
pub const EVERY_RANGE: (i32, i32) = (1, 99);

/// What the page shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrainerState {
    pub start: f64,
    pub target: f64,
    pub step: f64,
    pub every: i32,
    pub running: bool,
    /// Start needs a loop; Stop is always possible.
    pub can_start: bool,
    /// The manual gate's speed, -1 without a gate run.
    pub gate_speed: f64,
    pub confirmed: bool,
    /// 0 keep, 1 stop, 2 again (the order of `AtTarget::ALL`).
    pub at_target: i32,
    pub gate: bool,
    pub resume: bool,
    pub chime: bool,
    pub status: String,
    /// The ramp's progress 0..1, -1 when not running.
    pub progress: f64,
}

/// The page state of `p`.
pub fn state(p: &Player) -> TrainerState {
    let v = p.view();
    let d = p.driver();
    let s = v.aux.pr.trainer;
    let running = d.running(v);
    let run = v.aux.pr.progress.filter(|p| p.running);
    let (status, progress) = if let Some(sp) = d.gate_speed() {
        (
            now_args("trainer-gate-at", &[("speed", format!("{sp:.1}"))]),
            -1.0,
        )
    } else if let Some(r) = run {
        (
            now_args(
                "trainer-running-pass",
                &[
                    ("speed", format!("{:.1}", r.speed.percent())),
                    ("pass", r.pass_in_step.to_string()),
                    ("every", r.settings.every.to_string()),
                ],
            ),
            f64::from(r.progress.clamp(0.0, 1.0)),
        )
    } else {
        (lento_control::i18n::now("trainer-not-running"), -1.0)
    };
    TrainerState {
        start: s.start.percent(),
        target: s.target.percent(),
        step: s.step,
        every: i32::try_from(s.every).unwrap_or(1),
        running,
        can_start: running || v.region.is_some(),
        gate_speed: d.gate_speed().unwrap_or(-1.0),
        confirmed: d.confirmed(),
        at_target: AtTarget::ALL
            .iter()
            .position(|a| *a == d.opts.at_target)
            .map_or(0, |i| i as i32),
        gate: d.opts.gate,
        resume: d.opts.resume,
        chime: d.opts.chime,
        status,
        progress,
    }
}

/// One page command: `start`, `target`, `step`, `every` set a value; `toggle`, `reset`,
/// `confirm` act; `atTarget` takes an index; `gate`, `resume`, `chime` take on/off (non-zero).
/// Returns false for an unknown name.
pub fn apply(p: &mut Player, name: &str, value: f64) -> bool {
    match name {
        "start" | "target" | "step" | "every" => {
            let mut s = p.view().aux.pr.trainer;
            match name {
                "start" => s.start = clamp_speed(value),
                "target" => s.target = clamp_speed(value),
                "step" => s.step = value.clamp(STEP_RANGE.0, STEP_RANGE.1),
                _ => {
                    s.every = value
                        .round()
                        .clamp(f64::from(EVERY_RANGE.0), f64::from(EVERY_RANGE.1))
                        as u32;
                }
            }
            p.edit_view(|v| {
                v.aux.pr.trainer = s;
                v.aux.dirty = true;
            });
        }
        "toggle" => p.run_driver(|d, v| d.toggle(v)),
        "reset" => p.run_driver(|d, v| d.reset(v)),
        "confirm" => p.run_driver(|d, v| {
            d.confirm(v);
            vec![]
        }),
        "atTarget" | "gate" | "resume" | "chime" => p.run_driver(|d, v| {
            match name {
                "atTarget" => {
                    let i = (value.round().max(0.0) as usize).min(AtTarget::ALL.len() - 1);
                    d.opts.at_target = AtTarget::ALL[i];
                }
                "gate" => d.opts.gate = value != 0.0,
                "resume" => d.opts.resume = value != 0.0,
                _ => d.opts.chime = value != 0.0,
            }
            d.opts.store(&mut v.session);
            v.aux.dirty = true;
            vec![]
        }),
        _ => return false,
    }
    true
}

fn clamp_speed(percent: f64) -> Speed {
    Speed::from_percent(percent.clamp(SPEED_RANGE.0, SPEED_RANGE.1)).value
}

#[cxx_qt::bridge]
pub mod qobject {
    // SAFETY: only declares `QString` as cxx-qt-lib's own type; no foreign function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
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
        fn new_trainer_model() -> UniquePtr<TrainerModel>;
    }

    extern "RustQt" {
        /// The Trainer page's state, seen by QML as `TrainerModel { }`. Call `sync(player)`
        /// from `PlayerModel.ticked` and `act(player, name, value)` for every change.
        #[qobject]
        #[qml_element]
        #[qproperty(f64, start, READ, WRITE, NOTIFY)]
        #[qproperty(f64, target, READ, WRITE, NOTIFY)]
        #[qproperty(f64, step, READ, WRITE, NOTIFY)]
        #[qproperty(i32, every, READ, WRITE, NOTIFY)]
        #[qproperty(bool, running, READ, WRITE, NOTIFY)]
        #[qproperty(bool, can_start, cxx_name = "canStart", READ, WRITE, NOTIFY)]
        #[qproperty(f64, gate_speed, cxx_name = "gateSpeed", READ, WRITE, NOTIFY)]
        #[qproperty(bool, confirmed, READ, WRITE, NOTIFY)]
        #[qproperty(i32, at_target, cxx_name = "atTarget", READ, WRITE, NOTIFY)]
        #[qproperty(bool, gate, READ, WRITE, NOTIFY)]
        #[qproperty(bool, resume, READ, WRITE, NOTIFY)]
        #[qproperty(bool, chime, READ, WRITE, NOTIFY)]
        #[qproperty(QString, status, READ, WRITE, NOTIFY)]
        #[qproperty(f64, progress, READ, WRITE, NOTIFY)]
        type TrainerModel = super::TrainerModelRust;

        /// Read the page state from `player`. Null: ignored.
        ///
        /// # Safety
        /// `player` is null or a live `PlayerModel` for the call (QML passes the object
        /// itself, synchronously, on the GUI thread, not from inside one of its own calls).
        #[qinvokable]
        unsafe fn sync(self: Pin<&mut TrainerModel>, player: *mut PlayerModel);

        /// One command (see [`apply`](super::apply)); true when the name is known.
        ///
        /// # Safety
        /// As `sync`.
        #[qinvokable]
        unsafe fn act(
            self: Pin<&mut TrainerModel>,
            player: *mut PlayerModel,
            name: &QString,
            value: f64,
        ) -> bool;
    }
}

use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;

/// Nothing is kept beside the properties.
#[derive(Debug)]
pub struct TrainerModelRust {
    start: f64,
    target: f64,
    step: f64,
    every: i32,
    running: bool,
    can_start: bool,
    gate_speed: f64,
    confirmed: bool,
    at_target: i32,
    gate: bool,
    resume: bool,
    chime: bool,
    status: QString,
    progress: f64,
}

impl Default for TrainerModelRust {
    fn default() -> Self {
        TrainerModelRust {
            start: 60.0,
            target: 100.0,
            step: 5.0,
            every: 2,
            running: false,
            can_start: false,
            gate_speed: -1.0,
            confirmed: false,
            at_target: 0,
            gate: false,
            resume: false,
            chime: true,
            status: QString::default(),
            progress: -1.0,
        }
    }
}

impl qobject::TrainerModel {
    /// Show `s`; the setters emit only for the properties that changed.
    pub fn show(mut self: Pin<&mut Self>, s: &TrainerState) {
        self.as_mut().set_start(s.start);
        self.as_mut().set_target(s.target);
        self.as_mut().set_step(s.step);
        self.as_mut().set_every(s.every);
        self.as_mut().set_running(s.running);
        self.as_mut().set_can_start(s.can_start);
        self.as_mut().set_gate_speed(s.gate_speed);
        self.as_mut().set_confirmed(s.confirmed);
        self.as_mut().set_at_target(s.at_target);
        self.as_mut().set_gate(s.gate);
        self.as_mut().set_resume(s.resume);
        self.as_mut().set_chime(s.chime);
        self.as_mut().set_status(QString::from(&s.status));
        self.set_progress(s.progress);
    }

    /// # Safety
    /// See the bridge.
    pub unsafe fn sync(self: Pin<&mut Self>, player: *mut crate::player::qobject::PlayerModel) {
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

    /// # Safety
    /// See the bridge.
    pub unsafe fn act(
        self: Pin<&mut Self>,
        player: *mut crate::player::qobject::PlayerModel,
        name: &QString,
        value: f64,
    ) -> bool {
        // SAFETY: as `sync`; the exclusive borrow lives for this call only.
        let ok = unsafe {
            crate::player::with_model_player(player, |p| apply(p, &name.to_string(), value))
        };
        if ok == Some(true) {
            // SAFETY: as above, shared again.
            unsafe { self.sync(player) };
        }
        ok == Some(true)
    }
}
