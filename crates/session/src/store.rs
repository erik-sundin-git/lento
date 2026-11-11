// SPDX-License-Identifier: GPL-3.0-or-later
//! On-disk store: sharded paths, atomic writes, corruption recovery (SPEC-SESS-003).

use crate::{CURRENT_VERSION, FORMAT, Session, migrate::migrate};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub enum SessionError {
    Io(io::Error),
    /// The stored session is from a newer major version and must not be overwritten.
    ReadOnly,
    /// The key cannot be used as a file name.
    BadKey,
}
impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "session i/o: {e}"),
            Self::ReadOnly => write!(f, "session is from a newer version and is read-only"),
            Self::BadKey => write!(f, "invalid session key"),
        }
    }
}
impl std::error::Error for SessionError {}
impl From<io::Error> for SessionError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// How `open` obtained the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Read from disk.
    Loaded,
    /// No file existed; defaults returned.
    Fresh,
    /// The file was unparsable; renamed to this path and defaults returned (show a warning).
    Recovered(PathBuf),
    /// The file has a newer major version: usable, but `save` refuses to overwrite it.
    ReadOnly,
}

#[derive(Debug)]
pub struct Opened {
    pub session: Session,
    pub status: Status,
}

/// `SLOWDOWN_SESSION_DIR`, else `$XDG_DATA_HOME/slowdown/sessions`, else `~/.local/share/...`.
pub fn session_dir_from_env(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let get = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    get("SLOWDOWN_SESSION_DIR").or_else(|| {
        let data = get("XDG_DATA_HOME").or_else(|| get("HOME").map(|h| h.join(".local/share")))?;
        Some(data.join("slowdown").join("sessions"))
    })
}

#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Store { dir: dir.into() }
    }
    /// Store at the directory from the process environment.
    pub fn from_env() -> Option<Self> {
        session_dir_from_env(|k| std::env::var(k).ok()).map(Self::new)
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// `<dir>/<hh>/<key>.json`, where `hh` is the first two characters of the key.
    pub fn path_for(&self, key: &str) -> Result<PathBuf, SessionError> {
        let ok = key.len() >= 2
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !ok {
            return Err(SessionError::BadKey);
        }
        Ok(self.dir.join(&key[..2]).join(format!("{key}.json")))
    }

    pub fn open(&self, key: &str) -> Result<Opened, SessionError> {
        let path = self.path_for(key)?;
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Opened {
                    session: Session::default(),
                    status: Status::Fresh,
                });
            }
            Err(e) => return Err(e.into()),
        };
        match parse(&bytes) {
            Some((session, newer)) => Ok(Opened {
                session,
                status: if newer {
                    Status::ReadOnly
                } else {
                    Status::Loaded
                },
            }),
            None => {
                let aside = (1..)
                    .map(|n| path.with_extension(format!("json.corrupt-{n}")))
                    .find(|p| !p.exists())
                    .expect("unbounded range");
                fs::rename(&path, &aside)?;
                Ok(Opened {
                    session: Session::default(),
                    status: Status::Recovered(aside),
                })
            }
        }
    }

    /// Atomically write `session`. Refuses (`ReadOnly`) if the file on disk is from a newer major version.
    pub fn save(&self, key: &str, session: &Session) -> Result<(), SessionError> {
        let path = self.path_for(key)?;
        if let Ok(bytes) = fs::read(&path) {
            if matches!(parse(&bytes), Some((_, true))) {
                return Err(SessionError::ReadOnly);
            }
        }
        let parent = path.parent().expect("sharded path has a parent");
        fs::create_dir_all(parent)?;
        // Fixed temp name: a leftover from a killed write is truncated by the next save.
        let tmp = path.with_extension("json.tmp");
        let mut f = fs::File::create(&tmp)?;
        let mut s = session.clone();
        (s.format, s.version) = (FORMAT.into(), CURRENT_VERSION);
        f.write_all(&serde_json::to_vec_pretty(&s).map_err(io::Error::from)?)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &path)?;
        if let Ok(d) = fs::File::open(parent) {
            let _ = d.sync_all(); // best effort: persist the rename
        }
        Ok(())
    }
}

/// `(session, from_newer_major)`; `None` when the bytes are not a session.
fn parse(bytes: &[u8]) -> Option<(Session, bool)> {
    let mut v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    if v.get("format")?.as_str()? != FORMAT {
        return None;
    }
    let ver = u32::try_from(v.get("version")?.as_u64()?).ok()?;
    if ver > CURRENT_VERSION {
        // Best-effort view of a newer file; it is never written back.
        return Some((serde_json::from_value(v).unwrap_or_default(), true));
    }
    migrate(&mut v, ver);
    Some((serde_json::from_value(v).ok()?, false))
}
