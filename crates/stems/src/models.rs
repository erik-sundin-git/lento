// SPDX-License-Identifier: GPL-3.0-or-later
//! Model manifest and on-demand download (SPEC-DSP-041 AC8, ADR 0008). Models are never
//! bundled: [`ModelStore::download`] fetches one, checks its SHA-256 and renames it into place.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::types::{StemError, StemName, StemSet};

/// One downloadable model. Stem names are in the model's output order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: &'static str,
    pub stem_names: &'static [&'static str],
    pub url: &'static str,
    /// Exact file size in bytes.
    pub size: u64,
    /// Lower-case hex SHA-256 of the file.
    pub sha256: &'static str,
    pub licence: &'static str,
}

impl ModelInfo {
    pub fn stem_names(&self) -> Vec<StemName> {
        self.stem_names.iter().map(|n| StemName::new(*n)).collect()
    }
    pub fn stem_set(&self) -> StemSet {
        StemSet {
            model_id: self.id.to_owned(),
            names: self.stem_names(),
        }
    }
    /// File name inside the store.
    pub fn file_name(&self) -> String {
        format!("{}.onnx", self.id)
    }
}

/// Default model id (owner, 2026-12-07).
pub const DEFAULT_MODEL_ID: &str = "htdemucs";

const FOUR: &[&str] = &["drums", "bass", "other", "vocals"];

/// All known models. Hashes: `docs/research/stems-onnx-spike.md`; list: `docs/legal/MODELS.md`.
pub const MODELS: &[ModelInfo] = &[
    ModelInfo {
        id: "htdemucs",
        stem_names: FOUR,
        url: "https://huggingface.co/smank/htdemucs-onnx/resolve/main/htdemucs.onnx",
        size: 304_321_552,
        sha256: "d2b401f322558cd57d67a752ed7be3fa55178a0626011eda8ac7bb74e17280c0",
        licence: "MIT (label of the third-party ONNX conversion of Meta's HTDemucs weights)",
    },
    ModelInfo {
        id: "htdemucs_ft",
        stem_names: FOUR,
        url: "https://huggingface.co/smank/htdemucs-onnx/resolve/main/htdemucs_ft.onnx",
        size: 810_972_210,
        sha256: "f44c3550b1c78a7fab905cad1cccedcf1f149a4cd2ce17e3eb0b7841e31ffca3",
        licence: "MIT (label of the third-party ONNX conversion of Meta's HTDemucs weights)",
    },
];

/// Look a model up by id.
pub fn model(id: &str) -> Option<&'static ModelInfo> {
    MODELS.iter().find(|m| m.id == id)
}

/// The default model's manifest entry.
pub fn default_model() -> &'static ModelInfo {
    // Invariant: DEFAULT_MODEL_ID is in MODELS (unit test below).
    model(DEFAULT_MODEL_ID).unwrap_or(&MODELS[0])
}

/// Directory of downloaded models.
#[derive(Clone, Debug)]
pub struct ModelStore {
    dir: PathBuf,
}

impl ModelStore {
    /// A store in `dir` (tests, overrides).
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// `$XDG_DATA_HOME/lento/models`, else `$HOME/.local/share/lento/models`.
    pub fn default_location() -> Option<Self> {
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| Path::new(&h).join(".local").join("share"))
            })?;
        Some(Self::at(base.join("lento").join("models")))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where the model file lives (whether or not it exists).
    pub fn path(&self, info: &ModelInfo) -> PathBuf {
        self.dir.join(info.file_name())
    }

    /// The model file if it is present and its SHA-256 matches the manifest. A verified hash is
    /// remembered in a sidecar keyed by size and mtime, so big files are hashed once.
    pub fn path_if_present(&self, id: &str) -> Option<PathBuf> {
        self.verified_path(model(id)?)
    }

    /// Like [`path_if_present`](Self::path_if_present) for an explicit manifest entry.
    pub fn verified_path(&self, info: &ModelInfo) -> Option<PathBuf> {
        let path = self.path(info);
        let meta = fs::metadata(&path).ok()?;
        if !meta.is_file() || meta.len() != info.size {
            return None;
        }
        let stamp = stamp(&meta, info);
        let side = sidecar(&path);
        if fs::read_to_string(&side).is_ok_and(|s| s.trim() == stamp) {
            return Some(path);
        }
        let mut f = fs::File::open(&path).ok()?;
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        if hex(&h.finalize()) != info.sha256 {
            return None;
        }
        let _ = fs::write(&side, stamp); // A missing sidecar only costs a re-hash.
        Some(path)
    }

    /// Download model `id`; see [`download_from`](Self::download_from).
    pub fn download(
        &self,
        id: &str,
        progress: &dyn Fn(f32),
        cancel: &AtomicBool,
    ) -> Result<PathBuf, StemError> {
        let info = model(id).ok_or_else(|| StemError::UnknownModel(id.to_owned()))?;
        self.download_from(info, info.url, progress, cancel)
    }

    /// Stream `url` to a temp file in the store directory, hashing as it goes, then check size
    /// and SHA-256 against `info` and rename into place. `progress(0.0..=1.0)` is called at
    /// least once a second; `cancel` is polled per chunk (the temp file is removed).
    pub fn download_from(
        &self,
        info: &ModelInfo,
        url: &str,
        progress: &dyn Fn(f32),
        cancel: &AtomicBool,
    ) -> Result<PathBuf, StemError> {
        fs::create_dir_all(&self.dir)?;
        let dest = self.path(info);
        // Unique per download: two jobs or processes fetching the same model never share it.
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let tmp = self.dir.join(format!(
            "{}.{}-{}.part",
            info.file_name(),
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let result = self.stream(info, url, &tmp, progress, cancel);
        match result {
            Ok(()) => {
                fs::rename(&tmp, &dest).inspect_err(|_| {
                    let _ = fs::remove_file(&tmp);
                })?;
                if let Ok(meta) = fs::metadata(&dest) {
                    let _ = fs::write(sidecar(&dest), stamp(&meta, info));
                }
                progress(1.0);
                Ok(dest)
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                Err(e)
            }
        }
    }

    fn stream(
        &self,
        info: &ModelInfo,
        url: &str,
        tmp: &Path,
        progress: &dyn Fn(f32),
        cancel: &AtomicBool,
    ) -> Result<(), StemError> {
        let net = |e: &dyn std::fmt::Display| StemError::Download(format!("{url}: {e}"));
        // ring has no post-quantum key exchange (deprecation note); fine for a hash-checked download.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::WebPki)
            .unversioned_rustls_crypto_provider(provider)
            .build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            // ureq budgets the whole body (not per read): allow 60 s plus a 64 KiB/s floor.
            .timeout_recv_body(Some(body_budget(info.size)))
            .build()
            .into();
        if cancel.load(Ordering::Relaxed) {
            return Err(StemError::Cancelled);
        }
        progress(0.0);
        let mut resp = agent.get(url).call().map_err(|e| net(&e))?;
        let mut body = resp.body_mut().as_reader();
        let mut out = fs::File::create(tmp)?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        let mut last = Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(StemError::Cancelled);
            }
            let n = body.read(&mut buf).map_err(|e| net(&e))?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > info.size {
                return Err(StemError::Download(format!(
                    "{url}: more than the expected {} bytes",
                    info.size
                )));
            }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            if last.elapsed() >= Duration::from_millis(250) {
                progress((total as f64 / info.size.max(1) as f64) as f32);
                last = Instant::now();
            }
        }
        out.flush()?;
        out.sync_all()?;
        drop(out);
        if total != info.size {
            return Err(StemError::Download(format!(
                "{url}: got {total} bytes, expected {}",
                info.size
            )));
        }
        let actual = hex(&hash.finalize());
        if actual != info.sha256 {
            return Err(StemError::Checksum {
                model: info.id.to_owned(),
                expected: info.sha256.to_owned(),
                actual,
            });
        }
        Ok(())
    }
}

fn sidecar(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".sha256ok");
    PathBuf::from(s)
}

/// Sidecar content: the expected hash plus size and mtime of the verified file.
fn stamp(meta: &fs::Metadata, info: &ModelInfo) -> String {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("{} {} {}", info.sha256, meta.len(), mtime)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Total receive budget for a body of `size` bytes: 60 s plus `size` at 64 KiB/s.
fn body_budget(size: u64) -> Duration {
    Duration::from_secs(60 + size / (64 * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_in_manifest_and_hashes_look_right() {
        assert_eq!(default_model().id, "htdemucs");
        for m in MODELS {
            assert_eq!(m.sha256.len(), 64);
            assert!(!m.stem_names.is_empty());
        }
    }
}
