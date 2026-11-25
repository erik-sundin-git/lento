// SPDX-License-Identifier: GPL-3.0-or-later
//! Playlists (SPEC-SESS-025): an ordered list of songs, `.m3u` / `.m3u8` import and export.
//! Each song keeps its own session; a track only stores its path and optional session key.

use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

/// One playlist entry.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub path: String,
    /// The song's session key (`fast_id`), when known.
    pub key: Option<String>,
    pub title: Option<String>,
    /// The file was missing at the last `refresh_missing`; shown greyed, never dropped.
    #[serde(skip)]
    pub missing: bool,
}

impl Track {
    pub fn new(path: impl Into<String>) -> Self {
        Track {
            path: path.into(),
            ..Self::default()
        }
    }
}

/// An ordered song list with its settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub name: String,
    pub tracks: Vec<Track>,
    /// Play the next track when one ends (SPEC-SESS-025 AC3).
    pub auto_advance: bool,
    /// After the last track, start again at the first.
    pub loop_playlist: bool,
}

impl Default for Playlist {
    fn default() -> Self {
        Playlist {
            name: String::new(),
            tracks: vec![],
            auto_advance: true,
            loop_playlist: false,
        }
    }
}

impl Playlist {
    /// Appends a track and returns its index.
    pub fn add(&mut self, path: impl Into<String>) -> usize {
        self.tracks.push(Track::new(path));
        self.tracks.len() - 1
    }

    /// Removes track `i`; false if out of range.
    pub fn remove(&mut self, i: usize) -> bool {
        (i < self.tracks.len())
            .then(|| self.tracks.remove(i))
            .is_some()
    }

    /// Moves track `from` so that it ends up at index `to` (clamped); false if `from` is bad.
    pub fn reorder(&mut self, from: usize, to: usize) -> bool {
        if from >= self.tracks.len() {
            return false;
        }
        let t = self.tracks.remove(from);
        self.tracks.insert(to.min(self.tracks.len()), t);
        true
    }

    /// The track to play after `current` ends: `None` when auto-advance is off, or at the end
    /// of a playlist that does not loop.
    pub fn next_after(&self, current: usize) -> Option<usize> {
        if !self.auto_advance || self.tracks.is_empty() {
            return None;
        }
        match current + 1 {
            n if n < self.tracks.len() => Some(n),
            _ => self.loop_playlist.then_some(0),
        }
    }

    /// Re-checks which files exist.
    pub fn refresh_missing(&mut self) {
        for t in &mut self.tracks {
            t.missing = !Path::new(&t.path).exists();
        }
    }

    /// Parses an m3u/m3u8 file's bytes. Relative entries are joined to `base`. Handles a BOM,
    /// CRLF or CR line ends, comments and `#EXTINF` titles; bytes that are not UTF-8 are read as
    /// Latin-1. URLs are skipped. Missing files are kept and flagged.
    pub fn from_m3u(bytes: &[u8], base: &Path) -> Playlist {
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let text = match std::str::from_utf8(bytes) {
            Ok(s) => s.to_owned(),
            Err(_) => bytes.iter().map(|&b| b as char).collect(),
        };
        let mut pl = Playlist::default();
        let mut title: Option<String> = None;
        for line in text
            .split(['\n', '\r'])
            .map(str::trim)
            .filter(|l| !l.is_empty())
        {
            if let Some(info) = line.strip_prefix("#EXTINF:") {
                title = info
                    .split_once(',')
                    .map(|(_, t)| t.trim().to_owned())
                    .filter(|t| !t.is_empty());
            } else if line.starts_with('#') {
                continue; // other directives (#EXTGRP, comments) keep the pending title
            } else if line.contains("://") {
                title = None; // a skipped stream URL consumes its #EXTINF title
                continue;
            } else {
                let p = Path::new(line);
                let full = if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    base.join(p)
                };
                let i = pl.add(full.to_string_lossy().into_owned());
                pl.tracks[i].title = title.take();
            }
        }
        pl.refresh_missing();
        pl
    }

    /// Serialises as m3u (`utf8` false: Latin-1, `?` for other characters) or m3u8 (UTF-8).
    /// Paths under `base` are written relative to it.
    pub fn to_m3u(&self, base: &Path, utf8: bool) -> Vec<u8> {
        let mut s = String::from("#EXTM3U\n");
        for t in &self.tracks {
            if let Some(title) = &t.title {
                s += &format!("#EXTINF:-1,{}\n", title.replace(['\n', '\r'], " "));
            }
            s += &relative_to(Path::new(&t.path), base).to_string_lossy();
            s.push('\n');
        }
        if utf8 {
            s.into_bytes()
        } else {
            s.chars()
                .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
                .collect()
        }
    }

    /// Reads a playlist file; relative entries resolve against the file's directory.
    pub fn load_m3u(file: &Path) -> io::Result<Playlist> {
        let mut pl = Self::from_m3u(&fs::read(file)?, file.parent().unwrap_or(Path::new("")));
        pl.name = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(pl)
    }

    /// Writes a playlist file (UTF-8 for `.m3u8`, Latin-1 for anything else), via a temp file.
    pub fn save_m3u(&self, file: &Path) -> io::Result<()> {
        let utf8 = file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("m3u8"));
        let data = self.to_m3u(file.parent().unwrap_or(Path::new("")), utf8);
        let tmp = file.with_extension("tmp-write");
        fs::write(&tmp, data)?;
        fs::rename(&tmp, file).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
    }
}

/// `path` relative to `base` (with `..` steps) when both are absolute, else `path` unchanged.
fn relative_to(path: &Path, base: &Path) -> PathBuf {
    let has_dotdot = |x: &Path| x.components().any(|c| c == Component::ParentDir);
    if !path.is_absolute() || !base.is_absolute() || has_dotdot(path) || has_dotdot(base) {
        return path.to_path_buf(); // `..` is not normalised: relativising could point elsewhere
    }
    let (p, b): (Vec<Component>, Vec<Component>) =
        (path.components().collect(), base.components().collect());
    let common = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common <= 1 {
        return path.to_path_buf(); // only the root in common
    }
    let mut out: PathBuf = (common..b.len()).map(|_| "..").collect();
    out.extend(&p[common..]);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // Tests panic on purpose.
mod tests {
    use super::*;

    #[test]
    fn add_remove_reorder_and_advance() {
        let mut p = Playlist::default();
        for n in ["a", "b", "c"] {
            p.add(n);
        }
        assert!(p.reorder(0, 2));
        let names: Vec<_> = p.tracks.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(names, ["b", "c", "a"]);
        assert!(p.remove(1) && !p.remove(5) && !p.reorder(9, 0));
        assert_eq!(p.next_after(0), Some(1));
        assert_eq!(p.next_after(1), None);
        p.loop_playlist = true;
        assert_eq!(p.next_after(1), Some(0));
        p.auto_advance = false;
        assert_eq!(p.next_after(0), None);
    }

    #[test]
    fn parses_odd_files() {
        let raw = b"\xEF\xBB\xBF#EXTM3U\r\n# a comment\r\n#EXTINF:123,Caf\xc3\xa9 song\r\nsub/one.flac\r\n\r\nhttp://x/y.mp3\r\n/abs/two.mp3\r";
        let p = Playlist::from_m3u(raw, Path::new("/music"));
        assert_eq!(p.tracks.len(), 2);
        assert_eq!(p.tracks[0].path, "/music/sub/one.flac");
        assert_eq!(p.tracks[0].title.as_deref(), Some("Café song"));
        assert_eq!(p.tracks[1].title, None);
        assert!(p.tracks.iter().all(|t| t.missing)); // kept, flagged
        // a title belonging to a skipped URL does not leak onto the next file
        let p = Playlist::from_m3u(
            b"#EXTINF:1,Radio\nhttp://x\n#EXTGRP:g\nb.mp3\n",
            Path::new("/m"),
        );
        assert_eq!(p.tracks[0].title, None);
        let p = Playlist::from_m3u(b"#EXTINF:1,Kept\n#EXTGRP:g\nb.mp3\n", Path::new("/m"));
        assert_eq!(p.tracks[0].title.as_deref(), Some("Kept"));
    }

    #[test]
    fn latin1_fallback() {
        let p = Playlist::from_m3u(b"caf\xe9.mp3\n", Path::new("/m"));
        assert_eq!(p.tracks[0].path, "/m/café.mp3");
    }

    #[test]
    fn write_is_relative_and_round_trips() {
        let mut p = Playlist::default();
        p.add("/music/a/one.flac");
        p.add("/other/two.flac");
        p.tracks[0].title = Some("Ünï".into());
        let out = p.to_m3u(Path::new("/music"), true);
        let text = String::from_utf8(out.clone()).unwrap();
        assert!(text.starts_with("#EXTM3U\n#EXTINF:-1,Ünï\na/one.flac\n"));
        assert!(text.contains("\n/other/two.flac\n")); // only the root in common: stays absolute
        assert_eq!(
            relative_to(Path::new("/m/b/x"), Path::new("/m/a/c")),
            Path::new("../../b/x")
        );
        assert_eq!(
            relative_to(Path::new("/m/../x"), Path::new("/m/a")),
            Path::new("/m/../x")
        );
        let back = Playlist::from_m3u(&out, Path::new("/music"));
        assert_eq!(back.tracks[0].path, "/music/a/one.flac");
        assert_eq!(back.tracks[0].title.as_deref(), Some("Ünï"));
        let latin = p.to_m3u(Path::new("/music"), false);
        assert!(latin.contains(&0xDC)); // Ü as one Latin-1 byte
    }

    #[test]
    fn file_round_trip_flags_missing() {
        let dir = std::env::temp_dir().join(format!("slowdown-pl-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("real.wav"), b"x").unwrap();
        let mut p = Playlist::default();
        p.add(dir.join("real.wav").to_string_lossy());
        p.add(dir.join("gone.wav").to_string_lossy());
        let f = dir.join("set.m3u8");
        p.save_m3u(&f).unwrap();
        assert!(fs::read_to_string(&f).unwrap().contains("real.wav\n"));
        let back = Playlist::load_m3u(&f).unwrap();
        assert_eq!(back.name, "set");
        assert_eq!(back.tracks.len(), 2);
        assert!(!back.tracks[0].missing && back.tracks[1].missing);
        fs::remove_dir_all(&dir).unwrap();
    }
}
