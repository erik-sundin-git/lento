// SPDX-License-Identifier: GPL-3.0-or-later
//! The named playlists of the sidebar (SPEC-SESS-025): a set of `lento_control::playlist::Nav`
//! lists, each kept as `<dir>/<name>.m3u8` and written after every change. Plain Rust, no Qt;
//! `files::LibraryModel` is the QObject over it. File I/O happens here, on the GUI thread, but
//! only on a user action and on small files.

use std::path::{Path, PathBuf};

use lento_control::playlist::Nav;

use crate::files::json_str;

/// The playlists and which one the sidebar shows.
#[derive(Debug, Default)]
pub struct PlaylistSet {
    dir: Option<PathBuf>,
    lists: Vec<(String, Nav)>,
    active: usize,
}

/// A playlist name usable as a file stem: no separators or reserved characters, not empty.
pub fn clean_name(name: &str) -> Option<String> {
    let n: String = name
        .trim()
        .chars()
        .filter(|c| {
            !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()
        })
        .collect();
    let n = n.trim().trim_start_matches('.').to_owned();
    (!n.is_empty()).then_some(n)
}

impl PlaylistSet {
    /// The lists found in `dir` (`None`: nothing is stored, tests), sorted by name.
    pub fn load(dir: Option<PathBuf>) -> Self {
        let mut lists = Vec::new();
        if let Some(d) = &dir
            && let Ok(rd) = std::fs::read_dir(d)
        {
            for e in rd.flatten() {
                let p = e.path();
                let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
                if ext != "m3u8" {
                    continue;
                }
                let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if let Ok(mut nav) = Nav::from_file(&p) {
                    nav.list.name = stem.to_owned();
                    nav.list.refresh_missing();
                    lists.push((stem.to_owned(), nav));
                }
            }
        }
        lists.sort_by_key(|l| l.0.to_lowercase());
        PlaylistSet {
            dir,
            lists,
            active: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.lists.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lists.is_empty()
    }

    pub fn active(&self) -> Option<usize> {
        (self.active < self.lists.len()).then_some(self.active)
    }

    pub fn name(&self, i: usize) -> Option<&str> {
        self.lists.get(i).map(|l| l.0.as_str())
    }

    pub fn nav(&self, i: usize) -> Option<&Nav> {
        self.lists.get(i).map(|l| &l.1)
    }

    /// The active list's navigator: the player swaps it into its view while it works, so the
    /// keys, the end of a song and a failed open act on the list the sidebar shows.
    pub fn active_nav_mut(&mut self) -> Option<&mut Nav> {
        self.lists.get_mut(self.active).map(|l| &mut l.1)
    }

    pub fn select(&mut self, i: usize) {
        if i < self.lists.len() {
            self.active = i;
        }
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(format!("{name}.m3u8")))
    }

    fn save(&mut self, i: usize) {
        let Some(file) = self.lists.get(i).and_then(|l| self.file(&l.0)) else {
            return;
        };
        if let Some(d) = file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Some(l) = self.lists.get_mut(i) {
            let _ = l.1.save(&file);
        }
    }

    fn taken(&self, name: &str, except: Option<usize>) -> bool {
        self.lists
            .iter()
            .enumerate()
            .any(|(i, l)| Some(i) != except && l.0.to_lowercase() == name.to_lowercase())
    }

    /// A new empty playlist, which becomes the active one. False for a bad or taken name.
    pub fn create(&mut self, name: &str) -> bool {
        let Some(n) = clean_name(name).filter(|n| !self.taken(n, None)) else {
            return false;
        };
        let mut nav = Nav::default();
        nav.list.name.clone_from(&n);
        self.lists.push((n, nav));
        self.active = self.lists.len() - 1;
        self.save(self.active);
        true
    }

    pub fn rename(&mut self, i: usize, name: &str) -> bool {
        let Some(n) = clean_name(name).filter(|n| !self.taken(n, Some(i))) else {
            return false;
        };
        let Some(old) = self.lists.get(i).map(|l| l.0.clone()) else {
            return false;
        };
        let (from, to) = (self.file(&old), self.file(&n));
        if let (Some(from), Some(to)) = (from, to)
            && from.exists()
            && std::fs::rename(&from, &to).is_err()
        {
            return false;
        }
        self.lists[i].0.clone_from(&n);
        self.lists[i].1.list.name = n;
        self.lists[i].1.file = self.file(&self.lists[i].0);
        true
    }

    pub fn delete(&mut self, i: usize) {
        if i >= self.lists.len() {
            return;
        }
        let (name, _) = self.lists.remove(i);
        if let Some(f) = self.file(&name) {
            let _ = std::fs::remove_file(f);
        }
        if self.active >= self.lists.len() {
            self.active = self.lists.len().saturating_sub(1);
        } else if self.active > i {
            self.active -= 1;
        }
    }

    /// Adds `path` (with a known `title`) to list `i`; false when `i` does not exist.
    pub fn add(&mut self, i: usize, path: &Path, title: Option<String>) -> bool {
        let Some(l) = self.lists.get_mut(i) else {
            return false;
        };
        l.1.add_titled(path, title);
        self.save(i);
        true
    }

    /// Adds `path` to the active list, creating "Playlist" when there is none.
    pub fn add_active(&mut self, path: &Path, title: Option<String>) -> bool {
        if self.lists.is_empty() {
            self.create("Playlist");
        }
        let a = self.active;
        self.add(a, path, title)
    }

    pub fn remove_track(&mut self, t: usize) {
        if let Some(a) = self.active() {
            self.lists[a].1.remove(t);
            self.save(a);
        }
    }

    pub fn move_track(&mut self, from: usize, to: usize) {
        if let Some(a) = self.active() {
            self.lists[a].1.reorder(from, to);
            self.save(a);
        }
    }

    /// Imports an `.m3u`/`.m3u8` as a new playlist named after the file; the active one.
    pub fn import(&mut self, file: &Path) -> bool {
        let Ok(mut nav) = Nav::from_file(file) else {
            return false;
        };
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Playlist");
        let base = clean_name(stem).unwrap_or_else(|| "Playlist".into());
        let mut n = base.clone();
        let mut k = 2;
        while self.taken(&n, None) {
            n = format!("{base} {k}");
            k += 1;
        }
        nav.list.name.clone_from(&n);
        nav.list.refresh_missing();
        self.lists.push((n, nav));
        self.active = self.lists.len() - 1;
        self.save(self.active);
        true
    }

    /// Track `t` of the active list becomes the current one; its path to open.
    pub fn play_track(&mut self, t: usize) -> Option<PathBuf> {
        let nav = &mut self.lists.get_mut(self.active)?.1;
        nav.select(t).then(|| nav.take_request()).flatten()
    }

    /// The next (`fwd`) or previous playable track of the active list.
    pub fn step(&mut self, fwd: bool) -> Option<PathBuf> {
        let nav = &mut self.lists.get_mut(self.active)?.1;
        nav.step(fwd);
        nav.take_request()
    }

    /// A song was opened by hand or from a list: mark it as current in the active list.
    pub fn note_opened(&mut self, path: &Path) {
        if let Some(l) = self.lists.get_mut(self.active) {
            l.1.note_opened(path);
        }
    }

    /// `[{"name", "count", "active"}]`
    pub fn lists_json(&self) -> String {
        let rows: Vec<String> = self
            .lists
            .iter()
            .enumerate()
            .map(|(i, l)| {
                format!(
                    "{{\"name\":{},\"count\":{},\"active\":{}}}",
                    json_str(&l.0),
                    l.1.list.tracks.len(),
                    i == self.active
                )
            })
            .collect();
        format!("[{}]", rows.join(","))
    }

    /// The active list's rows: `[{"title", "path", "missing", "current"}]`; the title is the
    /// stored one, else the file name.
    pub fn tracks_json(&self) -> String {
        let Some(nav) = self.lists.get(self.active).map(|l| &l.1) else {
            return "[]".into();
        };
        let rows: Vec<String> = nav
            .list
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let title = t
                    .title
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        Path::new(&t.path)
                            .file_name()
                            .map_or_else(|| t.path.clone(), |n| n.to_string_lossy().into_owned())
                    });
                format!(
                    "{{\"title\":{},\"path\":{},\"missing\":{},\"current\":{}}}",
                    json_str(&title),
                    json_str(&t.path),
                    t.missing,
                    nav.current == Some(i)
                )
            })
            .collect();
        format!("[{}]", rows.join(","))
    }
}
