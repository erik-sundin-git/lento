// SPDX-License-Identifier: GPL-3.0-or-later
//! Song identity: `fast_id`, path index, relink and recent files (SPEC-SESS-001, SPEC-SESS-023).

use crate::store::{atomic_write, read_opt, rfc3339, unix_secs};
use crate::{Session, SessionError, Store};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

const MIB: u64 = 1 << 20;
/// Maximum number of recent files kept (SPEC-SESS-023 AC1).
pub const RECENT_MAX: usize = 20;

/// Hex BLAKE3 over the first MiB, the last MiB and the size (LE u64); files of at most 2 MiB are
/// hashed whole (ADR 0005). The result is a valid store key.
pub fn fast_id(path: &Path) -> io::Result<String> {
    let mut f = fs::File::open(path)?;
    let size = f.metadata()?.len();
    let mut h = blake3::Hasher::new();
    if size <= 2 * MIB {
        io::copy(&mut f, &mut h)?;
    } else {
        io::copy(&mut (&mut f).take(MIB), &mut h)?;
        f.seek(SeekFrom::Start(size - MIB))?;
        io::copy(&mut (&mut f).take(MIB), &mut h)?;
        h.update(&size.to_le_bytes());
    }
    Ok(h.finalize().to_hex().to_string())
}

/// Result of looking a song up. `key` is the song's own `fast_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// A session exists under this content key.
    Found { key: String },
    /// No session under `key`, but this path was last used by the session `old_key` (the file
    /// changed). The caller decides whether to `relink`.
    RelinkCandidate { key: String, old_key: String },
    /// Nothing known about this song.
    Fresh { key: String },
}

/// A recently opened song.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub path: String,
    pub title: Option<String>,
    /// RFC 3339 UTC.
    pub opened: String,
    /// Set by `Store::recent`: the file no longer exists (show greyed out).
    #[serde(skip)]
    pub missing: bool,
}

type Index = BTreeMap<String, String>;

/// Canonical absolute path as UTF-8; `None` for non-UTF-8 paths (they are not indexed or listed).
fn canon(path: &Path) -> Option<String> {
    let p = fs::canonicalize(path).unwrap_or_else(|_| {
        std::env::current_dir().map_or_else(|_| path.to_path_buf(), |d| d.join(path))
    });
    p.to_str().map(str::to_owned)
}

impl Store {
    fn load_json<T: serde::de::DeserializeOwned + Default>(&self, name: &str) -> io::Result<T> {
        let b = read_opt(&self.dir().join(name))?;
        Ok(b.and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default())
    }
    fn store_json<T: Serialize>(&self, name: &str, v: &T) -> Result<(), SessionError> {
        let bytes = serde_json::to_vec_pretty(v).map_err(io::Error::from)?;
        Ok(atomic_write(&self.dir().join(name), &bytes)?)
    }
    fn exists(&self, key: &str) -> Result<bool, SessionError> {
        Ok(self.path_for(key)?.is_file())
    }

    /// Find the session for a song: by `fast_id`, then by last known path.
    pub fn lookup(&self, song: &Path) -> Result<Lookup, SessionError> {
        let key = fast_id(song)?;
        if self.exists(&key)? {
            return Ok(Lookup::Found { key });
        }
        let index: Index = self.load_json("index.json")?;
        match canon(song).and_then(|p| index.get(&p).cloned()).as_ref() {
            Some(old) if *old != key && self.exists(old)? => Ok(Lookup::RelinkCandidate {
                key,
                old_key: old.clone(),
            }),
            _ => Ok(Lookup::Fresh { key }),
        }
    }

    /// Save `session` for `song` under `key`, recording `id.fast_id`, `id.size`, `media.last_path`
    /// and the path index entry (the last two are skipped for non-UTF-8 paths). Index entries
    /// whose session file no longer exists are dropped.
    pub fn save_for(&self, song: &Path, key: &str, session: &Session) -> Result<(), SessionError> {
        let mut s = session.clone();
        let path = canon(song);
        s.id.fast_id = Some(key.to_string());
        s.id.size = fs::metadata(song).ok().map(|m| m.len());
        s.media.last_path = path.clone();
        self.save(key, &s)?;
        let mut index: Index = self.load_json("index.json")?;
        if let Some(p) = path {
            index.insert(p, key.to_string());
        }
        index.retain(|_, k| self.exists(k).unwrap_or(false));
        self.store_json("index.json", &index)
    }

    /// Delete the session stored under `key` and its path-index entries (SPEC-SESS-024's second
    /// action). Returns whether a file existed; a missing session is not an error.
    pub fn delete(&self, key: &str) -> Result<bool, SessionError> {
        let existed = match fs::remove_file(self.path_for(key)?) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
        let mut index: Index = self.load_json("index.json")?;
        let before = index.len();
        index.retain(|_, k| k != key);
        if index.len() != before {
            self.store_json("index.json", &index)?;
        }
        Ok(existed)
    }

    /// Move the session `old_key` to `new_key` for `song`, rewriting its identity fields and the
    /// path index. Never overwrites: fails with `AlreadyExists` if `new_key` has a session.
    pub fn relink(&self, song: &Path, old_key: &str, new_key: &str) -> Result<(), SessionError> {
        let (old, new) = (self.path_for(old_key)?, self.path_for(new_key)?);
        if let Some(p) = new.parent() {
            fs::create_dir_all(p)?;
        }
        fs::hard_link(&old, &new)?;
        fs::remove_file(&old)?;
        let session = self.open(new_key)?.session;
        self.save_for(song, new_key, &session)
    }

    /// Recent files, newest first, with `missing` filled in.
    pub fn recent(&self) -> Result<Vec<Recent>, SessionError> {
        let mut v: Vec<Recent> = self.load_json("recent.json")?;
        for r in &mut v {
            r.missing = !Path::new(&r.path).exists();
        }
        Ok(v)
    }
    /// Record that `song` was opened: moves it to the front, keeps at most [`RECENT_MAX`].
    pub fn touch_recent(&self, song: &Path, title: Option<&str>) -> Result<(), SessionError> {
        let Some(path) = canon(song) else {
            return Ok(()); // non-UTF-8 paths are not listed
        };
        let mut v: Vec<Recent> = self.load_json("recent.json")?;
        v.retain(|r| r.path != path);
        v.insert(
            0,
            Recent {
                path,
                title: title.map(Into::into),
                opened: rfc3339(unix_secs()),
                missing: false,
            },
        );
        v.truncate(RECENT_MAX);
        self.store_json("recent.json", &v)
    }
    /// Remove one entry (by path as listed).
    pub fn remove_recent(&self, path: &str) -> Result<(), SessionError> {
        let mut v: Vec<Recent> = self.load_json("recent.json")?;
        v.retain(|r| r.path != path);
        self.store_json("recent.json", &v)
    }
    pub fn clear_recent(&self) -> Result<(), SessionError> {
        self.store_json("recent.json", &Vec::<Recent>::new())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // Tests panic on purpose.
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn tmp() -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "lento-ident-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn bytes(n: usize, seed: u8) -> Vec<u8> {
        (0..n)
            .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
            .collect()
    }
    fn put(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, data).unwrap();
        p
    }

    #[test]
    fn fast_id_small_and_exact_2mib_hash_whole() {
        let d = tmp();
        for n in [10usize, 2 * MIB as usize] {
            let data = bytes(n, 1);
            let p = put(&d, "a.bin", &data);
            assert_eq!(
                fast_id(&p).unwrap(),
                blake3::hash(&data).to_hex().to_string()
            );
        }
    }

    #[test]
    fn fast_id_large_hashes_ends_and_size() {
        let d = tmp();
        let n = 3 * MIB as usize + 5;
        let data = bytes(n, 2);
        let p = put(&d, "big.bin", &data);
        let mut h = blake3::Hasher::new();
        h.update(&data[..MIB as usize]);
        h.update(&data[n - MIB as usize..]);
        h.update(&(n as u64).to_le_bytes());
        let id = fast_id(&p).unwrap();
        assert_eq!(id, h.finalize().to_hex().to_string());
        // The middle is not hashed.
        let mut m = data.clone();
        m[n / 2] ^= 0xff;
        assert_eq!(fast_id(&put(&d, "mid.bin", &m)).unwrap(), id);
        assert!(Store::new(&d).path_for(&id).is_ok());
    }

    #[test]
    fn fast_id_between_1_and_2_mib_is_whole_file_and_2mib_plus_1_is_split() {
        let d = tmp();
        let data = bytes(MIB as usize * 3 / 2, 5);
        let id = fast_id(&put(&d, "mid.bin", &data)).unwrap();
        assert_eq!(id, blake3::hash(&data).to_hex().to_string());
        let n = 2 * MIB as usize + 1;
        let data = bytes(n, 6);
        let mut h = blake3::Hasher::new();
        h.update(&data[..MIB as usize]);
        h.update(&data[n - MIB as usize..]);
        h.update(&(n as u64).to_le_bytes());
        let id = fast_id(&put(&d, "p1.bin", &data)).unwrap();
        assert_eq!(id, h.finalize().to_hex().to_string());
    }

    #[test]
    fn index_entry_for_deleted_session_is_fresh() {
        let d = tmp();
        let store = Store::new(d.join("store"));
        let mut data = bytes(3000, 7);
        let p = put(&d, "s.wav", &data);
        let Lookup::Fresh { key } = store.lookup(&p).unwrap() else {
            panic!()
        };
        store.save_for(&p, &key, &Session::default()).unwrap();
        fs::remove_file(store.path_for(&key).unwrap()).unwrap();
        data[0] ^= 1;
        fs::write(&p, &data).unwrap();
        assert!(matches!(store.lookup(&p).unwrap(), Lookup::Fresh { .. }));
    }

    #[test]
    fn copies_share_and_move_keeps_session() {
        let d = tmp();
        let store = Store::new(d.join("store"));
        let data = bytes(5000, 3);
        let a = put(&d, "a.wav", &data);
        let Lookup::Fresh { key } = store.lookup(&a).unwrap() else {
            panic!()
        };
        let mut s = Session::default();
        s.playback.speed = 0.7;
        store.save_for(&a, &key, &s).unwrap();
        let b = put(&d, "copy.wav", &data);
        assert_eq!(
            store.lookup(&b).unwrap(),
            Lookup::Found { key: key.clone() }
        );
        fs::rename(&a, d.join("moved.wav")).unwrap();
        assert_eq!(
            store.lookup(&d.join("moved.wav")).unwrap(),
            Lookup::Found { key: key.clone() }
        );
        let o = store.open(&key).unwrap().session;
        assert_eq!(o.id.fast_id.as_deref(), Some(key.as_str()));
        assert_eq!(o.id.size, Some(5000));
        assert!(o.media.last_path.unwrap().ends_with("a.wav"));
    }

    #[test]
    fn edited_file_offers_relink() {
        let d = tmp();
        let store = Store::new(d.join("store"));
        let mut data = bytes(5000, 4);
        let p = put(&d, "s.wav", &data);
        let Lookup::Fresh { key: old } = store.lookup(&p).unwrap() else {
            panic!()
        };
        let mut s = Session::default();
        s.playback.speed = 0.5;
        store.save_for(&p, &old, &s).unwrap();
        data[10] ^= 1;
        fs::write(&p, &data).unwrap();
        let Lookup::RelinkCandidate { key, old_key } = store.lookup(&p).unwrap() else {
            panic!()
        };
        assert_eq!(old_key, old);
        store.relink(&p, &old_key, &key).unwrap();
        let rl = store.open(&key).unwrap().session;
        assert_eq!(rl.id.fast_id.as_deref(), Some(key.as_str()));
        assert!(rl.media.last_path.is_some());
        // Never overwrites an existing target session.
        assert!(store.relink(&p, &key, &key).is_err());
        assert!(store.path_for(&key).unwrap().exists());
        assert_eq!(
            store.lookup(&p).unwrap(),
            Lookup::Found { key: key.clone() }
        );
        assert_eq!(store.open(&key).unwrap().session.playback.speed, 0.5);
        assert!(!store.path_for(&old).unwrap().exists());
    }

    #[test]
    fn recent_order_limit_missing_clear() {
        let d = tmp();
        let store = Store::new(d.join("store"));
        let files: Vec<_> = (0..22)
            .map(|i| put(&d, &format!("f{i}.wav"), &[i as u8]))
            .collect();
        for f in &files {
            store.touch_recent(f, Some("t")).unwrap();
        }
        store.touch_recent(&files[5], None).unwrap(); // re-open moves to front
        let r = store.recent().unwrap();
        assert_eq!(r.len(), RECENT_MAX);
        assert!(r[0].path.ends_with("f5.wav"));
        assert!(r[1].path.ends_with("f21.wav"));
        assert_eq!(r.iter().filter(|x| x.path.ends_with("f5.wav")).count(), 1);
        fs::remove_file(&files[21]).unwrap();
        let r = store.recent().unwrap();
        assert!(r[1].missing && !r[0].missing);
        store.remove_recent(&r[1].path).unwrap();
        assert_eq!(store.recent().unwrap().len(), RECENT_MAX - 1);
        store.clear_recent().unwrap();
        assert!(store.recent().unwrap().is_empty());
    }
}
