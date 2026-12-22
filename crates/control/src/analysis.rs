// SPDX-License-Identifier: GPL-3.0-or-later

//! Background song analysis on open (M7-07, decision D4): tempo, beats and key from
//! `lento-analysis`, run on a worker thread, cached per song like the stems
//! (`<cache>/<fast_id>/algo-<ALGO_VERSION>.json`, so a cache of another algorithm version is
//! never read). [`open`] gives the cached result or a running [`Job`]; dropping a `Job` cancels
//! it (closing the song or opening another one). The result fills the session's tempo grid
//! only when the user has not set one ([`View::apply_analysis`]). Nothing here runs on an audio
//! thread; `open` and `Job::finish` do file I/O, so call them off the UI thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;

use lento_analysis::{ALGO_VERSION, Analysis, Config, Key, Mode, Tempo};
use lento_engine::{Command, Pcm};
use lento_types::{TempoGrid, Time};
use serde_json::{Value, json};

use crate::actions::View;

/// The analysis cache directory: `$XDG_CACHE_HOME/lento/analysis` (like the stems cache).
pub fn default_cache() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache")))?;
    Some(base.join("lento").join("analysis"))
}

fn file(root: &Path, fast_id: &str) -> Option<PathBuf> {
    // Same rule as the stems cache: one plain path component.
    let ok = !fast_id.is_empty()
        && fast_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| root.join(fast_id).join(format!("algo-{ALGO_VERSION}.json")))
}

/// The detected key as `(tonic, minor)`: pitch class 0 = C .. 11 = B, and whether it is minor
/// (the GUI shows it and transposes it with the pitch shift).
pub fn key_of(a: &Analysis) -> Option<(u8, bool)> {
    a.key.map(|k| (k.tonic % 12, k.mode == Mode::Minor))
}

/// The cached analysis of `fast_id` for this algorithm version, if any.
pub fn cached(root: &Path, fast_id: &str) -> Option<Analysis> {
    let v: Value = serde_json::from_slice(&std::fs::read(file(root, fast_id)?).ok()?).ok()?;
    from_json(&v)
}

fn store(root: &Path, fast_id: &str, a: &Analysis) -> Result<(), String> {
    let path = file(root, fast_id).ok_or("invalid song id")?;
    let dir = path.parent().ok_or("invalid cache path")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    let data = serde_json::to_vec(&to_json(a)).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, data)
        .and_then(|()| std::fs::rename(&tmp, &path))
        .map_err(|e| e.to_string())
}

fn to_json(a: &Analysis) -> Value {
    json!({
        "algo_version": a.algo_version,
        "tempo": a.tempo.map(|t| json!({"bpm": t.bpm, "first_beat_s": t.first_beat_s, "confidence": t.confidence})),
        "beats": a.beats,
        "downbeat_s": a.downbeat_s,
        "beats_per_bar": a.beats_per_bar,
        "key": a.key.map(|k| json!({"tonic": k.tonic, "minor": k.mode == Mode::Minor, "confidence": k.confidence})),
    })
}

fn from_json(v: &Value) -> Option<Analysis> {
    if v["algo_version"].as_u64()? != u64::from(ALGO_VERSION) {
        return None;
    }
    let tempo = match &v["tempo"] {
        Value::Null => None,
        t => Some(Tempo {
            bpm: t["bpm"].as_f64()?,
            first_beat_s: t["first_beat_s"].as_f64()?,
            confidence: t["confidence"].as_f64()? as f32,
        }),
    };
    let key = match &v["key"] {
        Value::Null => None,
        k => Some(Key {
            tonic: u8::try_from(k["tonic"].as_u64()?).ok()?,
            mode: if k["minor"].as_bool()? {
                Mode::Minor
            } else {
                Mode::Major
            },
            confidence: k["confidence"].as_f64()? as f32,
        }),
    };
    Some(Analysis {
        algo_version: ALGO_VERSION,
        tempo,
        beats: v["beats"]
            .as_array()?
            .iter()
            .map(Value::as_f64)
            .collect::<Option<_>>()?,
        downbeat_s: v["downbeat_s"].as_f64(),
        beats_per_bar: u8::try_from(v["beats_per_bar"].as_u64()?).ok()?,
        key,
    })
}

/// What `open` found.
#[derive(Debug)]
pub enum Opened {
    /// Analysed before (same algorithm version): nothing was recomputed.
    Cached(Box<Analysis>),
    /// Not cached: an analysis is running in the background.
    Running(Job),
}

/// The result and a cache-write warning.
type Done = Result<(Analysis, Option<String>), String>;

/// A running analysis. Poll `progress`/`is_finished`, then `finish`. Dropping it cancels.
#[derive(Debug)]
pub struct Job {
    progress: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
    handle: Option<JoinHandle<Done>>,
}

impl Job {
    /// 0.0..=1.0.
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed))
    }
    pub fn is_finished(&self) -> bool {
        self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }
    /// Stop the analysis; `finish` then returns an error and nothing is cached.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    /// Wait for the end. The second field is a cache-write warning: the result is still good.
    pub fn finish(mut self) -> Result<(Analysis, Option<String>), String> {
        match self.handle.take().map(JoinHandle::join) {
            Some(Ok(r)) => r,
            _ => Err("The analysis stopped unexpectedly.".into()),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel(); // the thread ends at its next progress report; it is not joined here
    }
}

/// Cache hit, else start analysing the fully decoded `pcm` in a thread (stored under `fast_id`
/// when it ends). `cache` of `None` analyses without caching.
pub fn open(cache: Option<&Path>, fast_id: &str, pcm: Pcm) -> Opened {
    if let Some(a) = cache.and_then(|c| cached(c, fast_id)) {
        return Opened::Cached(Box::new(a));
    }
    let progress = Arc::new(AtomicU32::new(0f32.to_bits()));
    let cancel = Arc::new(AtomicBool::new(false));
    let (p, c) = (progress.clone(), cancel.clone());
    let target = cache.map(|c| (c.to_path_buf(), fast_id.to_owned()));
    let handle = std::thread::Builder::new()
        .name("analysis".into())
        .spawn(move || {
            let samples = pcm.to_interleaved();
            let mut report = |x: f32| {
                p.store(x.to_bits(), Ordering::Relaxed);
                !c.load(Ordering::Relaxed)
            };
            let a = lento_analysis::analyze(
                &samples,
                usize::from(pcm.channels()),
                pcm.sample_rate(),
                &Config::default(),
                &mut report,
            )
            .map_err(|_| "The analysis was cancelled.".to_owned())?;
            let warn = target.and_then(|(root, id)| store(&root, &id, &a).err());
            Ok((a, warn))
        });
    match handle {
        Ok(h) => Opened::Running(Job {
            progress,
            cancel,
            handle: Some(h),
        }),
        Err(_) => Opened::Running(Job {
            progress,
            cancel,
            handle: None,
        }),
    }
}

/// The grid an analysis gives: the downbeat (else the first beat) and the detected meter.
pub fn grid_of(a: &Analysis) -> Option<TempoGrid> {
    let t = a.tempo?;
    Some(
        TempoGrid::new(
            t.bpm,
            Time::from_secs(a.downbeat_s.unwrap_or(t.first_beat_s)),
            a.beats_per_bar,
        )
        .value,
    )
}

impl View {
    /// Fills the session's tempo grid from `a` unless the user set one (an earlier auto grid is
    /// replaced); returns the engine command when a grid was stored.
    pub fn apply_analysis(&mut self, a: &Analysis) -> Option<Command> {
        let g = grid_of(a)?;
        if !self.session.set_auto_tempo_grid(&g) {
            return None;
        }
        self.load_grid()
    }
}
