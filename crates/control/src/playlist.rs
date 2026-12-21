// SPDX-License-Identifier: GPL-3.0-or-later
//! Playlist navigation shared by the window and the terminal player (SPEC-SESS-025,
//! SPEC-PLAY-010 AC4). `Nav` wraps a `session::Playlist` and says which track plays now and
//! which one to load next. It does no I/O besides the m3u files; the frontend loads the
//! track it returns (each song loads its own session, so settings reset on a track change).

use std::io;
use std::path::{Path, PathBuf};

use lento_session::Playlist;

/// The playlist, the track that plays now and a pending request to load another.
#[derive(Debug, Default)]
pub struct Nav {
    pub list: Playlist,
    /// The track that is loaded (`None` when the song is not in the list).
    pub current: Option<usize>,
    /// The row selected in the window's list (for the reorder keys).
    pub sel: Option<usize>,
    /// A track to load: set by `SongEnded`, next/previous, or a click; see `take_request`.
    pub request: Option<usize>,
    /// The `.m3u` the list came from or was last saved to.
    pub file: Option<PathBuf>,
    /// The list changed since it was loaded or saved.
    pub dirty: bool,
    /// `current` before the last `take_request`, and whether that request was an auto-advance.
    before: Option<usize>,
    auto: bool,
}

impl Nav {
    pub fn new(list: Playlist) -> Self {
        Self {
            list,
            ..Self::default()
        }
    }

    /// Reads an `.m3u`/`.m3u8` file.
    pub fn from_file(file: &Path) -> io::Result<Self> {
        Ok(Self {
            list: Playlist::load_m3u(file)?,
            file: Some(file.to_path_buf()),
            ..Self::default()
        })
    }

    /// Writes the list (`.m3u8` is UTF-8) and remembers the file.
    pub fn save(&mut self, file: &Path) -> io::Result<()> {
        self.list.save_m3u(file)?;
        self.file = Some(file.to_path_buf());
        self.dirty = false;
        Ok(())
    }

    /// There is a list to navigate.
    pub fn active(&self) -> bool {
        !self.list.tracks.is_empty()
    }

    /// The first track whose file exists.
    pub fn first_playable(&self) -> Option<usize> {
        self.list.tracks.iter().position(|t| !t.missing)
    }

    /// The nearest playable track after (`fwd`) or before `from`; wraps only with
    /// `loop_playlist`.
    fn neighbour(&self, from: usize, fwd: bool) -> Option<usize> {
        let n = self.list.tracks.len();
        let mut i = from;
        for _ in 0..n {
            i = match (fwd, i) {
                (true, i) if i + 1 < n => i + 1,
                (true, _) if self.list.loop_playlist => 0,
                (false, i) if i > 0 => i - 1,
                (false, _) if self.list.loop_playlist => n - 1,
                _ => return None,
            };
            if !self.list.tracks[i].missing {
                return Some(i);
            }
        }
        None
    }

    /// `Event::SongEnded`: with auto-advance on, asks for the next playable track (wrapping
    /// with `loop_playlist`).
    pub fn on_song_ended(&mut self) {
        if let (Some(c), true) = (self.current, self.list.auto_advance) {
            self.request = self.neighbour(c, true);
            self.auto = true;
        }
    }

    /// The song of `path` could not be opened: the track is marked missing and `current` goes
    /// back. After an auto-advance the next playable track is requested.
    pub fn failed(&mut self, path: &Path) {
        let Some(i) = self
            .list
            .tracks
            .iter()
            .position(|t| Path::new(&t.path) == path)
        else {
            return;
        };
        self.list.tracks[i].missing = true;
        if self.current == Some(i) {
            self.current = self.before;
            if std::mem::take(&mut self.auto) {
                self.current = Some(i);
                self.on_song_ended();
                self.before = self.current;
            }
        }
    }

    /// The next / previous key (works with auto-advance off). Returns a message when there
    /// is nowhere to go.
    pub fn step(&mut self, fwd: bool) -> Option<&'static str> {
        if !self.active() {
            return Some("no playlist");
        }
        let to = match self.current {
            Some(c) => self.neighbour(c, fwd),
            // Nothing from the list plays: "next" starts at the top.
            None => self.first_playable().filter(|_| fwd),
        };
        self.request = to.or(self.request);
        self.auto = false;
        match to {
            Some(_) => None,
            None if fwd => Some("last track"),
            None => Some("first track"),
        }
    }

    /// Asks for track `i` (a click); a missing track is refused.
    pub fn select(&mut self, i: usize) -> bool {
        let ok = self.list.tracks.get(i).is_some_and(|t| !t.missing);
        if ok {
            self.request = Some(i);
            self.auto = false;
        }
        ok
    }

    /// Takes the pending request: the track becomes the current one and its path is returned.
    pub fn take_request(&mut self) -> Option<PathBuf> {
        let i = self.request.take()?;
        let t = self.list.tracks.get(i)?;
        self.before = self.current;
        self.current = Some(i);
        Some(PathBuf::from(&t.path))
    }

    /// A song was opened (by the list or by hand): the current track is the one with its path.
    pub fn note_opened(&mut self, path: &Path) {
        self.current = self
            .list
            .tracks
            .iter()
            .position(|t| Path::new(&t.path) == path);
    }

    /// Appends a track.
    pub fn add(&mut self, path: &Path) -> usize {
        self.add_titled(path, None)
    }

    /// Appends a track that already has a known title (a recent file's, for example).
    pub fn add_titled(&mut self, path: &Path, title: Option<String>) -> usize {
        self.dirty = true;
        let i = self.list.add(path.to_string_lossy());
        self.list.tracks[i].missing = !path.exists();
        self.list.tracks[i].title = title;
        i
    }

    /// Removes track `i`; the current track and the selection keep pointing at their songs.
    pub fn remove(&mut self, i: usize) {
        if !self.list.remove(i) {
            return;
        }
        self.dirty = true;
        let fix = |x: Option<usize>| match x {
            Some(x) if x == i => None,
            Some(x) if x > i => Some(x - 1),
            x => x,
        };
        (self.current, self.sel, self.request) =
            (fix(self.current), fix(self.sel), fix(self.request));
    }

    /// Moves track `from` to index `to`; `current` and `sel` follow their tracks.
    pub fn reorder(&mut self, from: usize, to: usize) {
        let n = self.list.tracks.len();
        if !self.list.reorder(from, to) {
            return;
        }
        self.dirty = true;
        let to = to.min(n - 1);
        let fix = |x: Option<usize>| {
            x.map(|x| match x {
                x if x == from => to,
                x if from < x && x <= to => x - 1,
                x if to <= x && x < from => x + 1,
                x => x,
            })
        };
        (self.current, self.sel, self.request) =
            (fix(self.current), fix(self.sel), fix(self.request));
    }

    /// Moves the selected row one place up or down (`Ctrl/Shift+Up/Down`).
    pub fn move_selected(&mut self, up: bool) {
        let Some(s) = self.sel else { return };
        let to = if up { s.checked_sub(1) } else { Some(s + 1) };
        if let Some(to) = to.filter(|&t| t < self.list.tracks.len()) {
            self.reorder(s, to);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn nav(n: usize) -> Nav {
        let mut x = Nav::default();
        for i in 0..n {
            x.list.add(format!("/t/{i}.wav"));
        }
        x
    }

    fn paths(x: &Nav) -> Vec<String> {
        x.list.tracks.iter().map(|t| t.path.clone()).collect()
    }

    #[test]
    fn ended_advances_and_stops_at_the_end() {
        let mut x = nav(3);
        x.current = Some(0);
        x.on_song_ended();
        assert_eq!(x.take_request(), Some("/t/1.wav".into()));
        assert_eq!(x.current, Some(1));
        x.current = Some(2);
        x.on_song_ended();
        assert_eq!(x.request, None);
    }

    #[test]
    fn loop_playlist_wraps_and_auto_advance_off_stays() {
        let mut x = nav(2);
        x.current = Some(1);
        x.list.loop_playlist = true;
        x.on_song_ended();
        assert_eq!(x.request, Some(0));
        x.request = None;
        x.list.auto_advance = false;
        x.on_song_ended();
        assert_eq!(x.request, None);
        // The keys still step.
        assert_eq!(x.step(true), None);
        assert_eq!(x.request, Some(0));
    }

    #[test]
    fn missing_tracks_are_skipped() {
        let mut x = nav(4);
        x.list.tracks[1].missing = true;
        x.list.tracks[2].missing = true;
        x.current = Some(0);
        x.on_song_ended();
        assert_eq!(x.request, Some(3));
        assert!(!x.select(1));
        x.current = Some(3);
        assert_eq!(x.step(false), None);
        assert_eq!(x.request, Some(0));
        x.current = Some(0);
        assert_eq!(x.step(false), Some("first track"));
    }

    #[test]
    fn reorder_follows_the_current_track() {
        let mut x = nav(4);
        x.current = Some(1);
        x.sel = Some(3);
        x.reorder(3, 0);
        assert_eq!((x.current, x.sel), (Some(2), Some(0)));
        x.reorder(2, 3);
        assert_eq!(x.current, Some(3));
        assert_eq!(paths(&x)[3], "/t/1.wav");
        x.sel = Some(0);
        x.move_selected(true); // already first
        assert_eq!(x.sel, Some(0));
        x.move_selected(false);
        assert_eq!(x.sel, Some(1));
        x.remove(1);
        assert_eq!((x.sel, x.current), (None, Some(2)));
    }

    #[test]
    fn m3u_round_trip_keeps_the_order() {
        let d = tempfile::tempdir().unwrap();
        let mut x = Nav::default();
        for n in ["b", "a", "c"] {
            let p = d.path().join(format!("{n}.wav"));
            std::fs::write(&p, b"").unwrap();
            x.add(&p);
        }
        x.reorder(2, 0);
        let f = d.path().join("l.m3u8");
        x.save(&f).unwrap();
        assert!(!x.dirty);
        let y = Nav::from_file(&f).unwrap();
        assert_eq!(paths(&y), paths(&x));
        assert!(y.list.tracks.iter().all(|t| !t.missing));
        std::fs::remove_file(d.path().join("a.wav")).unwrap();
        let mut y = Nav::from_file(&f).unwrap();
        assert!(y.list.tracks[2].missing);
        y.remove(2);
        assert_eq!(y.list.tracks.len(), 2);
    }

    #[test]
    fn next_with_no_current_starts_at_the_top() {
        let mut x = nav(2);
        assert_eq!(x.step(true), None);
        assert_eq!(x.request, Some(0));
        assert_eq!(Nav::default().step(true), Some("no playlist"));
    }

    #[test]
    fn a_failed_open_marks_missing_restores_current_and_advances() {
        let mut x = nav(4);
        x.current = Some(0);
        x.on_song_ended();
        let p = x.take_request().unwrap();
        x.failed(&p); // auto-advance: on to track 2
        assert!(x.list.tracks[1].missing);
        assert_eq!(x.take_request(), Some("/t/2.wav".into()));
        // A click that fails keeps the old current and asks for nothing.
        assert!(x.select(3));
        let p = x.take_request().unwrap();
        x.failed(&p);
        assert_eq!((x.current, x.request), (Some(2), None));
    }

    /// SPEC-SESS-025 AC1: each track keeps its own session; a track change restores that
    /// track's speed and loop, and a track without a session gets the defaults.
    #[test]
    fn a_track_change_restores_that_tracks_speed_and_loop() {
        use crate::session::{Opened, new_view, open_song, param_commands};
        let d = tempfile::tempdir().unwrap();
        let store = lento_session::Store::new(d.path().join("s"));
        let mut x = Nav::default();
        for (i, speed) in [(1u8, 0.6), (2, 1.2), (3, 1.0)] {
            let f = d.path().join(format!("{i}.bin"));
            std::fs::write(&f, vec![i; 4096]).unwrap();
            x.add(&f);
            if i == 3 {
                continue; // no session
            }
            let Opened::Ready(c) = open_song(&store, &f).unwrap() else {
                panic!("fresh");
            };
            let mut s = c.session.clone();
            s.playback.speed = speed;
            s.temp_loop = Some(lento_session::Loop {
                id: "temp".into(),
                a: f64::from(i),
                b: f64::from(i) + 2.0,
                enabled: true,
                ..Default::default()
            });
            c.save(&s).unwrap();
        }
        x.current = Some(0);
        let mut seen = vec![];
        loop {
            x.on_song_ended();
            let Some(p) = x.take_request() else { break };
            let Opened::Ready(c) = open_song(&store, &p).unwrap() else {
                panic!("ready");
            };
            let mut v = new_view(c.session, Default::default(), Default::default());
            param_commands(&mut v);
            let r = v.session.restore(30.0);
            seen.push((v.speed.ratio(), r.loop_.map(|l| l.region.a().secs())));
        }
        assert_eq!(seen.len(), 2);
        assert!((seen[0].0 - 1.2).abs() < 1e-9);
        assert_eq!(seen[0].1, Some(2.0));
        assert!((seen[1].0 - 1.0).abs() < 1e-9);
        assert_eq!(seen[1].1, None);
    }
}
