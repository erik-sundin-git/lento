// SPDX-License-Identifier: GPL-3.0-or-later
//! The stems panel, the stem mixer strip and the key label (Q10; SPEC-DSP-041, M7-04, M7-10,
//! M7-08). Plain Rust first (tests use it without Qt), the QObjects `StemsModel` and `KeyModel`
//! at the end.
//!
//! Everything slow runs off the GUI thread: [`Run`] is one `stems` thread per request (cache
//! look-up, model download, split, second pass, FLAC reads, `StemTracks`), which the worker
//! polls (like the export) and whose [`Update`]s reach [`crate::player::Player::done`]. The
//! mixer rows come from `lento_control::mixer`; every change is a `StemAction` through the
//! planner, as in the egui panel (`apps/gui/src/stems_panel.rs`).

// cxx-qt 0.10 generates a public handler type per `#[qsignal]` without `Debug`.
#![allow(missing_debug_implementations)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use lento_control::i18n::{now, now_args};
use lento_control::mixer::StemAction;
use lento_control::stems::{
    self, Backend, Cache, MODELS, ModelDownload, Models, Opened, ProfileInfo, Split,
};
use lento_control::{Action, View};
use lento_engine::{Pcm, StemTracks};

use crate::player::Player;

/// Gain range of a fader, dB (`-60` is off); the planner clamps to the same range.
pub const GAIN_RANGE: (f64, f64) = (-60.0, 6.0);
/// How often a running job reports progress.
const POLL: Duration = Duration::from_millis(50);

/// Where stems are cached, which models and profiles the panel offers, and where the built-in
/// models live. The defaults are the real ones; tests inject fakes and temporary directories.
#[derive(Debug, Clone)]
pub struct StemsSetup {
    pub cache: Option<Cache>,
    /// `None`: the default model directory.
    pub models: Option<Models>,
    /// The choices for a split of the song, the first is the default.
    pub backends: Vec<Backend>,
    /// The choices for a second pass on one stem (ADR 0011).
    pub profiles: Vec<ProfileInfo>,
    /// Q25 test seam: a download that touches no network (see [`FakeDownload`]).
    pub fake_download: Option<FakeDownload>,
}

/// Q25: a model download of `steps` steps of `step_ms` each that then succeeds (and splits
/// with `then`) or fails with `error`. For tests; the real download is `ModelDownload`.
#[derive(Debug, Clone)]
pub struct FakeDownload {
    pub steps: u32,
    pub step_ms: u64,
    pub error: Option<String>,
    pub then: Backend,
}

impl Default for StemsSetup {
    fn default() -> Self {
        let mut backends: Vec<Backend> = MODELS
            .iter()
            .map(|m| Backend::Builtin(m.id.to_owned()))
            .collect();
        backends.push(Backend::Demucs(String::new()));
        backends.push(Backend::AudioSeparator(String::new()));
        StemsSetup {
            cache: stems::default_cache(),
            models: None,
            backends,
            profiles: stems::lead_backing_profiles(),
            fake_download: None,
        }
    }
}

impl StemsSetup {
    /// The backends whose caches are looked at: the known ones plus the choices.
    fn candidates(&self) -> Vec<Backend> {
        let mut v = stems::candidates();
        for b in &self.backends {
            if !v.contains(b) {
                v.push(b.clone());
            }
        }
        v
    }

    fn models(&self) -> Option<Models> {
        self.models.clone().or_else(Models::default_location)
    }
}

/// The name of a split choice in the current language.
pub fn backend_label(b: &Backend) -> String {
    match b {
        Backend::Builtin(m) => now_args("stems-backend-builtin", &[("model", m.clone())]),
        Backend::Demucs(_) => now("stems-backend-demucs"),
        Backend::AudioSeparator(_) | Backend::LeadBacking(_) => {
            now("stems-backend-audio-separator")
        }
        Backend::Fake(n) | Backend::FakeSlow(n, _) | Backend::FakeNested(n) => {
            format!("fake {n}")
        }
    }
}

/// What a request does.
#[derive(Debug, Clone)]
pub enum Kind {
    /// Load the song's cached stems, if any.
    Lookup,
    /// Split the song (cache first); `download` fetches a missing built-in model first.
    Split { backend: Backend, download: bool },
    /// Split the stem `parent` again with `child` (cached stems of the song are the input).
    Resplit { parent: String, child: Backend },
}

/// One request for the `stems` thread.
#[derive(Debug)]
pub struct Request {
    /// The engine's song counter the request belongs to.
    pub song: u64,
    /// The player's run id: results of another (cancelled, older) run are ignored.
    pub run: u64,
    pub path: PathBuf,
    /// The decoded song (not needed for a look-up).
    pub pcm: Option<Pcm>,
    pub setup: StemsSetup,
    /// The session's stems model: looked at first.
    pub model: Option<String>,
    pub kind: Kind,
}

/// What the job is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stage {
    #[default]
    Preparing,
    Downloading,
    Splitting,
}

/// Stems ready for the engine.
pub struct Loaded {
    pub tracks: StemTracks,
    pub names: Vec<String>,
    /// The cache model name the session stores.
    pub model: String,
    pub from_cache: bool,
    pub warning: Option<String>,
}

/// What a request reports.
pub enum Update {
    Stage(Stage),
    /// 0..1 of the current stage.
    Progress(f32),
    Loaded(Box<Loaded>),
    /// A look-up found nothing.
    NoCache,
    /// The selected built-in model is not downloaded: its id and size in MB.
    NeedsModel(String, u64),
    Failed(String),
    Cancelled,
}

impl std::fmt::Debug for Update {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Update::Stage(s) => write!(f, "Stage({s:?})"),
            Update::Progress(p) => write!(f, "Progress({p})"),
            Update::Loaded(l) => write!(f, "Loaded({:?})", l.names),
            Update::NoCache => f.write_str("NoCache"),
            Update::NeedsModel(m, mb) => write!(f, "NeedsModel({m}, {mb})"),
            Update::Failed(e) => write!(f, "Failed({e})"),
            Update::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// A running request. Dropping it cancels and waits for the thread (at most one chunk of the
/// separator, about 0.7 s): the worker thread waits, never the GUI thread, and two model runs
/// never overlap.
#[derive(Debug)]
pub struct Run {
    song: u64,
    run: u64,
    /// Set by the thread when it has ended (tests).
    ended: Arc<AtomicBool>,
    rx: Receiver<Update>,
    cancel: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Run {
    /// Starts the thread. A thread that cannot start gives one `Failed` update.
    pub fn start(req: Request) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (song, run) = (req.song, req.run);
        let ended = Arc::new(AtomicBool::new(false));
        let e = ended.clone();
        let (c, tx2) = (cancel.clone(), tx.clone());
        let handle = std::thread::Builder::new()
            .name("stems".into())
            .spawn(move || {
                if let Err(u) = work(&req, &tx2, &c) {
                    let _ = tx2.send(u);
                }
                e.store(true, Ordering::SeqCst);
            })
            .map_err(|e| {
                let _ = tx.send(Update::Failed(now_args(
                    "stems-split-start-failed",
                    &[("error", e.to_string())],
                )));
            })
            .ok();
        Run {
            song,
            run,
            ended,
            rx,
            cancel,
            handle,
        }
    }

    /// Whether the thread has ended: a flag that stays valid after the run is dropped.
    pub fn ended_flag(&self) -> Arc<AtomicBool> {
        self.ended.clone()
    }

    /// The updates since the last call, and whether the thread has ended (then nothing more
    /// comes).
    pub fn poll(&mut self) -> (Vec<(u64, u64, Update)>, bool) {
        // Sampled first: a thread that ended before this drain has sent everything.
        let ended = self.handle.as_ref().is_none_or(JoinHandle::is_finished);
        let v = self
            .rx
            .try_iter()
            .map(|u| (self.song, self.run, u))
            .collect();
        (v, ended)
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

type Out = Result<(), Update>;

fn work(req: &Request, tx: &Sender<Update>, cancel: &AtomicBool) -> Out {
    let send = |u: Update| {
        let _ = tx.send(u);
    };
    let Some(cache) = req.setup.cache.clone() else {
        return Err(if matches!(req.kind, Kind::Lookup) {
            Update::NoCache
        } else {
            Update::Failed(now("stems-no-cache"))
        });
    };
    let id = lento_session::fast_id(&req.path)
        .map_err(|e| Update::Failed(now_args("stems-cannot-read", &[("error", e.to_string())])))?;
    let candidates = req.setup.candidates();
    let found =
        |cache: &Cache| stems::find_cached(cache, &id, candidates.clone(), req.model.as_deref());
    let loaded = |s: &stems::SongStems, model: String, from_cache, warning| {
        s.tracks().map_err(Update::Failed).map(|tracks| {
            Update::Loaded(Box::new(Loaded {
                tracks,
                names: s.names(),
                model,
                from_cache,
                warning,
            }))
        })
    };
    let stop = || cancel.load(Ordering::Relaxed);
    let models = req.setup.models();
    match &req.kind {
        Kind::Lookup => {
            let (s, model) = found(&cache).ok_or(Update::NoCache)?;
            let u = loaded(&s, model, true, None)?;
            if stop() {
                return Err(Update::Cancelled);
            }
            send(u);
        }
        Kind::Split { backend, download } => {
            let mut backend = backend;
            send(Update::Stage(Stage::Preparing));
            let pcm = req
                .pcm
                .clone()
                .ok_or_else(|| Update::Failed(now("stems-no-song")))?;
            if !pcm.is_complete() {
                return Err(Update::Failed(now("stems-still-decoding")));
            }
            if let Backend::Builtin(m) = backend
                && let Some(store) = models.as_ref()
                && stems::model_path(store, m).is_none()
            {
                let mb = MODELS
                    .iter()
                    .find(|i| i.id == m.as_str())
                    .map_or(0, |i| i.size.div_ceil(1_000_000));
                if !*download {
                    return Err(Update::NeedsModel(m.clone(), mb));
                }
                if let Some(f) = &req.setup.fake_download {
                    fake_download(f, tx, cancel)?; // Q25
                    backend = &f.then;
                } else {
                    download_model(store, m, tx, cancel)?;
                }
            }
            match stems::open_in(&cache, &id, backend, pcm, models.as_ref())
                .map_err(Update::Failed)?
            {
                Opened::Cached(s) => send(loaded(&s, backend.cache_model(), true, None)?),
                Opened::Splitting(split) => {
                    let model = split.model().to_owned();
                    send(split_run(split, model, tx, cancel)?);
                }
            }
        }
        Kind::Resplit { parent, child } => {
            send(Update::Stage(Stage::Preparing));
            let (song, model) =
                found(&cache).ok_or_else(|| Update::Failed(now("stems-no-split")))?;
            let song_backend = candidates
                .iter()
                .find(|b| b.cache_model() == model)
                .ok_or_else(|| Update::Failed(now("stems-no-split")))?;
            let split = stems::start_nested(
                &cache,
                &id,
                song_backend,
                &song,
                parent,
                child,
                models.as_ref(),
            )
            .map_err(Update::Failed)?;
            send(split_run(split, model, tx, cancel)?);
        }
    }
    Ok(())
}

/// Follows `split` to its end (reporting progress, honouring `cancel`); the stems it gives.
fn split_run(
    split: Split,
    model: String,
    tx: &Sender<Update>,
    cancel: &AtomicBool,
) -> Result<Update, Update> {
    let _ = tx.send(Update::Stage(Stage::Splitting));
    while !split.is_finished() {
        if cancel.load(Ordering::Relaxed) {
            split.cancel();
            let _ = split.finish();
            return Err(Update::Cancelled);
        }
        let _ = tx.send(Update::Progress(split.progress()));
        std::thread::sleep(POLL);
    }
    let (s, warning) = split.finish().map_err(Update::Failed)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(Update::Cancelled);
    }
    let tracks = s.tracks().map_err(Update::Failed)?;
    Ok(Update::Loaded(Box::new(Loaded {
        tracks,
        names: s.names(),
        model,
        from_cache: false,
        warning,
    })))
}

// Q25
fn fake_download(f: &FakeDownload, tx: &Sender<Update>, cancel: &AtomicBool) -> Out {
    let _ = tx.send(Update::Stage(Stage::Downloading));
    for i in 1..=f.steps {
        std::thread::sleep(Duration::from_millis(f.step_ms));
        if cancel.load(Ordering::Relaxed) {
            return Err(Update::Cancelled);
        }
        let _ = tx.send(Update::Progress(i as f32 / f.steps as f32));
    }
    f.error.clone().map_or(Ok(()), |e| Err(Update::Failed(e)))
}

fn download_model(store: &Models, id: &str, tx: &Sender<Update>, cancel: &AtomicBool) -> Out {
    let _ = tx.send(Update::Stage(Stage::Downloading));
    let d = ModelDownload::start(store.clone(), id).map_err(Update::Failed)?;
    while !d.is_finished() {
        if cancel.load(Ordering::Relaxed) {
            d.cancel();
            let _ = d.finish();
            return Err(Update::Cancelled);
        }
        let _ = tx.send(Update::Progress(d.progress()));
        std::thread::sleep(POLL);
    }
    d.finish().map(|_| ()).map_err(Update::Failed)
}

/// What the player shows of the stems job and the loaded stems.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// The id of the current run; cancelling or starting another bumps it.
    pub run: u64,
    pub busy: bool,
    pub stage: Stage,
    pub progress: f32,
    /// The stem being split again, while that runs.
    pub resplit: Option<String>,
    /// Model and whether the stems came from the cache.
    pub loaded: Option<(String, bool)>,
    pub error: Option<String>,
    /// The built-in model to download and its size in MB.
    pub needs_model: Option<(String, u64)>,
    /// Q25: the offer a running download came from; back after a failure.
    pub offered: Option<(String, u64)>,
}

impl State {
    /// A job starts.
    pub fn begin(&mut self, resplit: Option<String>) {
        self.busy = true;
        self.stage = Stage::Preparing;
        self.progress = 0.0;
        self.resplit = resplit;
        self.error = None;
        self.offered = self.needs_model.take().or(self.offered.take());
    }

    /// Applies one update of the running job; the stems to load, if it brought some.
    pub fn apply(&mut self, u: Update) -> Option<Box<Loaded>> {
        match u {
            Update::Stage(s) => {
                self.stage = s;
                self.progress = 0.0;
            }
            Update::Progress(p) => self.progress = p.clamp(0.0, 1.0),
            Update::Loaded(l) => {
                self.busy = false;
                self.offered = None;
                self.loaded = Some((l.model.clone(), l.from_cache));
                return Some(l);
            }
            Update::NoCache | Update::Cancelled => self.busy = false,
            Update::NeedsModel(id, mb) => {
                self.busy = false;
                self.needs_model = Some((id, mb));
            }
            Update::Failed(e) => {
                self.busy = false;
                if self.stage == Stage::Downloading {
                    self.needs_model = self.offered.take(); // Q25: offer it again
                }
                self.error = Some(e);
            }
        }
        None
    }
}

/// `vocals` -> "vocals" in the current language; `vocals/lead` -> "lead"; others unchanged.
pub fn stem_label(name: &str) -> String {
    let last = name.rsplit('/').next().unwrap_or(name);
    match last {
        "vocals" | "drums" | "bass" | "other" | "lead" | "backing" => now(&format!("stem-{last}")),
        _ => last.to_owned(),
    }
}

/// A built-in preset's name in the current language.
fn preset_label(name: &str) -> String {
    match name {
        "no bass" => now("stem-preset-no-bass"),
        "bass only" => now("stem-preset-bass-only"),
        "no drums" => now("stem-preset-no-drums"),
        "drums + bass" => now("stem-preset-drums-bass"),
        _ => name.to_owned(),
    }
}

/// One stem of the mixer strip.
#[derive(Debug, Clone, PartialEq)]
pub struct StemRow {
    /// The stem's name (`vocals/lead` for a second-pass stem).
    pub name: String,
    pub label: String,
    /// 0 for a stem of the model, 1 for a second-pass stem.
    pub depth: usize,
    pub gain_db: f64,
    pub gain_text: String,
    pub mute: bool,
    pub solo: bool,
    pub selected: bool,
}

/// The mixer rows of the loaded stems (none without stems).
pub fn rows(view: &View) -> Vec<StemRow> {
    let Some(m) = view.aux.stems.as_ref() else {
        return vec![];
    };
    let mix = &view.session.stems;
    m.rows(mix)
        .into_iter()
        .map(|r| {
            let gain = mix.get(&r.name).map_or(0.0, |s| f64::from(s.gain_db));
            StemRow {
                label: stem_label(&r.name),
                depth: r.name.matches('/').count(),
                gain_db: if gain.is_nan() {
                    0.0
                } else {
                    gain.clamp(GAIN_RANGE.0, GAIN_RANGE.1)
                },
                gain_text: r.gain,
                mute: r.mute,
                solo: r.solo,
                selected: r.selected,
                name: r.name,
            }
        })
        .collect()
}

/// The names of the mixer presets (built-ins that fit the stems, then the user's).
pub fn preset_names(view: &View) -> Vec<String> {
    view.aux.stems.as_ref().map_or_else(Vec::new, |m| {
        m.presets(&view.session.stems)
            .iter()
            .map(|p| preset_label(&p.name))
            .collect()
    })
}

fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if c.is_control() => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The rows as a JSON array, for QML (`name label depth gain gainText mute solo selected`).
pub fn rows_json(rows: &[StemRow]) -> String {
    let items: Vec<String> = rows
        .iter()
        .map(|r| {
            format!(
                "{{\"name\":{},\"label\":{},\"depth\":{},\"gain\":{},\"gainText\":{},\"mute\":{},\"solo\":{},\"selected\":{}}}",
                quote(&r.name),
                quote(&r.label),
                r.depth,
                r.gain_db,
                quote(&r.gain_text),
                r.mute,
                r.solo,
                r.selected
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// A list of strings as a JSON array.
pub fn strings_json(v: &[String]) -> String {
    let items: Vec<String> = v.iter().map(|s| quote(s)).collect();
    format!("[{}]", items.join(","))
}

/// One panel command by name (like `mix::apply`). `row` is the stem's index in the strip,
/// `value` an index or a level. Names: `split` (value = choice), `download` (value = choice),
/// `cancel`, `resplit` (row = stem, value = profile), `gain` (row, value = dB), `mute`,
/// `solo` (row), `reset`, `preset` (value = 1-based). False for an unknown name or index.
pub fn apply(p: &mut Player, name: &str, row: i32, value: f64) -> bool {
    let idx = |n: f64, len: usize| (n >= 0.0 && (n as usize) < len).then_some(n as usize);
    match name {
        "split" | "download" => {
            let Some(backend) = p
                .stems_setup()
                .and_then(|s| idx(value, s.backends.len()).map(|i| s.backends[i].clone()))
            else {
                return false;
            };
            p.start_stems(Kind::Split {
                backend,
                download: name == "download",
            });
        }
        "cancel" => p.cancel_stems(),
        "resplit" => {
            let parent = p
                .view()
                .aux
                .stems
                .as_ref()
                .and_then(|m| usize::try_from(row).ok().and_then(|i| m.names().get(i)))
                .filter(|n| !n.contains('/'))
                .cloned();
            let child = p
                .stems_setup()
                .and_then(|s| idx(value, s.profiles.len()).map(|i| s.profiles[i].backend.clone()));
            let (Some(parent), Some(child)) = (parent, child) else {
                return false;
            };
            p.start_stems(Kind::Resplit { parent, child });
        }
        "gain" | "mute" | "solo" => {
            let Some(r) = rows(p.view())
                .get(usize::try_from(row).unwrap_or(usize::MAX))
                .cloned()
            else {
                return false;
            };
            let act = match name {
                "gain" => {
                    let g = value.clamp(GAIN_RANGE.0, GAIN_RANGE.1);
                    StemAction::Gain((g - r.gain_db) as f32)
                }
                "mute" => StemAction::Mute,
                _ => StemAction::Solo,
            };
            // The planner acts on the selected stem.
            p.edit_view(|v| {
                if let Some(m) = v.aux.stems.as_mut() {
                    m.sel = row as usize;
                }
            });
            p.apply_action(Action::Stem(act));
        }
        "reset" => p.apply_action(Action::Stem(StemAction::Reset)),
        "preset" => {
            if idx(value - 1.0, preset_names(p.view()).len()).is_none() {
                return false;
            }
            p.apply_action(Action::Stem(StemAction::Preset(value as u8)));
        }
        _ => return false,
    }
    true
}

// One localized spelling per chromatic pitch class: the analyser detects no enharmonic spelling.
const NOTE_IDS: [&str; 12] = [
    "key-note-c",
    "key-note-c-sharp",
    "key-note-d",
    "key-note-d-sharp",
    "key-note-e",
    "key-note-f",
    "key-note-f-sharp",
    "key-note-g",
    "key-note-g-sharp",
    "key-note-a",
    "key-note-a-sharp",
    "key-note-b",
];

/// "C major", "F# minor", "H-dur", etc. in the current language.
pub fn key_name(tonic: u8, minor: bool) -> String {
    let note = now(NOTE_IDS[usize::from(tonic) % 12]);
    now_args(
        if minor { "key-minor" } else { "key-major" },
        &[("note", note)],
    )
}

/// The key label for a detected `key` and the pitch shift in semitones (rounded): "Key: C
/// major" or "Key: C major → D major"; empty without a key.
pub fn key_label(key: Option<(u8, bool)>, pitch: f64) -> String {
    let Some((tonic, minor)) = key else {
        return String::new();
    };
    let from = key_name(tonic, minor);
    let shift = pitch.round() as i64;
    if shift.rem_euclid(12) == 0 {
        return now_args("key-label", &[("key", from)]);
    }
    let to = key_name((i64::from(tonic) + shift).rem_euclid(12) as u8, minor);
    now_args("key-label-shifted", &[("key", from), ("shifted", to)])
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
        include!("lento-gui/src/player.cxxqt.h");
        type PlayerModel = crate::player::qobject::PlayerModel;
    }

    // Creating QObjects from Rust (presenter tests).
    // SAFETY: cxx-qt-lib's `make_unique` takes no arguments and returns an owned object.
    #[namespace = "rust::cxxqtlib1"]
    unsafe extern "C++" {
        include!("cxx-qt-lib/common.h");
        #[cxx_name = "make_unique"]
        fn new_stems_model() -> UniquePtr<StemsModel>;
        #[cxx_name = "make_unique"]
        fn new_key_model() -> UniquePtr<KeyModel>;
    }

    extern "RustQt" {
        /// The stems panel and strip, seen by QML as `StemsModel { }`. Call `sync(player)` from
        /// `PlayerModel.ticked`; commands go through `PlayerModel.stemsAct`. `rows`, `presets`,
        /// `backends` and `profiles` are JSON arrays (see `stems::rows_json`).
        #[qobject]
        #[qml_element]
        #[qproperty(bool, busy, READ, WRITE, NOTIFY)]
        #[qproperty(f64, progress, READ, WRITE, NOTIFY)]
        #[qproperty(QString, stage, cxx_name = "stageText", READ, WRITE, NOTIFY)]
        #[qproperty(QString, error, READ, WRITE, NOTIFY)]
        #[qproperty(bool, loaded, READ, WRITE, NOTIFY)]
        #[qproperty(QString, cache_text, cxx_name = "cacheText", READ, WRITE, NOTIFY)]
        #[qproperty(QString, download_text, cxx_name = "downloadText", READ, WRITE, NOTIFY)]
        #[qproperty(QString, rows, READ, WRITE, NOTIFY)]
        #[qproperty(QString, presets, READ, WRITE, NOTIFY)]
        #[qproperty(QString, backends, READ, WRITE, NOTIFY)]
        #[qproperty(QString, profiles, READ, WRITE, NOTIFY)]
        type StemsModel = super::StemsModelRust;

        /// Read the state from `player`. Null: ignored.
        ///
        /// # Safety
        /// `player` is null or a live `PlayerModel` for the call (QML passes the object
        /// itself, synchronously, on the GUI thread, not from inside one of its own calls).
        #[qinvokable]
        unsafe fn sync(self: Pin<&mut StemsModel>, player: *mut PlayerModel);
    }

    extern "RustQt" {
        /// The detected key and the key after the pitch shift as one label (empty without a
        /// key), seen by QML as `KeyModel { }`; `sync(player)` from `PlayerModel.ticked`.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, label, READ, WRITE, NOTIFY)]
        type KeyModel = super::KeyModelRust;

        /// # Safety
        /// As `StemsModel::sync`.
        #[qinvokable]
        unsafe fn sync(self: Pin<&mut KeyModel>, player: *mut PlayerModel);
    }
}

use core::pin::Pin;
use cxx_qt_lib::QString;

/// The properties as last shown.
#[derive(Debug, Default)]
pub struct StemsModelRust {
    busy: bool,
    progress: f64,
    stage: QString,
    error: QString,
    loaded: bool,
    cache_text: QString,
    download_text: QString,
    rows: QString,
    presets: QString,
    backends: QString,
    profiles: QString,
}

/// The label as last shown.
#[derive(Debug, Default)]
pub struct KeyModelRust {
    label: QString,
}

/// The status line of the busy job, e.g. "Splitting 42%".
fn stage_text(s: &State) -> String {
    let percent = format!("{:.0}", s.progress * 100.0);
    match (s.stage, &s.resplit) {
        (Stage::Preparing, _) => now("stems-preparing"),
        (Stage::Downloading, _) => now_args("stems-downloading", &[("percent", percent)]),
        (Stage::Splitting, None) => now_args("stems-splitting", &[("percent", percent)]),
        (Stage::Splitting, Some(stem)) => now_args(
            "stems-resplitting",
            &[("stem", stem_label(stem)), ("percent", percent)],
        ),
    }
}

/// "No stems yet", "Stems loaded from the cache (model)", "Stems ready (model)".
fn cache_text(s: &State) -> String {
    match &s.loaded {
        None => now("stems-state-none"),
        Some((model, true)) => now_args("stems-state-cached", &[("model", model.clone())]),
        Some((model, false)) => now_args("stems-state-ready", &[("model", model.clone())]),
    }
}

/// Sets a property only when it changed (the setters would emit anyway).
macro_rules! upd {
    ($s:expr, $get:ident, $set:ident, $v:expr) => {{
        let v = $v;
        if *$s.$get() != v {
            $s.as_mut().$set(v);
        }
    }};
}

impl qobject::StemsModel {
    /// # Safety
    /// See the bridge.
    pub unsafe fn sync(mut self: Pin<&mut Self>, player: *mut crate::player::qobject::PlayerModel) {
        use cxx_qt::CxxQtType;
        // SAFETY: null or live, GUI thread, shared access only (see the bridge).
        let Some(model) = (unsafe { player.as_ref() }) else {
            return;
        };
        let Some(p) = model.rust().player() else {
            return;
        };
        let s = p.stems_state();
        let rows = rows(p.view());
        self.as_mut().set_busy(s.busy);
        self.as_mut().set_progress(f64::from(s.progress));
        let t = QString::from(&if s.busy { stage_text(s) } else { String::new() });
        upd!(self, stage, set_stage, t);
        let e = QString::from(s.error.as_deref().unwrap_or_default());
        upd!(self, error, set_error, e);
        self.as_mut().set_loaded(!rows.is_empty());
        let t = QString::from(&cache_text(s));
        upd!(self, cache_text, set_cache_text, t);
        let d = s.needs_model.as_ref().map_or_else(String::new, |(_, mb)| {
            now_args("stems-download-model", &[("mb", mb.to_string())])
        });
        let d = QString::from(&d);
        upd!(self, download_text, set_download_text, d);
        let r = QString::from(&rows_json(&rows));
        upd!(self, rows, set_rows, r);
        let pr = QString::from(&strings_json(&preset_names(p.view())));
        upd!(self, presets, set_presets, pr);
        if let Some(setup) = p.stems_setup() {
            let b: Vec<String> = setup.backends.iter().map(backend_label).collect();
            let b = QString::from(&strings_json(&b));
            upd!(self, backends, set_backends, b);
            let pf: Vec<String> = setup.profiles.iter().map(|i| i.label.clone()).collect();
            let pf = QString::from(&strings_json(&pf));
            upd!(self, profiles, set_profiles, pf);
        }
    }
}

impl qobject::KeyModel {
    /// # Safety
    /// See the bridge.
    pub unsafe fn sync(mut self: Pin<&mut Self>, player: *mut crate::player::qobject::PlayerModel) {
        use cxx_qt::CxxQtType;
        // SAFETY: null or live, GUI thread, shared access only (see the bridge).
        let Some(model) = (unsafe { player.as_ref() }) else {
            return;
        };
        let Some(p) = model.rust().player() else {
            return;
        };
        let t = QString::from(&key_label(p.key(), p.shown().pitch));
        upd!(self, label, set_label, t);
    }
}
