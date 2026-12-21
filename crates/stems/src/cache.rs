// SPDX-License-Identifier: GPL-3.0-or-later
//! FLAC stem cache: `<root>/<fast_id>/<model>/<stem>.flac`, re-splits under
//! `<root>/<fast_id>/<model>/<parent stem>/<model2>/` (nested stems, ADR 0011 §2: storing or
//! removing a split drops its re-splits). 16-bit, atomic writes, completion marker.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use flacenc::bitsink::ByteSink;
use flacenc::component::BitRepr;
use flacenc::config::Encoder;
use flacenc::error::Verify;
use flacenc::source::MemSource;

use crate::{Stem, StemAudio, StemError, StemName, Stems};

const MARKER: &str = ".complete";

/// Identifies one cached split.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StemKey {
    segments: Vec<String>,
}

impl StemKey {
    /// A split of the song `fast_id` by `model`.
    pub fn new(fast_id: &str, model: &str) -> Self {
        Self {
            segments: vec![fast_id.into(), model.into()],
        }
    }
    /// The split this re-split belongs to (`None` for a top-level split).
    pub fn parent(&self) -> Option<Self> {
        (self.segments.len() > 2).then(|| Self {
            segments: self.segments[..self.segments.len() - 2].to_vec(),
        })
    }
    /// A re-split of `parent_stem` (a stem of this split) by `model`.
    pub fn resplit(&self, parent_stem: &str, model: &str) -> Self {
        let mut segments = self.segments.clone();
        segments.push(parent_stem.into());
        segments.push(model.into());
        Self { segments }
    }
}

#[derive(Clone, Debug)]
pub struct StemCache {
    root: PathBuf,
}

fn valid(seg: &str) -> bool {
    !seg.is_empty() && !seg.starts_with('.') && !seg.contains(['/', '\\', '\0'])
}

/// The marker's modification time in nanoseconds since the epoch.
fn marker_time(marker: &Path) -> Option<u128> {
    let t = std::fs::metadata(marker).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos())
}

fn enc(e: impl std::fmt::Display) -> StemError {
    StemError::Encode(e.to_string())
}

impl StemCache {
    /// Cache rooted at `root` (tests, overrides).
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    /// `$XDG_CACHE_HOME/lento/stems`, else `$HOME/.cache/lento/stems`.
    pub fn default_location() -> Option<Self> {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache")))?;
        Some(Self::at(base.join("lento").join("stems")))
    }

    pub fn dir(&self, key: &StemKey) -> Result<PathBuf, StemError> {
        let mut p = self.root.clone();
        for s in &key.segments {
            if !valid(s) {
                return Err(StemError::InvalidName(s.clone()));
            }
            p.push(s);
        }
        Ok(p)
    }

    /// Write all stems; no partial results are ever visible: files are renamed into place
    /// and the marker (listing the stem names in order) comes last. Cancel removes it all.
    pub fn store(
        &self,
        key: &StemKey,
        stems: &Stems,
        cancel: &AtomicBool,
    ) -> Result<(), StemError> {
        let dir = self.dir(key)?;
        for s in stems {
            if !valid(s.name.as_str()) {
                return Err(StemError::InvalidName(s.name.to_string()));
            }
        }
        std::fs::create_dir_all(&dir)?;
        let _ = std::fs::remove_file(dir.join(MARKER));
        // A new split invalidates the re-splits of its old stems (ADR 0011 §2).
        for sub in subdirs(&dir) {
            std::fs::remove_dir_all(dir.join(sub))?;
        }
        let result = (|| {
            for s in stems {
                if cancel.load(Ordering::Relaxed) {
                    return Err(StemError::Cancelled);
                }
                let tmp = dir.join(format!(".{}.tmp", s.name));
                std::fs::write(&tmp, encode(&s.pcm)?)?;
                std::fs::rename(&tmp, dir.join(format!("{}.flac", s.name)))?;
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(StemError::Cancelled);
            }
            let names: Vec<_> = stems.iter().map(|s| s.name.as_str()).collect();
            let tmp = dir.join(".marker.tmp");
            std::fs::write(&tmp, names.join("\n"))?;
            std::fs::rename(&tmp, dir.join(MARKER))?;
            Ok(())
        })();
        if result.is_err() {
            for s in stems {
                let _ = std::fs::remove_file(dir.join(format!("{}.flac", s.name)));
                let _ = std::fs::remove_file(dir.join(format!(".{}.tmp", s.name)));
            }
            let _ = std::fs::remove_file(dir.join(".marker.tmp"));
            let _ = std::fs::remove_dir(&dir);
        }
        result
    }

    /// A token for the completed split at `key` (its marker's content and time), or `None` if
    /// there is none. It changes whenever the split is stored again.
    pub fn stamp(&self, key: &StemKey) -> Option<String> {
        let marker = self.dir(key).ok()?.join(MARKER);
        let t = marker_time(&marker)?;
        let names = std::fs::read_to_string(&marker).ok()?;
        Some(format!("{t}\n{names}"))
    }

    /// [`store`](Self::store) a re-split `key` only if its parent split still has the stamp
    /// `parent_stamp` (taken with [`stamp`](Self::stamp) when the second pass started). A parent
    /// that was re-split or removed meanwhile gives an error and writes nothing, so no stale
    /// children are left. The check and the write are not atomic: a split of the parent that
    /// lands in between is still missed (rare, and costs only a re-run).
    pub fn store_resplit(
        &self,
        key: &StemKey,
        parent_stamp: Option<&str>,
        stems: &Stems,
        cancel: &AtomicBool,
    ) -> Result<(), StemError> {
        let parent = key
            .parent()
            .ok_or_else(|| StemError::InvalidName("not a re-split".into()))?;
        // A missing parent (stamp `None`) never matches: no children under a removed split.
        let now = self.stamp(&parent);
        if now.is_none() || now.as_deref() != parent_stamp {
            return Err(StemError::Model(
                "the stems were split again while the second pass ran; its result was not saved"
                    .into(),
            ));
        }
        self.store(key, stems, cancel)
    }

    /// Delete the split `key` and its re-splits. A missing split is not an error.
    pub fn remove(&self, key: &StemKey) -> Result<(), StemError> {
        match std::fs::remove_dir_all(self.dir(key)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// The completed re-splits of `key`: `(parent stem, model)` pairs, sorted.
    pub fn resplits(&self, key: &StemKey) -> Vec<(String, String)> {
        let Ok(dir) = self.dir(key) else {
            return Vec::new();
        };
        let mut v: Vec<(String, String)> = subdirs(&dir)
            .into_iter()
            .flat_map(|p| {
                let pd = dir.join(&p);
                subdirs(&pd)
                    .into_iter()
                    .filter(move |m| pd.join(m).join(MARKER).is_file())
                    .map(move |m| (p.clone(), m))
            })
            .collect();
        v.sort();
        v
    }

    /// [`load`](Self::load) plus the cached re-splits, nested (ADR 0011): the children of stem
    /// `vocals` come right after it, named `vocals/<child>`; re-splits of children nest
    /// further (`vocals/lead/<x>`). Per parent stem the newest re-split (by the time its
    /// marker was stored, then model name) that loads and matches is used; others are skipped.
    pub fn load_nested(&self, key: &StemKey) -> Option<Stems> {
        let mut stems = self.load(key)?;
        let mut cands: Vec<(String, String, Option<std::time::SystemTime>)> = self
            .resplits(key)
            .into_iter()
            .map(|(p, m)| {
                let t = self
                    .dir(&key.resplit(&p, &m))
                    .ok()
                    .and_then(|d| std::fs::metadata(d.join(MARKER)).ok()?.modified().ok());
                (p, m, t)
            })
            .collect();
        // Newest first; equal or unknown times fall back to the model name.
        cands.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
        let mut done: Vec<String> = Vec::new();
        for (parent, model, _) in cands {
            let Some(p) = stems.get(&parent).filter(|_| !done.contains(&parent)) else {
                continue;
            };
            let (rate, ch, len) = (p.pcm.sample_rate, p.pcm.channels, p.pcm.samples.len());
            let Some(kids) = self.load_nested(&key.resplit(&parent, &model)) else {
                continue;
            };
            let fits = kids.iter().all(|k| {
                (k.pcm.sample_rate, k.pcm.channels, k.pcm.samples.len()) == (rate, ch, len)
            });
            if fits {
                // Checked above, so this only fails on a malformed name: drop the whole load.
                stems = stems.with_children(&parent, kids).ok()?;
                done.push(parent);
            }
        }
        Some(stems)
    }

    /// The model directories under `fast_id` that hold a completed split, sorted by name
    /// (any model, known or not). Re-splits are not listed.
    pub fn models(&self, fast_id: &str) -> Vec<String> {
        let Ok(dir) = self.dir(&StemKey {
            segments: vec![fast_id.into()],
        }) else {
            return Vec::new();
        };
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut v: Vec<String> = rd
            .filter_map(Result::ok)
            .filter(|e| e.path().join(MARKER).is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| valid(n))
            .collect();
        v.sort();
        v
    }

    /// The cached split of `fast_id` stored under the model dir `model` (see [`models`](Self::models)).
    pub fn load_model(&self, fast_id: &str, model: &str) -> Option<Stems> {
        self.load(&StemKey::new(fast_id, model))
    }

    /// The cached stems, or `None` if the marker or any file is missing or unreadable (the
    /// caller re-splits). Note: the decoder refuses files under 0.25 s, which also gives `None`.
    pub fn load(&self, key: &StemKey) -> Option<Stems> {
        let dir = self.dir(key).ok()?;
        let marker = std::fs::read_to_string(dir.join(MARKER)).ok()?;
        let mut out = Vec::new();
        for name in marker.lines().filter(|l| !l.is_empty()) {
            let src = lento_decode::open(&dir.join(format!("{name}.flac"))).ok()?;
            let pcm = src.decode(|_| {}).ok()?;
            out.push(Stem {
                name: StemName::new(name),
                pcm: StemAudio {
                    sample_rate: pcm.sample_rate(),
                    channels: pcm.channels(),
                    samples: pcm.to_interleaved(),
                },
            });
        }
        Stems::new(out).ok()
    }
}

/// Names of the valid subdirectories of `dir` (none if it cannot be read).
fn subdirs(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| valid(n))
        .collect()
}

fn encode(a: &StemAudio) -> Result<Vec<u8>, StemError> {
    let samples: Vec<i32> = a
        .samples
        .iter()
        .map(|&x| (x * 32768.0).round().clamp(-32768.0, 32767.0) as i32)
        .collect();
    let src = MemSource::from_samples(
        &samples,
        usize::from(a.channels),
        16,
        a.sample_rate as usize,
    );
    let mut config = Encoder::default();
    config.multithread = false;
    let config = config.into_verified().map_err(|(_, e)| enc(e))?;
    let stream =
        flacenc::encode_with_fixed_block_size(&config, src, config.block_size).map_err(enc)?;
    let mut sink = ByteSink::new();
    stream.write(&mut sink).map_err(enc)?;
    // Same STREAMINFO fix as lento-render: min block size = max (Symphonia treats a short
    // last block as variable-block otherwise).
    let mut bytes = sink.as_slice().to_vec();
    let max = [bytes[10], bytes[11]];
    bytes[8..10].copy_from_slice(&max);
    Ok(bytes)
}
