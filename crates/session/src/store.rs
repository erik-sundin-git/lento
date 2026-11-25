// SPDX-License-Identifier: GPL-3.0-or-later
//! On-disk store: sharded paths, atomic writes, corruption recovery (SPEC-SESS-003).

use crate::{CURRENT_VERSION, FORMAT, Session, migrate::migrate};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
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
    /// Only from `peek`: the file is unparsable and was left untouched.
    Corrupt,
}

#[derive(Debug)]
pub struct Opened {
    pub session: Session,
    pub status: Status,
}

/// `LENTO_SESSION_DIR`, else `$XDG_DATA_HOME/lento/sessions`, else `~/.local/share/...`.
pub fn session_dir_from_env(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let get = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    // XDG: a relative XDG_DATA_HOME must be ignored.
    let xdg = || get("XDG_DATA_HOME").filter(|p| p.is_absolute());
    get("LENTO_SESSION_DIR").or_else(|| {
        let data = xdg().or_else(|| get("HOME").map(|h| h.join(".local/share")))?;
        let app = data.join("lento");
        adopt_legacy_dir(&app);
        Some(app.join("sessions"))
    })
}

/// Moves `<parent>/slowdown` to `dir` (`<parent>/lento`) once, when only the old one
/// exists: data from before the rename to Lento (M4-R). Errors leave both untouched.
pub fn adopt_legacy_dir(dir: &std::path::Path) {
    let Some(old) = dir.parent().map(|p| p.join("slowdown")) else {
        return;
    };
    if !dir.exists() && old.is_dir() {
        let _ = std::fs::rename(&old, dir);
    }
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

    /// Read-only `open`: parses the file but never renames a corrupt one or removes temps.
    /// A corrupt file is reported as `Status::Corrupt` with default contents.
    pub fn peek(&self, key: &str) -> Result<Opened, SessionError> {
        let path = self.path_for(key)?;
        let (session, status) = match read_opt(&path)? {
            None => (Session::default(), Status::Fresh),
            Some(b) => match parse(&b) {
                Some((s, true)) => (s, Status::ReadOnly),
                Some((s, false)) => (s, Status::Loaded),
                None => (Session::default(), Status::Corrupt),
            },
        };
        Ok(Opened { session, status })
    }

    pub fn open(&self, key: &str) -> Result<Opened, SessionError> {
        let path = self.path_for(key)?;
        self.clean_stale_temps(key, &path);
        let Some(bytes) = read_opt(&path)? else {
            return Ok(Opened {
                session: Session::default(),
                status: Status::Fresh,
            });
        };
        if let Some((session, newer)) = parse(&bytes) {
            let status = if newer {
                Status::ReadOnly
            } else {
                Status::Loaded
            };
            return Ok(Opened { session, status });
        }
        // Another process may have replaced the bad file meanwhile: re-check before moving it.
        match read_opt(&path)? {
            None => {
                return Ok(Opened {
                    session: Session::default(),
                    status: Status::Fresh,
                });
            }
            Some(b) => {
                if let Some((session, newer)) = parse(&b) {
                    let status = if newer {
                        Status::ReadOnly
                    } else {
                        Status::Loaded
                    };
                    return Ok(Opened { session, status });
                }
            }
        }
        let ts = unix_secs();
        for n in 0..1000u32 {
            let suffix = if n == 0 {
                format!("corrupt-{ts}")
            } else {
                format!("corrupt-{ts}-{n}")
            };
            let aside = path.with_extension(format!("json.{suffix}"));
            match fs::hard_link(&path, &aside) {
                Ok(()) => {
                    fs::remove_file(&path)?;
                    return Ok(Opened {
                        session: Session::default(),
                        status: Status::Recovered(aside),
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        Err(io::Error::from(io::ErrorKind::AlreadyExists).into())
    }

    /// Remove temp files of this key left by killed writers (older than an hour; younger may be live).
    fn clean_stale_temps(&self, key: &str, path: &Path) {
        let Some(parent) = path.parent() else { return };
        let Ok(rd) = fs::read_dir(parent) else { return };
        let prefix = format!(".{key}.");
        for e in rd.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d.as_secs() > 3600);
            if name.starts_with(&prefix) && name.ends_with(".tmp") && old {
                let _ = fs::remove_file(e.path());
            }
        }
    }

    /// Atomically write `session` and stamp `updated`. Refuses (`ReadOnly`) if the file on disk is
    /// from a newer version.
    pub fn save(&self, key: &str, session: &Session) -> Result<(), SessionError> {
        let path = self.path_for(key)?;
        if let Some(bytes) = read_opt(&path)?
            && matches!(parse(&bytes), Some((_, true)))
        {
            return Err(SessionError::ReadOnly);
        }
        let mut s = session.clone();
        (s.format, s.version) = (FORMAT.into(), CURRENT_VERSION);
        s.updated = Some(rfc3339(unix_secs()));
        let bytes = serde_json::to_vec_pretty(&s).map_err(io::Error::from)?;
        Ok(atomic_write(&path, &bytes)?)
    }
}

/// Write `bytes` to `path` via a unique temp file in the same dir, `sync_all`, then rename.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    fs::create_dir_all(parent)?;
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{name}.{}.{n}.tmp", std::process::id()));
    let write = || -> io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Ok(d) = fs::File::open(parent) {
        let _ = d.sync_all(); // best effort: persist the rename
    }
    Ok(())
}

pub(crate) fn read_opt(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub(crate) fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// RFC 3339 UTC from Unix seconds (civil-from-days algorithm).
pub(crate) fn rfc3339(secs: u64) -> String {
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// `(session, from_newer_major)`; `None` when the bytes are not a session.
fn parse(bytes: &[u8]) -> Option<(Session, bool)> {
    let mut v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    if !matches!(v.get("format")?.as_str()?, FORMAT | crate::LEGACY_FORMAT) {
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
