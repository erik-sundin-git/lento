// SPDX-License-Identifier: GPL-3.0-or-later
//! The Stems tab (M5-09a; SPEC-DSP-041 AC4/AC7/AC8/AC10): split the open song into stems with
//! progress and cancel, download the built-in model, and mix the stems. Everything slow
//! (`open`, `finish`, `tracks`, the model download) runs on worker threads; the UI thread only
//! polls handles and draws. The mixer rows come from `control::mixer`; every change is a
//! `StemAction` through the planner.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use lento_control::mixer::StemAction;
use lento_control::stems::{
    self, Backend, Cache, DEFAULT_MODEL_ID, ModelDownload, Models, Opened, Split,
};
use lento_control::{Action, View};
use lento_engine::{Engine, StemTracks};
use lento_render::StemPcm;

use crate::theme::{MIN_CONTROL, Tokens};
use crate::transport::dispatch;

/// Gain range of a fader in dB (`-60` is off).
const GAIN_RANGE: std::ops::RangeInclusive<f32> = -60.0..=6.0;
/// How often a running job repaints the UI.
const REPAINT: std::time::Duration = std::time::Duration::from_millis(100);

/// Where stems are cached, which backend splits, and where the built-in models live. The
/// defaults are the real ones; tests inject a fake backend and temporary directories.
#[derive(Debug, Clone)]
pub struct StemsSetup {
    pub cache: Option<Cache>,
    pub backend: Backend,
    /// None: the default model directory.
    pub models: Option<Models>,
    /// Test seam: a download that touches no network (see [`FakeDownload`]).
    pub fake_download: Option<FakeDownload>,
}

/// A model download that runs `steps` steps of `step_ms` each, then succeeds (and splits with
/// `then`) or fails with `error`. For tests; the real download is `ModelDownload`.
#[derive(Debug, Clone)]
pub struct FakeDownload {
    pub steps: u32,
    pub step_ms: u64,
    pub error: Option<String>,
    pub then: Backend,
}

/// A running download: the real one, or the test fake.
enum Download {
    Real(ModelDownload),
    Fake {
        progress: Arc<AtomicU32>,
        _cancel: CancelOnDrop,
        handle: std::thread::JoinHandle<Result<(), String>>,
    },
}

impl Download {
    fn fake(f: &FakeDownload) -> Self {
        let progress = Arc::new(AtomicU32::new(0f32.to_bits()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p, c, f) = (progress.clone(), cancel.clone(), f.clone());
        let handle = std::thread::spawn(move || {
            for i in 1..=f.steps {
                std::thread::sleep(std::time::Duration::from_millis(f.step_ms));
                if c.load(Ordering::Relaxed) {
                    return Err(tr!("stems-download-cancelled"));
                }
                p.store((i as f32 / f.steps as f32).to_bits(), Ordering::Relaxed);
            }
            f.error.map_or(Ok(()), Err)
        });
        Self::Fake {
            progress,
            _cancel: CancelOnDrop(cancel),
            handle,
        }
    }

    fn progress(&self) -> f32 {
        match self {
            Self::Real(d) => d.progress(),
            Self::Fake { progress, .. } => f32::from_bits(progress.load(Ordering::Relaxed)),
        }
    }

    fn is_finished(&self) -> bool {
        match self {
            Self::Real(d) => d.is_finished(),
            Self::Fake { handle, .. } => handle.is_finished(),
        }
    }

    fn finish(self) -> Result<(), String> {
        match self {
            Self::Real(d) => d.finish().map(|_| ()),
            Self::Fake { handle, .. } => handle
                .join()
                .unwrap_or_else(|_| Err(tr!("stems-download-stopped"))),
        }
    }
}

/// Sets the flag when dropped (a dropped fake download is a cancelled one).
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Default for StemsSetup {
    fn default() -> Self {
        Self {
            cache: stems::default_cache(),
            backend: Backend::Builtin(DEFAULT_MODEL_ID.to_owned()),
            models: None,
            fake_download: None,
        }
    }
}

impl StemsSetup {
    /// The song's cached stems, the session's `model` first (the configured backend is tried
    /// as well as the known ones). Does file I/O.
    pub fn cached(&self, song: &Path, model: Option<&str>) -> Option<(stems::SongStems, String)> {
        let cache = self.cache.as_ref()?;
        let id = lento_session::fast_id(song).ok()?;
        let mut backends = stems::candidates();
        if !backends.contains(&self.backend) {
            backends.push(self.backend.clone());
        }
        stems::find_cached(cache, &id, backends, model)
    }

    fn models(&self) -> Option<Models> {
        self.models.clone().or_else(Models::default_location)
    }

    /// The built-in model's id and size in MB when it is selected but not downloaded.
    fn missing_model(&self) -> Option<u64> {
        let Backend::Builtin(id) = &self.backend else {
            return None;
        };
        let info = stems::MODELS.iter().find(|m| m.id == id.as_str())?;
        stems::model_path(&self.models()?, id)
            .is_none()
            .then(|| info.size.div_ceil(1_000_000))
    }
}

/// Stems ready for the engine (built off the UI thread).
pub(crate) struct Loaded {
    tracks: StemTracks,
    names: Vec<String>,
    model: String,
    warning: Option<String>,
}

/// A cached-stems look-up running for the song with engine key `key` (see `start_cached`).
pub(crate) struct CachedLoad {
    key: u64,
    rx: Reply<Option<Loaded>>,
}

/// Looks for the song's cached stems and builds their tracks on a worker thread (the file
/// reads and the FLAC decode never run on the UI thread). `None` in the reply: no cache.
pub(crate) fn start_cached(
    setup: &StemsSetup,
    song: &Path,
    model: Option<String>,
    key: u64,
) -> CachedLoad {
    let (setup, song) = (setup.clone(), song.to_owned());
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("stems-cached".into())
        .spawn(move || {
            let r = match setup.cached(&song, model.as_deref()) {
                None => Ok(None),
                Some((stems, model)) => stems.tracks().map(|tracks| {
                    Some(Loaded {
                        tracks,
                        names: stems.names(),
                        model,
                        warning: None,
                    })
                }),
            };
            let _ = tx.send(r);
        });
    // A failed spawn drops the sender: the panel sees "disconnected" and shows an error.
    let _ = spawned;
    CachedLoad { key, rx }
}

enum Started {
    Split(Split),
    Ready(Loaded),
}

type Reply<T> = Receiver<Result<T, String>>;

enum Job {
    Idle,
    /// `open` is running (cache look-up, model load).
    Starting(Reply<Started>),
    Splitting(Split),
    /// `finish` and `tracks` are running.
    Loading(Reply<Option<Loaded>>),
    Downloading(Download),
    Failed(String),
}

/// The tab's state.
pub struct StemsPanel {
    job: Job,
    /// The engine's song key the current job belongs to (a result for another song is dropped).
    key: u64,
    /// The song key last seen (a change resets a job that belongs to the old song).
    seen: u64,
    status: Option<String>,
    /// The shared 16-bit stems the engine plays (an `Arc` clone, no samples copied), for the
    /// export (M5-09b). Set when stems load, cleared when the song changes.
    pcm: Option<StemPcm>,
}

impl Default for StemsPanel {
    fn default() -> Self {
        Self {
            job: Job::Idle,
            key: 0,
            seen: 0,
            status: None,
            pcm: None,
        }
    }
}

impl Drop for StemsPanel {
    fn drop(&mut self) {
        self.reset();
    }
}

impl std::fmt::Debug for StemsPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StemsPanel").finish_non_exhaustive()
    }
}

fn load(split: Split) -> Result<Option<Loaded>, String> {
    let model = split.model().to_owned();
    let (stems, warning) = split.finish()?;
    Ok(Some(Loaded {
        tracks: stems.tracks()?,
        names: stems.names(),
        model,
        warning,
    }))
}

impl StemsPanel {
    /// A split or download is running (the app keeps repainting).
    pub fn busy(&self) -> bool {
        !matches!(self.job, Job::Idle | Job::Failed(_))
    }

    /// The stems loaded for the open song, shared with the engine (for the export).
    pub fn pcm(&self) -> Option<&StemPcm> {
        self.pcm.as_ref()
    }

    /// The panel's latest message for the status line, once.
    pub fn take_status(&mut self) -> Option<String> {
        self.status.take()
    }

    fn fail(&mut self, e: String) {
        self.status = Some(e.clone());
        self.job = Job::Failed(e);
    }

    /// Back to "Split stems"; a running split is stopped.
    fn reset(&mut self) {
        if let Job::Splitting(s) = std::mem::replace(&mut self.job, Job::Idle) {
            abandon(s);
        }
    }

    /// Per frame: follow the job, and hand finished stems to the engine. `pending` is the
    /// cached-stems look-up the song switch started, if any.
    pub(crate) fn tick(
        &mut self,
        ctx: &egui::Context,
        view: &mut View,
        engine: &Engine,
        pending: Option<CachedLoad>,
        song: Option<&Path>,
        setup: &StemsSetup,
    ) {
        let now = engine.snapshot().song;
        if now != self.seen {
            self.seen = now;
            self.pcm = None;
            // Another song: its stems are not this job's. A model download is not tied to a song.
            if !matches!(self.job, Job::Downloading(_)) {
                self.reset();
            }
        }
        if let Some(p) =
            pending.filter(|p| p.key == now && !matches!(self.job, Job::Downloading(_)))
        {
            self.reset();
            (self.key, self.job) = (p.key, Job::Loading(p.rx));
        }
        match std::mem::replace(&mut self.job, Job::Idle) {
            Job::Starting(rx) => match rx.try_recv() {
                Ok(Ok(Started::Split(s))) => self.job = Job::Splitting(s),
                Ok(Ok(Started::Ready(l))) => self.ready(view, engine, l),
                Ok(Err(e)) => self.fail(e),
                Err(TryRecvError::Empty) => self.job = Job::Starting(rx),
                Err(TryRecvError::Disconnected) => self.fail(tr!("stems-split-stopped")),
            },
            Job::Splitting(s) if s.is_finished() => {
                let (tx, rx) = mpsc::channel();
                let spawned = std::thread::Builder::new()
                    .name("stems-finish".into())
                    .spawn(move || {
                        let _ = tx.send(load(s));
                    });
                match spawned {
                    Ok(_) => self.job = Job::Loading(rx),
                    Err(e) => self.fail(tr!("stems-split-finish-failed", "error" => e)),
                }
            }
            Job::Loading(rx) => match rx.try_recv() {
                Ok(Ok(Some(l))) => self.ready(view, engine, l),
                Ok(Ok(None)) => {}
                Ok(Err(e)) => self.fail(e),
                Err(TryRecvError::Empty) => self.job = Job::Loading(rx),
                Err(TryRecvError::Disconnected) => self.fail(tr!("stems-split-stopped")),
            },
            Job::Downloading(d) if d.is_finished() => match d.finish() {
                Ok(()) => {
                    // The user asked for a split: go on with it.
                    self.status = Some(tr!("stems-model-downloaded"));
                    let then = setup.fake_download.as_ref().map(|f| StemsSetup {
                        backend: f.then.clone(),
                        ..setup.clone()
                    });
                    self.split(engine, song.map(Into::into), then.as_ref().unwrap_or(setup));
                }
                Err(e) => self.fail(e),
            },
            other => self.job = other,
        }
        if self.busy() {
            ctx.request_repaint_after(REPAINT);
        }
    }

    fn ready(&mut self, view: &mut View, engine: &Engine, l: Loaded) {
        if self.key != engine.snapshot().song {
            return; // stems of a song that is no longer open
        }
        self.pcm = Some(l.tracks.pcm().clone());
        lento_control::session::load_stems(engine, view, l.tracks, l.names, &l.model);
        view.aux.dirty = true;
        self.status = Some(l.warning.unwrap_or_else(|| tr!("stems-ready")));
    }

    /// Starts a split of the open song on a worker thread.
    fn split(&mut self, engine: &Engine, song: Option<PathBuf>, setup: &StemsSetup) {
        let (Some(file), Some(pcm), Some(cache)) = (song, engine.song_pcm(), setup.cache.clone())
        else {
            return self.fail(tr!("stems-no-song"));
        };
        if !pcm.is_complete() {
            return self.fail(tr!("stems-still-decoding"));
        }
        let (backend, models) = (setup.backend.clone(), setup.models.clone());
        self.key = engine.snapshot().song;
        let (tx, rx) = mpsc::channel();
        let run = move || -> Result<Started, String> {
            let id = lento_session::fast_id(&file)
                .map_err(|e| tr!("stems-cannot-read", "error" => e))?;
            match stems::open_in(&cache, &id, &backend, pcm, models.as_ref())? {
                Opened::Splitting(s) => Ok(Started::Split(s)),
                Opened::Cached(s) => Ok(Started::Ready(Loaded {
                    tracks: s.tracks()?,
                    names: s.names(),
                    model: backend.cache_model(),
                    warning: None,
                })),
            }
        };
        let spawned = std::thread::Builder::new()
            .name("stems-start".into())
            .spawn(move || {
                // The receiver is gone when the user cancelled or left the song: stop the split.
                if let Err(e) = tx.send(run())
                    && let Ok(Started::Split(s)) = e.0
                {
                    abandon(s);
                }
            });
        match spawned {
            Ok(_) => self.job = Job::Starting(rx),
            Err(e) => self.fail(tr!("stems-split-start-failed", "error" => e)),
        }
    }

    fn download(&mut self, setup: &StemsSetup) {
        if let Some(f) = &setup.fake_download {
            self.job = Job::Downloading(Download::fake(f));
            return;
        }
        let Backend::Builtin(id) = &setup.backend else {
            return;
        };
        let started = setup
            .models()
            .ok_or_else(|| tr!("stems-no-data-dir"))
            .and_then(|m| ModelDownload::start(m, id));
        match started {
            Ok(d) => self.job = Job::Downloading(Download::Real(d)),
            Err(e) => self.fail(e),
        }
    }

    /// The tab.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &mut View,
        engine: &Engine,
        song: Option<&Path>,
        setup: &StemsSetup,
        t: &Tokens,
    ) {
        if view.aux.stems.is_some() {
            return mixer(ui, view, engine, t);
        }
        let Some(song) = song else {
            ui.weak(tr!("stems-open-song"));
            return;
        };
        match &self.job {
            Job::Idle => {
                if button(ui, &tr!("stems-split")) {
                    self.split(engine, Some(song.into()), setup);
                }
            }
            Job::Starting(_) | Job::Loading(_) => {
                ui.add(
                    egui::ProgressBar::new(1.0)
                        .text(tr!("stems-preparing"))
                        .animate(true),
                );
                if button(ui, &tr!("stems-cancel")) {
                    self.reset();
                }
            }
            Job::Splitting(s) => {
                let p = s.progress();
                ui.add(
                    egui::ProgressBar::new(p)
                        .text(tr!("stems-splitting", "percent" => format!("{:.0}", p * 100.0))),
                );
                if button(ui, &tr!("stems-cancel")) {
                    self.reset();
                }
            }
            Job::Downloading(d) => {
                let p = d.progress();
                ui.add(
                    egui::ProgressBar::new(p)
                        .text(tr!("stems-downloading", "percent" => format!("{:.0}", p * 100.0))),
                );
                if button(ui, &tr!("stems-cancel")) {
                    self.job = Job::Idle; // dropping the handle cancels
                }
            }
            Job::Failed(e) => {
                ui.colored_label(ui.visuals().error_fg_color, e.as_str());
                if let Some(mb) = setup.missing_model() {
                    if button(ui, &tr!("stems-download-model", "mb" => mb)) {
                        self.download(setup);
                    }
                } else if button(ui, &tr!("stems-split")) {
                    self.split(engine, Some(song.into()), setup);
                }
            }
        }
    }
}

/// Stops a split the user gave up and lets its thread end off the UI thread.
fn abandon(s: Split) {
    s.cancel();
    let _ = std::thread::Builder::new()
        .name("stems-abandon".into())
        .spawn(move || {
            let _ = s.finish();
        });
}

fn button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(egui::Button::new(text).min_size(egui::Vec2::splat(MIN_CONTROL)))
        .clicked()
}

/// One click in the mixer: the row it is for (the planner acts on the selected stem).
enum Click {
    Select(usize),
    Row(usize, StemAction),
    All(StemAction),
}

/// The mixer strip: one row per stem, then Reset and the presets.
fn mixer(ui: &mut egui::Ui, view: &mut View, engine: &Engine, t: &Tokens) {
    let Some(m) = view.aux.stems.as_ref() else {
        return;
    };
    let mix = &view.session.stems;
    let rows = m.rows(mix);
    let presets: Vec<String> = m
        .presets(mix)
        .into_iter()
        .map(|p| crate::errtext::stem_preset(&p.name))
        .collect();
    let (sel, len) = (m.sel, rows.len());
    let mut clicks = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let gain = mix.get(&row.name).map_or(0.0, |s| s.gain_db);
        let gain = if gain.is_nan() {
            0.0
        } else {
            gain.clamp(*GAIN_RANGE.start(), *GAIN_RANGE.end())
        };
        let fill = if row.selected {
            t.accent.gamma_multiply(0.25)
        } else {
            egui::Color32::TRANSPARENT
        };
        egui::Frame::new().fill(fill).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(row.selected, crate::errtext::stem_name(&row.name))
                    .clicked()
                {
                    clicks.push(Click::Select(i));
                }
                let mut g = gain;
                let slider = egui::Slider::new(&mut g, GAIN_RANGE)
                    .show_value(false)
                    .step_by(1.0);
                let slider = ui.add(slider);
                let (name, gain_text) = (crate::errtext::stem_name(&row.name), row.gain.as_str());
                slider.widget_info(|| {
                    let mut i = egui::WidgetInfo::slider(
                        true,
                        f64::from(gain),
                        tr!("stems-fader", "name" => &name),
                    );
                    i.current_text_value = Some(gain_text.to_string());
                    i
                });
                if slider.changed() {
                    clicks.push(Click::Row(i, StemAction::Gain(g - gain)));
                }
                ui.label(&row.gain);
                let toggle = |ui: &mut egui::Ui, on: bool, s: &str, label: String| {
                    let r = ui.add(
                        egui::Button::new(s)
                            .selected(on)
                            .min_size(egui::Vec2::splat(MIN_CONTROL)),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, on, &label)
                    });
                    r.clicked()
                };
                if toggle(
                    ui,
                    row.mute,
                    "M",
                    tr!("stems-mute", "name" => crate::errtext::stem_name(&row.name)),
                ) {
                    clicks.push(Click::Row(i, StemAction::Mute));
                }
                if toggle(
                    ui,
                    row.solo,
                    "S",
                    tr!("stems-solo", "name" => crate::errtext::stem_name(&row.name)),
                ) {
                    clicks.push(Click::Row(i, StemAction::Solo));
                }
            });
        });
    }
    ui.horizontal_wrapped(|ui| {
        if button(ui, &tr!("stems-reset")) {
            clicks.push(Click::All(StemAction::Reset));
        }
        for (n, name) in presets.iter().enumerate() {
            if button(ui, name) {
                let n = u8::try_from(n + 1).unwrap_or(u8::MAX);
                clicks.push(Click::All(StemAction::Preset(n)));
            }
        }
    });
    let mut at = sel;
    for c in clicks {
        let (row, act) = match c {
            Click::Select(i) => (i, None),
            Click::Row(i, a) => (i, Some(a)),
            Click::All(a) => (at, Some(a)),
        };
        for _ in 0..(row + len - at) % len.max(1) {
            dispatch(view, engine, Action::Stem(StemAction::Next));
        }
        at = row;
        if let Some(a) = act {
            dispatch(view, engine, Action::Stem(a));
        }
    }
}
