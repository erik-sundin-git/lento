// SPDX-License-Identifier: GPL-3.0-or-later
//! The export drawer page (Q11; SPEC-GUI-014 Export). `ExportOpts` (plain state in
//! `lento-control`) become render settings and a request here (the render side stays out of
//! `control`, ADR 0006); the export itself runs on the worker (`Job::Export`), never on the GUI
//! thread. [`Report`] is what the player shows of the running export; `ExportModel` is the
//! QObject the page binds to.

use std::path::{Path, PathBuf};

use lento_control::i18n::{now, now_args};
use lento_control::train::Gap;
use lento_control::{ExportFmt, ExportOpts, ExportScope, View};
use lento_engine::GapLen;
use lento_render::background::{Request, Update};
use lento_render::{Effects, Format, LoopExport, NameFields, Settings, expand_name};
use lento_types::LoopRegion;

use crate::errtext;

/// The formats the page offers (MP3 needs render's `mp3` feature, which this app does not use).
pub const FORMATS: [ExportFmt; 7] = [
    ExportFmt::Wav16,
    ExportFmt::Wav24,
    ExportFmt::Wav32f,
    ExportFmt::Flac16,
    ExportFmt::Flac24,
    ExportFmt::Ogg,
    ExportFmt::Opus,
];

/// The scopes in page order (whole song, the A-B range once, the loop x N).
pub const SCOPES: [ExportScope; 3] = [ExportScope::Song, ExportScope::Range, ExportScope::Loop];

/// The page's choices as `ExportOpts` (indices out of range fall back to the defaults).
pub fn opts(format: usize, scope: usize, passes: u32) -> ExportOpts {
    ExportOpts {
        fmt: FORMATS.get(format).copied().unwrap_or(ExportFmt::Wav16),
        scope: SCOPES.get(scope).copied().unwrap_or(ExportScope::Song),
        passes,
        ..ExportOpts::default()
    }
}

/// The render side of `ExportOpts`.
pub trait OptsExt {
    fn format(&self) -> Format;
    /// Render settings from these options and the view: speed, pitch, EQ, channel mode and
    /// balance as set in the window; volume only with `apply_volume` (SPEC-EXP-004).
    fn settings(&self, v: &View) -> Result<Settings, String>;
    /// The full output path for `song` (the template expanded next to the song or in `dir`).
    fn target(&self, s: &Settings, song: &Path) -> Result<PathBuf, String>;
}

impl OptsExt for ExportOpts {
    fn format(&self) -> Format {
        use lento_render::Mp3Mode;
        match self.fmt {
            ExportFmt::Wav16 => Format::Wav16,
            ExportFmt::Wav24 => Format::Wav24,
            ExportFmt::Wav32f => Format::Wav32f,
            ExportFmt::Flac16 => Format::Flac16,
            ExportFmt::Flac24 => Format::Flac24,
            ExportFmt::Ogg => Format::Ogg {
                quality: self.ogg_quality.min(10),
            },
            ExportFmt::Opus => Format::Opus {
                kbps: self.opus_kbps.clamp(32, 256),
            },
            ExportFmt::Mp3 => Format::Mp3(Mp3Mode::Vbr(self.mp3_vbr.min(9))),
        }
    }

    fn settings(&self, v: &View) -> Result<Settings, String> {
        let eq = v.eq();
        let mut s = Settings {
            speed: v.speed,
            pitch: v.pitch,
            bypass: v.session.playback.bypass,
            limiter: v.aux.mix.limiter,
            effects: Effects {
                eq_bands: eq.bands,
                eq_preamp_db: eq.preamp_db,
                eq_bypass: eq.bypass,
                channel_mode: v.channel_mode(),
                balance: v.balance(),
                mono: v.aux.mix.mono,
                formant: v.session.playback.formant,
                gain_db: self.apply_volume.then(|| v.volume_db().max(-120.0)),
                fade_in_secs: self.fade_in.clamp(0.0, lento_render::MAX_FADE_SECS),
                fade_out_secs: self.fade_out.clamp(0.0, lento_render::MAX_FADE_SECS),
                normalize_dbfs: self.normalize.then_some(self.normalize_dbfs.min(0.0)),
                ..Effects::default()
            },
            out_rate: self.rate,
            ..Settings::default()
        };
        if self.scope != ExportScope::Song {
            let r = v.region.ok_or_else(|| now("export-need-loop"))?;
            if self.scope == ExportScope::Range {
                s.range = Some((r.a(), Some(r.b())));
            } else {
                s.loop_export = Some(loop_export(self, v, r));
            }
        }
        Ok(s)
    }

    fn target(&self, s: &Settings, song: &Path) -> Result<PathBuf, String> {
        let stem = song
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let f = NameFields::for_settings(&stem, self.format().extension(), s, 1);
        let name = expand_name(&self.template, &f).map_err(|e| errtext::render_error(&e))?;
        let dir = self
            .dir
            .clone()
            .or_else(|| song.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        Ok(dir.join(name))
    }
}

fn loop_export(o: &ExportOpts, v: &View, r: LoopRegion) -> LoopExport {
    let pr = &v.aux.pr;
    let mut x = LoopExport::new(r, o.passes.clamp(1, lento_render::MAX_PASSES));
    // The grid's beat wins; beats per loop is the fallback (SPEC-LOOP-012 AC2).
    x.beat_secs = v.aux.grid.map(|g| g.beat_len()).or_else(|| {
        let n = pr.beats_per_loop.filter(|&n| n > 0)?;
        Some(r.len_secs() / f64::from(n))
    });
    x.pre_roll = pr.pre_roll;
    x.count_in = pr.count_in.min(8);
    x.pre_roll_every_pass = pr.every_pass;
    x.count_in_every_pass = pr.every_pass;
    x.gap = match pr.gap {
        Gap::Secs(s) if s > 0.0 => Some(GapLen::Seconds(s)),
        Gap::Beats(b) if b > 0.0 => Some(GapLen::Beats(b)),
        _ => None,
    };
    x
}

/// The request for `song` with `o` and the view; `Err` says what is missing (translated).
pub fn request(o: &ExportOpts, v: &View, song: Option<&Path>) -> Result<Request, String> {
    let song = song.ok_or_else(|| now("export-need-song"))?.to_path_buf();
    let settings = o.settings(v)?;
    let out = o.target(&settings, &song)?;
    Ok(Request {
        song,
        out,
        settings,
        format: o.format(),
        overwrite: false,
        stems: None,
    })
}

/// What the player knows about the export: progress while it runs, the last outcome after.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Report {
    pub running: bool,
    /// 0..=1 (decoding: the share decoded, 0 when the container reports no length).
    pub progress: f64,
    pub decoding: bool,
    /// The outcome text of the last finished export, translated.
    pub message: String,
    /// Counts finished exports, so a view notices a new outcome.
    pub finished: u64,
}

impl Report {
    /// Folds in one update from the export thread.
    pub fn apply(&mut self, u: Update) {
        match u {
            Update::Decoding(f) => {
                self.decoding = true;
                self.progress = f.unwrap_or(0.0).clamp(0.0, 1.0);
            }
            Update::Progress(p) => {
                self.decoding = false;
                self.progress = p.clamp(0.0, 1.0);
            }
            Update::Done(path) => {
                self.finish(now_args(
                    "export-exported",
                    &[("path", path.display().to_string())],
                ));
            }
            Update::Cancelled => self.finish(now("export-cancelled")),
            Update::Failed(e) => self.finish(now_args(
                "export-failed",
                &[("error", errtext::export_failure(&e))],
            )),
        }
    }

    fn finish(&mut self, message: String) {
        self.running = false;
        self.decoding = false;
        self.message = message;
        self.finished += 1;
    }
}

#[cxx_qt::bridge]
pub mod qobject {
    // SAFETY: only declares cxx-qt-lib's own types; no foreign function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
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
        fn new_export_model() -> UniquePtr<ExportModel>;
    }

    extern "RustQt" {
        /// The export page's state, seen by QML as `ExportModel { }`: the choices (`format`
        /// index into `formatNames()`, `scope` 0 song / 1 A-B range / 2 loop x N, `passes`),
        /// and what `sync(player)` reads back (running, progress, texts).
        #[qobject]
        #[qml_element]
        #[qproperty(i32, format)]
        #[qproperty(i32, scope)]
        #[qproperty(i32, passes)]
        #[qproperty(bool, running)]
        #[qproperty(f64, progress)]
        #[qproperty(bool, decoding)]
        #[qproperty(bool, needs_replace, cxx_name = "needsReplace")]
        #[qproperty(QString, status)]
        #[qproperty(QString, applied)]
        #[qproperty(QString, target)]
        type ExportModel = super::ExportModelRust;

        /// The translated format names, in `format` order.
        #[qinvokable]
        #[cxx_name = "formatNames"]
        fn format_names(self: &ExportModel) -> QStringList;

        /// Read the player's view and export report (connect to its `ticked` signal).
        ///
        /// # Safety
        /// `player` is null or points to a live `PlayerModel` for the duration of the call
        /// (QML passes the object itself, synchronously, on the GUI thread).
        #[qinvokable]
        unsafe fn sync(self: Pin<&mut ExportModel>, player: *mut PlayerModel);

        /// Start the export on the worker. An existing target needs `replace` (else
        /// `needsReplace` turns on and nothing starts). Errors go to `status`.
        ///
        /// # Safety
        /// As `sync`.
        #[qinvokable]
        unsafe fn start(self: Pin<&mut ExportModel>, player: *mut PlayerModel, replace: bool);

        /// Ask the running export to stop (it does within a second, leaving no partial file).
        ///
        /// # Safety
        /// As `sync`.
        #[qinvokable]
        unsafe fn cancel(self: Pin<&mut ExportModel>, player: *mut PlayerModel);

        /// Drop the "replace it?" question.
        #[qinvokable]
        #[cxx_name = "keepExisting"]
        fn keep_existing(self: Pin<&mut ExportModel>);
    }

    impl cxx_qt::Initialize for ExportModel {}
}

use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::{QString, QStringList};

/// Rust state behind `ExportModel`.
#[derive(Debug)]
pub struct ExportModelRust {
    format: i32,
    scope: i32,
    passes: i32,
    running: bool,
    progress: f64,
    decoding: bool,
    needs_replace: bool,
    status: QString,
    applied: QString,
    target: QString,
    /// The last `Report::finished` seen, so an outcome is shown once.
    seen: u64,
}

impl Default for ExportModelRust {
    fn default() -> Self {
        Self {
            format: 0,
            scope: 0,
            passes: 1,
            running: false,
            progress: 0.0,
            decoding: false,
            needs_replace: false,
            status: QString::default(),
            applied: QString::default(),
            target: QString::default(),
            seen: 0,
        }
    }
}

impl cxx_qt::Initialize for qobject::ExportModel {
    fn initialize(self: Pin<&mut Self>) {}
}

/// "Speed 75 %, pitch -2.15 st" for the page.
pub fn applied_text(v: &View) -> String {
    now_args(
        "qt-export-applied",
        &[
            ("speed", format!("{:.0}", v.speed.percent())),
            (
                "pitch",
                format!("{:+.2}", f64::from(v.pitch.total_cents()) / 100.0),
            ),
        ],
    )
}

impl qobject::ExportModel {
    fn opts(&self) -> ExportOpts {
        let r = self.rust();
        opts(
            usize::try_from(r.format).unwrap_or(0),
            usize::try_from(r.scope).unwrap_or(0),
            u32::try_from(r.passes).unwrap_or(1),
        )
    }

    pub fn format_names(&self) -> QStringList {
        let mut l = QStringList::default();
        for f in FORMATS {
            l.append(QString::from(&errtext::export_fmt(f)));
        }
        l
    }

    /// # Safety
    /// See the bridge.
    pub unsafe fn sync(mut self: Pin<&mut Self>, player: *mut qobject::PlayerModel) {
        // SAFETY: null or live (bridge contract); shared access on the GUI thread, from a
        // queued `ticked` call, so no `Pin<&mut PlayerModel>` is live.
        let Some(model) = (unsafe { player.as_ref() }) else {
            return;
        };
        let Some(p) = model.rust().player() else {
            return;
        };
        let rep = p.export_report();
        let o = self.opts();
        let (applied, target) = {
            let v = p.view();
            let target = request(&o, v, p.song_path())
                .map(|r| r.out.display().to_string())
                .unwrap_or_default();
            (applied_text(v), target)
        };
        self.as_mut().set_running(rep.running);
        self.as_mut().set_progress(rep.progress);
        self.as_mut().set_decoding(rep.decoding);
        self.as_mut().set_applied(QString::from(&applied));
        self.as_mut().set_target(QString::from(&target));
        if rep.finished != self.rust().seen {
            self.as_mut().rust_mut().seen = rep.finished;
            self.as_mut().set_status(QString::from(&rep.message));
        }
    }

    /// # Safety
    /// See the bridge.
    pub unsafe fn start(
        mut self: Pin<&mut Self>,
        player: *mut qobject::PlayerModel,
        replace: bool,
    ) {
        // SAFETY: as in `sync`.
        let Some(model) = (unsafe { player.as_ref() }) else {
            return;
        };
        let Some(p) = model.rust().player() else {
            return;
        };
        let o = self.opts();
        let r = p.start_export(&o, replace);
        self.as_mut()
            .set_needs_replace(r == Err(StartError::Exists));
        match r {
            Ok(()) => {
                self.as_mut().set_status(QString::default());
                self.as_mut().set_running(true);
                self.as_mut().set_progress(0.0);
            }
            Err(StartError::Exists) => {}
            Err(StartError::Other(e)) => self.as_mut().set_status(QString::from(&e)),
        }
    }

    /// # Safety
    /// See the bridge.
    pub unsafe fn cancel(self: Pin<&mut Self>, player: *mut qobject::PlayerModel) {
        // SAFETY: as in `sync`.
        if let Some(p) = unsafe { player.as_ref() }.and_then(|m| m.rust().player()) {
            p.cancel_export();
        }
    }

    pub fn keep_existing(mut self: Pin<&mut Self>) {
        self.as_mut().set_needs_replace(false);
        self.set_status(QString::from(&now("export-kept")));
    }
}

/// Why `Player::start_export` did not start.
#[derive(Debug, Clone, PartialEq)]
pub enum StartError {
    /// The target exists and `replace` was off.
    Exists,
    /// Anything else, translated.
    Other(String),
}
