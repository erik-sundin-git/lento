// SPDX-License-Identifier: GPL-3.0-or-later
//! Named loops and markers (Q8; SPEC-GUI-013, SPEC-GUI-010 AC4/AC5): the rows the "Loops &
//! markers" drawer page lists ([`Rows`], from control's `loop_rows`/`marker_rows`), the
//! `LoopsModel` QObject that hands them to QML as JSON, and the `Player` methods behind the
//! page's actions. Every edit goes through `lento_control::View` (saved loops by id,
//! marker ids, `snap_edge`); nothing here talks to the engine except by the commands control
//! returns.

// cxx-qt 0.10 generates a public handler type per `#[qsignal]` without `Debug`.
#![allow(missing_debug_implementations)]

use lento_control::{View, fmt_time};

use crate::json;
use crate::player::Player;

/// The drawer's lists as JSON arrays, and the name the save field starts with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rows {
    /// `[{id, name, slot, a, b, aText, bText, active, reached, best}]`, in time order;
    /// `reached`/`best` are texts ("85 %") or "" (trainer progress, personal best).
    pub loops: String,
    /// `[{id, number, label, t, tText}]`, in time order.
    pub markers: String,
    pub suggested: String,
    /// `{gap, gapLoop, delay, passes, rewind}`: the practice settings under the lists (gap in
    /// seconds, start delay in seconds, loop count 0 = endless, rewind on stop in seconds).
    pub practice: String,
}

impl Rows {
    pub fn of(view: &View) -> Rows {
        let loops: Vec<String> = (view.loop_rows().iter())
            .map(|l| {
                let pct = |r: Option<f64>| r.map(lento_control::drawer::percent_text);
                format!(
                    "{{\"id\":{},\"name\":{},\"slot\":{},\"a\":{},\"b\":{},\"aText\":{},\"bText\":{},\
                     \"active\":{},\"reached\":{},\"best\":{}}}",
                    json::quote(&l.id),
                    json::quote(&l.name),
                    l.slot.map_or(0, i32::from),
                    json::num(l.a),
                    json::num(l.b),
                    json::quote(&fmt_time(l.a)),
                    json::quote(&fmt_time(l.b)),
                    l.active,
                    json::quote(&pct(l.reached).unwrap_or_default()),
                    json::quote(&pct(l.best).unwrap_or_default()),
                )
            })
            .collect();
        let markers: Vec<String> = (view.marker_rows().iter())
            .map(|m| {
                format!(
                    "{{\"id\":{},\"number\":{},\"label\":{},\"t\":{},\"tText\":{}}}",
                    json::quote(&m.id),
                    m.number,
                    json::quote(&m.label),
                    json::num(m.t),
                    json::quote(&fmt_time(m.t)),
                )
            })
            .collect();
        let pr = &view.aux.pr;
        let gap = match pr.gap {
            lento_control::train::Gap::Secs(s) => s,
            lento_control::train::Gap::Beats(_) => 0.0,
        };
        let own = view.session.playback.rewind_on_stop_s;
        let practice = format!(
            "{{\"gap\":{},\"gapLoop\":{},\"delay\":{},\"passes\":{},\"rewind\":{}}}",
            json::num(gap),
            pr.gap_loop,
            json::num(pr.start_delay),
            pr.loop_count.unwrap_or(0),
            json::num(if own > 0.0 {
                own
            } else {
                view.aux.mix.rewind_default
            }),
        );
        Rows {
            practice,
            loops: format!("[{}]", loops.join(",")),
            markers: format!("[{}]", markers.join(",")),
            suggested: view.default_loop_name(),
        }
    }
}

/// The config edit for rewind on stop (`[playback] rewind_on_stop`, seconds).
pub fn rewind_edit(secs: f64) -> lento_config::Edit {
    lento_config::Edit::new(
        "playback",
        "rewind_on_stop",
        lento_config::EditValue::Float(secs),
    )
}

/// The page's actions: each is one control call on the view, then the commands it returns go to
/// the engine (`Player::edit` marks the session changed, as a gesture does).
impl Player {
    /// An edge dragged to `t` snaps to a marker, else a zero crossing, within `tol` seconds,
    /// unless a tempo grid snaps it (SPEC-GUI-010 AC5). Reads a window of the song around `t`.
    pub fn snap_edge(&self, t: f64, tol: f64) -> f64 {
        if self.view().grid_snaps() {
            return t;
        }
        let (mut window, mut from, mut rate) = (Vec::new(), 0.0, 1.0);
        if let Some(pcm) = self.engine().song_pcm() {
            rate = f64::from(pcm.sample_rate());
            let ch = usize::from(pcm.channels().max(1));
            // Centred on `t` and capped, so a far zoom-out still looks on both sides.
            let half = tol.min(f64::from(1u32 << 17) / rate);
            from = (t - half).max(0.0);
            let n = (2.0 * half * rate) as usize + 2;
            let mut buf = vec![0.0f32; n * ch];
            let got = pcm.read(pcm.frame_at(from), &mut buf);
            window = buf.chunks(ch).take(got).map(|f| f[0]).collect();
        }
        self.view().snap_edge(t, tol, Some((&window, from, rate)))
    }

    /// Saves the current loop under `name` (empty: "Loop n"); needs a loop.
    pub fn save_loop(&mut self, name: &str) {
        self.edit(|v| {
            v.save_loop_named(name);
            vec![]
        });
    }

    pub fn recall_loop(&mut self, id: &str) {
        self.edit(|v| v.recall_loop_id(id));
    }

    pub fn rename_loop(&mut self, id: &str, name: &str) {
        self.edit(|v| {
            v.rename_loop_id(id, name);
            vec![]
        });
    }

    pub fn delete_loop(&mut self, id: &str) {
        self.edit(|v| {
            v.delete_loop_id(id);
            vec![]
        });
    }

    /// A saved loop's A and B as typed (`83`, `1:23.5`, a marker name).
    pub fn set_loop_text(&mut self, id: &str, a: &str, b: &str) {
        self.edit(|v| v.set_loop_text(id, a, b));
    }

    pub fn rename_marker(&mut self, id: &str, name: &str) {
        self.edit(|v| {
            v.rename_marker_id(id, name);
            vec![]
        });
    }

    pub fn move_marker(&mut self, id: &str, t: f64) {
        self.edit(|v| {
            v.move_marker_id(id, t);
            vec![]
        });
    }

    pub fn delete_marker(&mut self, id: &str) {
        self.edit(|v| {
            v.delete_marker_id(id);
            vec![]
        });
    }

    /// One practice value (`gap` seconds or `loop`, `delay`, `passes`; control's
    /// `set_practice` keys), then the practice commands go to the engine. A bad value is the
    /// status line.
    pub fn set_practice(&mut self, key: &str, val: &str) {
        self.edit(|v| {
            if let Err(e) = v.set_practice(key, val) {
                v.msg = e;
            }
            let mut cmds = v.practice_commands();
            cmds.extend(v.sync_gap());
            cmds
        });
    }

    /// Rewind on stop in seconds, as the egui settings do: the config default (written to
    /// `[playback] rewind_on_stop` in `config` through the settings writer) goes to the engine.
    /// A song with its own value gets the new value too, so the edit takes effect there.
    pub fn set_rewind_on_stop(&mut self, secs: f64, config: Option<std::path::PathBuf>) {
        let secs = if secs.is_finite() {
            secs.clamp(0.0, 10.0)
        } else {
            0.0
        };
        self.edit(|v| {
            v.aux.mix.rewind_default = secs;
            if v.session.playback.rewind_on_stop_s > 0.0 {
                v.session.playback.rewind_on_stop_s = secs;
            }
            vec![v.rewind_command()]
        });
        if let Some(path) = config {
            crate::settings::write_async(path, vec![rewind_edit(secs)], |_| {});
        }
    }

    /// The config's rewind on stop at startup: the default for songs without their own.
    pub fn init_rewind(&mut self, secs: f64) {
        self.edit_quiet(|v| {
            v.aux.mix.rewind_default = secs.clamp(0.0, 10.0);
            vec![v.rewind_command()]
        });
    }

    /// A loop from this marker to the next one.
    pub fn loop_from_marker(&mut self, id: &str) {
        self.edit(|v| v.loop_from_marker(id));
    }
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
        fn new_loops_model() -> UniquePtr<LoopsModel>;
    }

    extern "RustQt" {
        /// The saved loops and markers of the open song as JSON arrays (see `loops::Rows`),
        /// for the drawer page; `suggestedName` is what the save field starts with.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, loops_json, cxx_name = "loopsJson", READ, NOTIFY)]
        #[qproperty(QString, markers_json, cxx_name = "markersJson", READ, NOTIFY)]
        #[qproperty(QString, suggested_name, cxx_name = "suggestedName", READ, NOTIFY)]
        #[qproperty(QString, practice_json, cxx_name = "practiceJson", READ, NOTIFY)]
        type LoopsModel = super::LoopsModelRust;

        /// Follow `player` (connect to its `ticked` signal). Null: ignored.
        ///
        /// # Safety
        /// `player` is null or points to a live `PlayerModel` for the duration of the call
        /// (QML passes the object itself, synchronously, on the GUI thread).
        #[qinvokable]
        unsafe fn sync(self: Pin<&mut LoopsModel>, player: *mut PlayerModel);
    }

    impl cxx_qt::Initialize for LoopsModel {}
}

use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;

/// Rust state behind `LoopsModel`: the rows as last published.
#[derive(Debug, Default)]
pub struct LoopsModelRust {
    rows: Rows,
    loops_json: QString,
    markers_json: QString,
    suggested_name: QString,
    practice_json: QString,
}

impl cxx_qt::Initialize for qobject::LoopsModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let mut r = self.as_mut().rust_mut();
        r.loops_json = QString::from("[]");
        r.markers_json = QString::from("[]");
        r.practice_json = QString::from("{}");
    }
}

impl qobject::LoopsModel {
    /// # Safety
    /// See the bridge: `player` is null or live for the call.
    pub unsafe fn sync(mut self: Pin<&mut Self>, player: *mut crate::player::qobject::PlayerModel) {
        // SAFETY: as `WaveModel::sync`: shared access on the GUI thread from the `ticked`
        // signal, no `Pin<&mut PlayerModel>` is live.
        let Some(model) = (unsafe { player.as_ref() }) else {
            return;
        };
        let Some(p) = model.rust().player() else {
            return;
        };
        let rows = Rows::of(p.view());
        if rows == self.rows {
            return;
        }
        let mut r = self.as_mut().rust_mut();
        let (l, m, s) = (
            rows.loops != r.rows.loops,
            rows.markers != r.rows.markers,
            { rows.suggested != r.rows.suggested },
        );
        r.loops_json = QString::from(&rows.loops);
        r.markers_json = QString::from(&rows.markers);
        r.suggested_name = QString::from(&rows.suggested);
        let pr = rows.practice != r.rows.practice;
        r.practice_json = QString::from(&rows.practice);
        r.rows = rows;
        if l {
            self.as_mut().loops_json_changed();
        }
        if m {
            self.as_mut().markers_json_changed();
        }
        if s {
            self.as_mut().suggested_name_changed();
        }
        if pr {
            self.as_mut().practice_json_changed();
        }
    }
}
