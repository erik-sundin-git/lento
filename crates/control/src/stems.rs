// SPDX-License-Identifier: GPL-3.0-or-later

//! Stem splitting for the frontends (SPEC-DSP-041): the one place the GUI and the CLI reach
//! `lento-stems` (owner, 2026-12-09). Pick a [`Backend`], [`open`] a song (cache hit or a
//! background [`Split`]), poll, cancel, and hand the stems to the engine with [`stem_tracks`].
//! Errors are user-facing strings. Nothing here runs on an audio thread; `open`, `Split::finish`
//! and model downloads do file or network I/O, so call them off the UI thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;

use lento_engine::{Pcm, StemTracks};
use lento_stems::{
    ExternalSeparator, ExternalTool, FakeSeparator, LEAD_BACKING_PROFILES, ModelStore,
    SeparationJob, StemCache, StemError, StemKey, StemSeparator, Stems,
};

pub use lento_stems::{
    DEFAULT_MODEL_ID, MODELS, ModelInfo, ModelStore as Models, StemCache as Cache,
};

/// Which engine splits the song.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Backend {
    /// The built-in model (ONNX, M5-11); not available in this build yet.
    Builtin(String),
    /// The user's `demucs` CLI on `PATH`; the string is the model name (empty: tool default).
    Demucs(String),
    /// The user's `audio-separator` CLI on `PATH`; the string is the model name.
    AudioSeparator(String),
    /// A lead/backing second pass on `vocals` (ADR 0011): the user's `audio-separator` with the
    /// profile for this model file name (see [`lead_backing_profiles`]); stems `lead`, `backing`.
    LeadBacking(String),
    /// `n` round-robin stems, for tests and demos.
    Fake(usize),
    /// Like `Fake(n)`, sleeping `ms` per 4096-frame chunk (tests that cancel a running split).
    FakeSlow(usize, u64),
    /// `n` round-robin children `child1..childN`, for second-pass (nested stem) tests.
    FakeNested(usize),
}

impl Backend {
    /// The cache directory name for this backend (distinct per backend, model and stem
    /// count; always a valid single path component, so the split result can be cached).
    pub fn cache_model(&self) -> String {
        match self {
            Backend::Builtin(m) => format!("builtin-{}", path_safe(m)),
            Backend::Demucs(m) => format!("external-demucs-{}", path_safe(m)),
            Backend::AudioSeparator(m) => format!("external-audio-separator-{}", path_safe(m)),
            Backend::LeadBacking(m) => format!("external-lead-backing-{}", path_safe(m)),
            Backend::Fake(n) | Backend::FakeSlow(n, _) => format!("fake-{n}"),
            Backend::FakeNested(n) => format!("fake-nested-{n}"),
        }
    }

    fn separator(&self, models: Option<&ModelStore>) -> Result<Box<dyn StemSeparator>, String> {
        match self {
            Backend::Builtin(id) => {
                let store = match models {
                    Some(m) => m.clone(),
                    None => ModelStore::default_location().ok_or_else(|| {
                        "There is no data directory for the stem models.".to_owned()
                    })?,
                };
                builtin(&store, id)
            }
            Backend::Demucs(m) => external(ExternalTool::Demucs, m),
            Backend::AudioSeparator(m) => external(ExternalTool::AudioSeparator, m),
            Backend::LeadBacking(m) => ExternalSeparator::lead_backing(m)
                .map(|s| Box::new(s) as Box<dyn StemSeparator>)
                .map_err(|e| error_text(&e)),
            Backend::Fake(n) => Ok(Box::new(FakeSeparator::new(*n))),
            Backend::FakeSlow(n, ms) => Ok(Box::new(
                FakeSeparator::new(*n).with_chunk_delay(std::time::Duration::from_millis(*ms)),
            )),
            Backend::FakeNested(n) => Ok(Box::new(FakeSeparator::nested(*n))),
        }
    }
}

/// One lead/backing profile as the frontends list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileInfo {
    /// The backend to pass to [`start_nested`] (second pass on `vocals`).
    pub backend: Backend,
    /// Model file name.
    pub model: &'static str,
    /// Short name in the current language.
    pub label: String,
    /// A note for the user (cost, GPU), if the profile has one.
    pub hint: Option<String>,
}

/// The lead/backing profiles, the default first. All need the user's `audio-separator` and the
/// model weights; nothing is downloaded by Lento.
pub fn lead_backing_profiles() -> Vec<ProfileInfo> {
    LEAD_BACKING_PROFILES
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (label, hint) = if i == 0 {
                (
                    tr!("stems-profile-lead-backing"),
                    Some(tr!("stems-profile-lead-backing-hint")),
                )
            } else {
                (tr!("stems-profile-lead-backing-fast"), None)
            };
            ProfileInfo {
                backend: Backend::LeadBacking(p.model.to_owned()),
                model: p.model,
                label,
                hint,
            }
        })
        .collect()
}

/// The built-in separator for model `id` from `store`. Errors (user-facing): unknown model,
/// model not downloaded (names the size and the command), onnxruntime missing.
fn builtin(store: &ModelStore, id: &str) -> Result<Box<dyn StemSeparator>, String> {
    let (info, path) = builtin_model(store, id)?;
    onnx(info, &path)
}

fn builtin_model(store: &ModelStore, id: &str) -> Result<(&'static ModelInfo, PathBuf), String> {
    let info = lento_stems::model(id)
        .ok_or_else(|| error_text(&StemError::UnknownModel(id.to_owned())))?;
    let path = store.path_if_present(id).ok_or_else(|| {
        format!(
            "The stem model {id} is not downloaded ({} MB). Fetch it with `lento stems download {id}`.",
            info.size.div_ceil(1_000_000)
        )
    })?;
    Ok((info, path))
}

#[cfg(feature = "onnx")]
fn onnx(info: &'static ModelInfo, path: &Path) -> Result<Box<dyn StemSeparator>, String> {
    lento_stems::OnnxSeparator::new(info, path)
        .map(|s| Box::new(s) as Box<dyn StemSeparator>)
        .map_err(|e| error_text(&e))
}

#[cfg(not(feature = "onnx"))]
fn onnx(_: &'static ModelInfo, _: &Path) -> Result<Box<dyn StemSeparator>, String> {
    Err(
        "The built-in stem model is not available in this build; use the demucs or \
         audio-separator backend."
            .into(),
    )
}

/// A model name as one path component: separators become `_`, and the backend prefix
/// keeps it from starting with a `.`.
fn path_safe(model: &str) -> String {
    model
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | '\0') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

fn external(tool: ExternalTool, model: &str) -> Result<Box<dyn StemSeparator>, String> {
    ExternalSeparator::new(tool, model)
        .map(|s| Box::new(s) as Box<dyn StemSeparator>)
        .map_err(|e| error_text(&e))
}

/// A song's stems: names plus audio, in the model's order. Never assumes a stem count. Nested
/// stems (ADR 0011) follow their parent, named `<parent>/<child>` (`vocals/lead`).
#[derive(Clone, Debug)]
pub struct SongStems {
    stems: Stems,
}

impl SongStems {
    pub fn names(&self) -> Vec<String> {
        self.stems.iter().map(|s| s.name.to_string()).collect()
    }
    pub fn len(&self) -> usize {
        self.stems.len()
    }
    pub fn is_empty(&self) -> bool {
        self.stems.is_empty()
    }
    /// The audio in the format the engine takes (`StemTracks`): converts to 16-bit, allocates;
    /// call off the UI thread.
    pub fn tracks(&self) -> Result<StemTracks, String> {
        stem_tracks(&self.stems)
    }
    /// Sample rate and channel count shared by all stems.
    pub fn rate_channels(&self) -> (u32, u16) {
        self.stems
            .iter()
            .next()
            .map_or((0, 0), |s| (s.pcm.sample_rate, s.pcm.channels))
    }
}

/// THE hand-off to the engine: every stem's samples into `StemTracks::new`. (M5-16 changes how
/// stems are shared with export; only this function should need to change.)
pub fn stem_tracks(stems: &Stems) -> Result<StemTracks, String> {
    let first = stems
        .iter()
        .next()
        .ok_or_else(|| "There are no stems to play.".to_owned())?;
    let refs: Vec<&[f32]> = stems.iter().map(|s| s.pcm.samples.as_slice()).collect();
    let names: Vec<&str> = stems.iter().map(|s| s.name.as_str()).collect();
    StemTracks::new(&refs, first.pcm.sample_rate, first.pcm.channels)
        .and_then(|t| t.nested(&names))
        .map_err(|e| format!("The stems cannot be played: {e}"))
}

/// A running split. Poll `progress`/`is_finished`, then `finish`.
#[derive(Debug)]
pub struct Split {
    job: SeparationJob,
    model: String,
    /// A second pass: the song's stems and the parent stem the result nests under.
    nest: Option<(Stems, String)>,
}

impl Split {
    /// 0.0..=1.0.
    pub fn progress(&self) -> f32 {
        self.job.progress()
    }
    pub fn is_finished(&self) -> bool {
        self.job.is_finished()
    }
    /// Stop the split; `finish` then returns the cancelled message and no cache is left.
    pub fn cancel(&self) {
        self.job.cancel();
    }
    /// The cache directory name of the model being run.
    pub fn model(&self) -> &str {
        &self.model
    }
    /// Wait for the end. The second field is a cache-write warning: the stems are still good.
    pub fn finish(self) -> Result<(SongStems, Option<String>), String> {
        let r = self.job.join().map_err(|e| error_text(&e))?;
        let stems = match self.nest {
            Some((song, parent)) => song
                .with_children(&parent, r.stems)
                .map_err(|e| error_text(&e))?,
            None => r.stems,
        };
        Ok((SongStems { stems }, r.cache_error.map(|e| error_text(&e))))
    }
}

/// What `open` found.
#[derive(Debug)]
pub enum Opened {
    /// Already split before: loaded from the cache, nothing was re-split.
    Cached(SongStems),
    /// Not cached: a split is running in the background.
    Splitting(Split),
}

/// The cached stems of `fast_id` for `backend`, if any (no tool or model needed), with their
/// cached second passes nested (`vocals/lead`, ADR 0011).
pub fn cached(cache: &StemCache, fast_id: &str, backend: &Backend) -> Option<SongStems> {
    cache
        .load_nested(&StemKey::new(fast_id, &backend.cache_model()))
        .map(|stems| SongStems { stems })
}

/// The backends whose caches are looked at for a song: every known model of each backend plus
/// the tools' own defaults (the cache cannot be listed through the facade).
pub fn candidates() -> Vec<Backend> {
    let mut v: Vec<Backend> = MODELS
        .iter()
        .map(|m| Backend::Builtin(m.id.to_string()))
        .collect();
    v.push(Backend::Demucs(String::new()));
    v.push(Backend::AudioSeparator(String::new()));
    v.extend(MODELS.iter().map(|m| Backend::Demucs(m.id.to_string())));
    v
}

/// The first of `backends` that has cached stems for `fast_id` (the session's `model` first),
/// with its cache model name. Cache only: never starts a split.
pub fn find_cached(
    cache: &StemCache,
    fast_id: &str,
    backends: Vec<Backend>,
    model: Option<&str>,
) -> Option<(SongStems, String)> {
    let (mut first, rest): (Vec<_>, Vec<_>) = backends
        .into_iter()
        .partition(|b| Some(b.cache_model().as_str()) == model);
    first.extend(rest);
    first
        .iter()
        .find_map(|b| cached(cache, fast_id, b).map(|s| (s, b.cache_model())))
}

/// Cache hit, else start a split of the fully decoded `pcm` (stored under `fast_id` and the
/// backend's model when it ends). Errors: tool not found, built-in model unavailable.
pub fn open(
    cache: &StemCache,
    fast_id: &str,
    backend: &Backend,
    pcm: Pcm,
) -> Result<Opened, String> {
    open_in(cache, fast_id, backend, pcm, None)
}

/// [`open`] with the built-in models taken from `models` (None: the default location).
pub fn open_in(
    cache: &StemCache,
    fast_id: &str,
    backend: &Backend,
    pcm: Pcm,
    models: Option<&ModelStore>,
) -> Result<Opened, String> {
    if let Some(s) = cached(cache, fast_id, backend) {
        return Ok(Opened::Cached(s));
    }
    start_in(cache, fast_id, backend, pcm, models).map(Opened::Splitting)
}

/// Always split (a forced refresh), caching the result.
pub fn start(
    cache: &StemCache,
    fast_id: &str,
    backend: &Backend,
    pcm: Pcm,
) -> Result<Split, String> {
    start_in(cache, fast_id, backend, pcm, None)
}

/// [`start`] with the built-in models taken from `models` (None: the default location).
pub fn start_in(
    cache: &StemCache,
    fast_id: &str,
    backend: &Backend,
    pcm: Pcm,
    models: Option<&ModelStore>,
) -> Result<Split, String> {
    let sep = backend.separator(models)?;
    let model = backend.cache_model();
    let key = StemKey::new(fast_id, &model);
    Ok(Split {
        job: SeparationJob::spawn(sep, pcm, Some((cache.clone(), key))),
        model,
        nest: None,
    })
}

/// A second pass (ADR 0011): split the stem `parent` of `song` (the stems of `fast_id` cached
/// for `song_backend`) again with `child`. The result is cached under the parent stem and
/// `child`'s model (the parent split stays as it is), and `Split::finish` returns `song` with
/// the children nested after `parent` as `<parent>/<child>`, replacing earlier ones. Copies
/// the parent stem's audio and `song`. Errors: no such stem, `parent` is itself nested (`vocals/lead`), the child backend is
/// unavailable. If the parent split is stored again while the pass runs, the result is not
/// cached (a cache warning from `finish`).
pub fn start_nested(
    cache: &StemCache,
    fast_id: &str,
    song_backend: &Backend,
    song: &SongStems,
    parent: &str,
    child: &Backend,
    models: Option<&ModelStore>,
) -> Result<Split, String> {
    if parent.contains('/') {
        return Err(format!(
            "The stem {parent} is already a second-pass result and cannot be split again."
        ));
    }
    let pcm = song
        .stems
        .get(parent)
        .and_then(|s| s.pcm.to_pcm())
        .ok_or_else(|| format!("There is no stem {parent} to split."))?;
    let sep = child.separator(models)?;
    let model = child.cache_model();
    let song_key = StemKey::new(fast_id, &song_backend.cache_model());
    let stamp = cache.stamp(&song_key);
    let key = song_key.resplit(parent, &model);
    Ok(Split {
        job: SeparationJob::spawn_resplit(sep, pcm, cache.clone(), key, stamp),
        model,
        nest: Some((song.stems.clone(), parent.to_owned())),
    })
}

/// Whether the second pass of `parent` by `child` is already cached for `song_backend`.
pub fn has_second_pass(
    cache: &StemCache,
    fast_id: &str,
    song_backend: &Backend,
    parent: &str,
    child: &Backend,
) -> bool {
    let key = StemKey::new(fast_id, &song_backend.cache_model());
    cache
        .resplits(&key)
        .contains(&(parent.to_owned(), child.cache_model()))
}

/// The default stem cache directory (`$XDG_CACHE_HOME/lento/stems`).
pub fn default_cache() -> Option<StemCache> {
    StemCache::default_location()
}

/// A built-in model download in the background; nothing is downloaded unless a frontend
/// starts this on the user's request.
/// Dropping it without [`ModelDownload::finish`] cancels the download.
#[derive(Debug)]
pub struct ModelDownload {
    handle: Option<JoinHandle<Result<PathBuf, StemError>>>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
}

impl ModelDownload {
    pub fn start(store: ModelStore, id: &str) -> Result<Self, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU32::new(0f32.to_bits()));
        let (c, p, id) = (cancel.clone(), progress.clone(), id.to_owned());
        let handle = std::thread::Builder::new()
            .name("lento-model-dl".into())
            .spawn(move || {
                let report = |f: f32| p.store(f.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                store.download(&id, &report, &c)
            })
            .map_err(|e| format!("The model download could not start: {e}"))?;
        Ok(Self {
            handle: Some(handle),
            cancel,
            progress,
        })
    }
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed))
    }
    pub fn is_finished(&self) -> bool {
        self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    /// The path of the verified model file.
    pub fn finish(mut self) -> Result<PathBuf, String> {
        match self.handle.take().map(JoinHandle::join) {
            Some(Ok(r)) => r.map_err(|e| error_text(&e)),
            _ => Err("The model download stopped unexpectedly.".into()),
        }
    }
}

impl Drop for ModelDownload {
    fn drop(&mut self) {
        if self.handle.is_some() {
            self.cancel();
        }
    }
}

/// The verified model file, if it is already downloaded.
pub fn model_path(store: &ModelStore, id: &str) -> Option<PathBuf> {
    store.path_if_present(id)
}

/// A message for the user (CLI line or GUI toast) for a stems error.
pub fn error_text(e: &StemError) -> String {
    match e {
        StemError::Cancelled => "Stem splitting was cancelled.".into(),
        StemError::Model(m) if m.contains("not found on PATH") => {
            format!("Stem splitting needs an external tool: {m}.")
        }
        StemError::Model(m) => format!("Stem splitting failed: {m}"),
        StemError::Io(_) => sentence(format!("The stem cache could not be used: {e}")),
        StemError::UnknownModel(m) => format!("There is no stem model called {m:?}."),
        StemError::Unavailable(m) => format!(
            "Stem splitting is not available: {m}. The built-in model needs onnxruntime 1.24 or \
             newer (set ORT_DYLIB_PATH to its library); or use the demucs or audio-separator backend."
        ),
        StemError::Download(m) => {
            format!("The model download failed: {m}. Check the network and try again.")
        }
        _ => sentence(format!("Stem splitting failed: {e}")),
    }
}

/// Ends `s` with one full stop.
fn sentence(mut s: String) -> String {
    if !s.ends_with('.') {
        s.push('.');
    }
    s
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn text(r: Result<Box<dyn StemSeparator>, String>) -> String {
        r.err().expect("an error")
    }

    #[test]
    fn builtin_unknown_model_is_an_error_text() {
        let d = tempfile::tempdir().unwrap();
        let e = text(builtin(&ModelStore::at(d.path()), "nope"));
        assert!(e.contains("no stem model") && e.contains("nope"), "{e}");
    }

    #[test]
    fn builtin_model_not_downloaded_names_model_size_and_command() {
        let d = tempfile::tempdir().unwrap();
        let e = text(builtin(&ModelStore::at(d.path()), DEFAULT_MODEL_ID));
        let mb = lento_stems::model(DEFAULT_MODEL_ID)
            .unwrap()
            .size
            .div_ceil(1_000_000);
        assert!(e.contains(DEFAULT_MODEL_ID), "{e}");
        assert!(e.contains(&format!("{mb} MB")), "{e}");
        assert!(e.contains("lento stems download htdemucs"), "{e}");
    }

    /// A nonexistent library never loads, so `ort`'s process-global environment stays unset and
    /// this does not depend on test order. The model file is a dummy: it is only checked to exist.
    #[cfg(feature = "onnx")]
    #[test]
    fn missing_onnxruntime_is_a_readable_unavailable_error() {
        let d = tempfile::tempdir().unwrap();
        let info = lento_stems::model(DEFAULT_MODEL_ID).unwrap();
        let model = d.path().join(info.file_name());
        std::fs::write(&model, b"not a model").unwrap();
        let r = lento_stems::OnnxSeparator::with_library(
            &d.path().join("no-such-libonnxruntime.so"),
            info,
            &model,
            1,
        );
        let Err(e) = r else {
            panic!("expected unavailable")
        };
        let e = error_text(&e);
        assert!(e.starts_with("Stem splitting is not available:"), "{e}");
        assert!(e.contains("onnxruntime"), "{e}");
    }
}
