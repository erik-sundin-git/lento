// SPDX-License-Identifier: GPL-3.0-or-later
//! Stem data types and the separator trait.

use std::fmt;
use std::sync::atomic::AtomicBool;

use lento_decode::Pcm;

#[derive(Debug, thiserror::Error)]
pub enum StemError {
    #[error("separation cancelled")]
    Cancelled,
    #[error("separation failed: {0}")]
    Model(String),
    /// The backend cannot run here (missing runtime library or model file).
    #[error("stem separation unavailable: {0}")]
    Unavailable(String),
    #[error("stem cache I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("FLAC encode: {0}")]
    Encode(String),
    #[error("invalid stem or model name {0:?}")]
    InvalidName(String),
    #[error("unknown model {0:?}")]
    UnknownModel(String),
    #[error("model download failed: {0}")]
    Download(String),
    #[error("model {model} failed its SHA-256 check (expected {expected}, got {actual})")]
    Checksum {
        model: String,
        expected: String,
        actual: String,
    },
    #[error("inconsistent stems: {0}")]
    Inconsistent(&'static str),
}

/// Name of one stem ("vocals", "drums", ...). Any string; the model decides.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StemName(String);

impl StemName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for StemName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for StemName {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

/// Which stems a model yields, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StemSet {
    pub model_id: String,
    pub names: Vec<StemName>,
}

/// Interleaved f32 audio of one stem.
#[derive(Clone, Debug, PartialEq)]
pub struct StemAudio {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

impl StemAudio {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }
    /// The audio as a fully decoded [`Pcm`] (input of a second pass, ADR 0011). Copies the
    /// samples. `None` for a zero rate or channel count.
    pub fn to_pcm(&self) -> Option<Pcm> {
        Pcm::from_interleaved(self.sample_rate, self.channels, &self.samples)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stem {
    pub name: StemName,
    pub pcm: StemAudio,
}

/// Ordered list of named stems, all at the same rate, channel count and length.
#[derive(Clone, Debug, PartialEq)]
pub struct Stems(Vec<Stem>);

impl Stems {
    pub fn new(stems: Vec<Stem>) -> Result<Self, StemError> {
        let Some(first) = stems.first() else {
            return Err(StemError::Inconsistent("no stems"));
        };
        let (rate, ch, len) = (
            first.pcm.sample_rate,
            first.pcm.channels,
            first.pcm.samples.len(),
        );
        for (i, s) in stems.iter().enumerate() {
            if s.pcm.sample_rate != rate || s.pcm.channels != ch || s.pcm.samples.len() != len {
                return Err(StemError::Inconsistent("rate, channels or length differ"));
            }
            if stems[..i].iter().any(|o| o.name == s.name) {
                return Err(StemError::Inconsistent("duplicate stem name"));
            }
        }
        Ok(Self(stems))
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn iter(&self) -> std::slice::Iter<'_, Stem> {
        self.0.iter()
    }
    pub fn names(&self) -> Vec<StemName> {
        self.0.iter().map(|s| s.name.clone()).collect()
    }
    pub fn get(&self, name: &str) -> Option<&Stem> {
        self.0.iter().find(|s| s.name.as_str() == name)
    }
    pub fn into_vec(self) -> Vec<Stem> {
        self.0
    }

    /// Nests `children` (a second pass over the stem `parent`, ADR 0011) under it: each child
    /// is renamed `<parent>/<child>` and placed after the parent and its descendants. Earlier
    /// children of `parent` (any `<parent>/...` stem) are replaced.
    ///
    /// # Errors
    /// [`StemError::InvalidName`] if there is no stem `parent` (or a child name is empty);
    /// [`StemError::Inconsistent`] if the children differ in rate, channels or length.
    pub fn with_children(self, parent: &str, children: Stems) -> Result<Stems, StemError> {
        if self.get(parent).is_none() {
            return Err(StemError::InvalidName(parent.to_owned()));
        }
        let prefix = format!("{parent}/");
        let mut v: Vec<Stem> = self
            .0
            .into_iter()
            .filter(|s| !s.name.as_str().starts_with(&prefix))
            .collect();
        // After the parent and anything already nested deeper under it (none left here).
        let at = v
            .iter()
            .position(|s| s.name.as_str() == parent)
            .map_or(v.len(), |i| i + 1);
        let mut kids = Vec::with_capacity(children.len());
        for c in children.into_vec() {
            if c.name.as_str().is_empty() {
                return Err(StemError::InvalidName(c.name.to_string()));
            }
            kids.push(Stem {
                name: StemName::new(format!("{prefix}{}", c.name)),
                pcm: c.pcm,
            });
        }
        v.splice(at..at, kids);
        Stems::new(v)
    }
}

impl<'a> IntoIterator for &'a Stems {
    type Item = &'a Stem;
    type IntoIter = std::slice::Iter<'a, Stem>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// A stem separation model. Object-safe; runs on a non-real-time thread.
pub trait StemSeparator: Send {
    fn model_id(&self) -> &str;
    /// The stems `separate` returns, in order.
    fn stem_names(&self) -> Vec<StemName>;
    fn stem_set(&self) -> StemSet {
        StemSet {
            model_id: self.model_id().to_owned(),
            names: self.stem_names(),
        }
    }
    /// Separate a fully decoded `pcm`. Call `progress(0.0..=1.0)` often (at least once a
    /// second); poll `cancel` at the same points and return [`StemError::Cancelled`].
    /// Every stem has the input's rate, channel count and length.
    fn separate(
        &mut self,
        pcm: &Pcm,
        progress: &dyn Fn(f32),
        cancel: &AtomicBool,
    ) -> Result<Stems, StemError>;
}
