// SPDX-License-Identifier: GPL-3.0-or-later
//! Files, recent songs and playlists for the sidebar (SPEC-GUI-012): [`Library`], the plain-Rust
//! presenter, and `LibraryModel`, the QObject QML sees. The file dialogs are QML
//! (`FileDialog`); their results arrive here as URLs ([`local_path`]). Lists go to QML as JSON
//! text (`JSON.parse` in the view), which keeps the bridge small.

// cxx-qt 0.10 generates a public handler type per `#[qsignal]` without `Debug`.
#![allow(missing_debug_implementations)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use lento_session::Store;

use crate::playlist::PlaylistSet;

/// File name extensions the open dialog and a drop accept (as the egui window's filter).
pub const AUDIO_EXTS: &[&str] = &[
    "wav", "flac", "mp3", "ogg", "oga", "opus", "m4a", "mp4", "mov", "aac", "aif", "aiff",
];

/// A JSON string literal.
pub fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

pub fn is_audio(p: &Path) -> bool {
    AUDIO_EXTS.contains(&ext(p).as_str())
}

pub fn is_playlist(p: &Path) -> bool {
    matches!(ext(p).as_str(), "m3u" | "m3u8")
}

/// The local path of a `file://` URL (percent-decoded) or a plain path; `None` for another
/// scheme.
pub fn local_path(url: &str) -> Option<PathBuf> {
    let rest = match url.strip_prefix("file://") {
        Some(r) => r,
        None if url.contains("://") => return None,
        None => return Some(PathBuf::from(url)),
    };
    // `file://host/path` is not local; `file:///path` and `file://localhost/path` are.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = rest
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok().map(PathBuf::from)
}

/// Where the playlists live: `LENTO_PLAYLIST_DIR`, else `playlists` beside the session store.
pub fn playlist_dir(store: Option<&Store>) -> Option<PathBuf> {
    std::env::var_os("LENTO_PLAYLIST_DIR")
        .map(PathBuf::from)
        .or_else(|| store.map(|s| s.dir().with_file_name("playlists")))
}

/// The playlists, shared by the library model and the player.
pub type Shared = Arc<Mutex<PlaylistSet>>;

/// The process-wide playlists (loaded from the environment's directory on first use).
pub fn shared() -> Shared {
    static SET: OnceLock<Shared> = OnceLock::new();
    SET.get_or_init(|| {
        let store = Store::from_env();
        Arc::new(Mutex::new(PlaylistSet::load(playlist_dir(store.as_ref()))))
    })
    .clone()
}

/// The sidebar's data: the recent songs (from the session store) and the playlists.
#[derive(Debug, Default)]
pub struct Library {
    store: Option<Store>,
    sets: Shared,
}

impl Library {
    pub fn new(store: Option<Store>) -> Self {
        let sets = PlaylistSet::load(playlist_dir(store.as_ref()));
        Library {
            store,
            sets: Arc::new(Mutex::new(sets)),
        }
    }

    /// The app's library: the playlists are the process-wide [`shared`] set, the same one the
    /// player (`PlayerModel`) steps through with the keys and at the end of a song.
    pub fn from_env() -> Self {
        Library {
            store: Store::from_env(),
            sets: shared(),
        }
    }

    /// The playlists (locked; GUI thread only, so never contended).
    pub fn sets(&self) -> MutexGuard<'_, PlaylistSet> {
        self.sets.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `[{"title", "path", "missing"}]`, newest first; the title is the stored one, else the
    /// file name.
    pub fn recent_json(&self) -> String {
        let rows = self
            .store
            .as_ref()
            .and_then(|s| s.recent().ok())
            .unwrap_or_default();
        let rows: Vec<String> = rows
            .iter()
            .map(|r| {
                let title = r
                    .title
                    .clone()
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| {
                        Path::new(&r.path)
                            .file_name()
                            .map_or_else(|| r.path.clone(), |n| n.to_string_lossy().into_owned())
                    });
                format!(
                    "{{\"title\":{},\"path\":{},\"missing\":{}}}",
                    json_str(&title),
                    json_str(&r.path),
                    r.missing
                )
            })
            .collect();
        format!("[{}]", rows.join(","))
    }

    pub fn remove_recent(&self, path: &str) {
        if let Some(s) = &self.store {
            let _ = s.remove_recent(path);
        }
    }

    /// The stored title of a recent song.
    fn recent_title(&self, path: &str) -> Option<String> {
        self.store
            .as_ref()
            .and_then(|s| s.recent().ok())
            .and_then(|v| v.into_iter().find(|r| r.path == path))
            .and_then(|r| r.title)
    }

    /// Adds a recent song (with its stored title) to playlist `i`.
    pub fn add_recent_to(&mut self, i: usize, path: &str) -> bool {
        let title = self.recent_title(path);
        self.sets().add(i, Path::new(path), title)
    }

    /// Adds a recent song (with its stored title) to the active playlist, made when there is
    /// none.
    pub fn add_recent(&mut self, path: &str) -> bool {
        let title = self.recent_title(path);
        self.sets().add_active(Path::new(path), title)
    }

    /// A drop of `urls` (newline-separated): playlist files are imported, audio files after
    /// the first are added to the active playlist. Returns the song to open, if any.
    pub fn drop_urls(&mut self, urls: &str) -> Option<PathBuf> {
        let mut first = None;
        for p in urls.lines().filter_map(local_path) {
            if is_playlist(&p) {
                self.sets().import(&p);
            } else if is_audio(&p) {
                if first.is_none() {
                    first = Some(p);
                } else {
                    self.sets().add_active(&p, None);
                }
            }
        }
        first
    }
}

#[cxx_qt::bridge]
pub mod qobject {
    // SAFETY: only declares `QString` as cxx-qt-lib's own type; no foreign function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        /// Recent songs and playlists as QML sees them (`LibraryModel { }`). `recent`,
        /// `playlists` and `tracks` are JSON arrays (see `Library`), `tracks` those of the
        /// playlist `active` (-1 without one). Opening a song stays with `PlayerModel.open`;
        /// the methods that pick a track return its path.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, recent, READ, NOTIFY)]
        #[qproperty(QString, playlists, READ, NOTIFY)]
        #[qproperty(QString, tracks, READ, NOTIFY)]
        #[qproperty(i32, active, READ, NOTIFY)]
        type LibraryModel = super::LibraryModelRust;

        /// Reads the recent list again (after a song opened).
        #[qinvokable]
        #[cxx_name = "refreshRecent"]
        fn refresh_recent(self: Pin<&mut LibraryModel>);
        #[qinvokable]
        #[cxx_name = "removeRecent"]
        fn remove_recent(self: Pin<&mut LibraryModel>, path: &QString);
        /// A name for the new playlist; false when it is empty or taken.
        #[qinvokable]
        #[cxx_name = "createPlaylist"]
        fn create_playlist(self: Pin<&mut LibraryModel>, name: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "renamePlaylist"]
        fn rename_playlist(self: Pin<&mut LibraryModel>, i: i32, name: &QString) -> bool;
        #[qinvokable]
        #[cxx_name = "deletePlaylist"]
        fn delete_playlist(self: Pin<&mut LibraryModel>, i: i32);
        #[qinvokable]
        #[cxx_name = "selectPlaylist"]
        fn select_playlist(self: Pin<&mut LibraryModel>, i: i32);
        /// Adds a recent song to playlist `i`.
        #[qinvokable]
        #[cxx_name = "addRecentTo"]
        fn add_recent_to(self: Pin<&mut LibraryModel>, i: i32, path: &QString) -> bool;
        /// Adds a recent song to the active playlist (made when there is none).
        #[qinvokable]
        #[cxx_name = "addRecent"]
        fn add_recent(self: Pin<&mut LibraryModel>, path: &QString) -> bool;
        /// Adds a file (path or URL) to the active playlist (made when there is none).
        #[qinvokable]
        #[cxx_name = "addTrack"]
        fn add_track(self: Pin<&mut LibraryModel>, url: &QString);
        #[qinvokable]
        #[cxx_name = "removeTrack"]
        fn remove_track(self: Pin<&mut LibraryModel>, i: i32);
        #[qinvokable]
        #[cxx_name = "moveTrack"]
        fn move_track(self: Pin<&mut LibraryModel>, from: i32, to: i32);
        /// Imports a `.m3u`/`.m3u8` (path or URL) as a playlist.
        #[qinvokable]
        #[cxx_name = "importPlaylist"]
        fn import_playlist(self: Pin<&mut LibraryModel>, url: &QString) -> bool;
        /// Track `i` of the active playlist becomes current: its path, "" when it is missing.
        #[qinvokable]
        #[cxx_name = "playTrack"]
        fn play_track(self: Pin<&mut LibraryModel>, i: i32) -> QString;
        /// The next or previous playable track's path, "" when there is none.
        #[qinvokable]
        fn step(self: Pin<&mut LibraryModel>, forward: bool) -> QString;
        /// A song was opened (by any route): mark it current in the active playlist.
        #[qinvokable]
        #[cxx_name = "noteOpened"]
        fn note_opened(self: Pin<&mut LibraryModel>, path: &QString);
        /// The audio file patterns for a dialog filter: "*.wav *.flac ...".
        #[qinvokable]
        #[cxx_name = "audioGlobs"]
        fn audio_globs(self: &LibraryModel) -> QString;
        /// A local path for a dialog's or a drop's URL, "" for a non-local one.
        #[qinvokable]
        #[cxx_name = "localPath"]
        fn local_path(self: &LibraryModel, url: &QString) -> QString;
        /// Dropped URLs (newline-separated): playlists import, audio after the first is added
        /// to the active playlist; returns the song to open ("" for none).
        #[qinvokable]
        #[cxx_name = "dropUrls"]
        fn drop_urls(self: Pin<&mut LibraryModel>, urls: &QString) -> QString;
    }

    impl cxx_qt::Initialize for LibraryModel {}
}

use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;

/// Rust state behind `LibraryModel`.
#[derive(Debug, Default)]
pub struct LibraryModelRust {
    recent: QString,
    playlists: QString,
    tracks: QString,
    active: i32,
    lib: Library,
}

impl cxx_qt::Initialize for qobject::LibraryModel {
    fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().lib = Library::from_env();
        self.as_mut().publish(true);
    }
}

fn path_text(p: Option<PathBuf>) -> QString {
    p.map_or_else(QString::default, |p| QString::from(&*p.to_string_lossy()))
}

impl qobject::LibraryModel {
    /// Copy the lists into the properties; each signal fires only when its text changed.
    fn publish(mut self: Pin<&mut Self>, recent: bool) {
        let (r, p, t, a) = {
            let this = self.as_ref();
            let l = &this.rust().lib;
            // One lock for all three (a second `sets()` in the same expression would deadlock).
            let sets = l.sets();
            (
                recent.then(|| l.recent_json()),
                sets.lists_json(),
                sets.tracks_json(),
                sets.active().map_or(-1, |a| a as i32),
            )
        };
        if let Some(r) = r {
            self.as_mut().set_recent_text(QString::from(&r));
        }
        self.as_mut().set_playlists_text(QString::from(&p));
        self.as_mut().set_tracks_text(QString::from(&t));
        self.as_mut().set_active_value(a);
    }

    fn set_recent_text(mut self: Pin<&mut Self>, v: QString) {
        if self.rust().recent != v {
            self.as_mut().rust_mut().recent = v;
            self.recent_changed();
        }
    }

    fn set_playlists_text(mut self: Pin<&mut Self>, v: QString) {
        if self.rust().playlists != v {
            self.as_mut().rust_mut().playlists = v;
            self.playlists_changed();
        }
    }

    fn set_tracks_text(mut self: Pin<&mut Self>, v: QString) {
        if self.rust().tracks != v {
            self.as_mut().rust_mut().tracks = v;
            self.tracks_changed();
        }
    }

    fn set_active_value(mut self: Pin<&mut Self>, v: i32) {
        if self.rust().active != v {
            self.as_mut().rust_mut().active = v;
            self.active_changed();
        }
    }

    /// Run `f` on the library, then publish (the recent list too when `recent`).
    fn edit<T>(mut self: Pin<&mut Self>, recent: bool, f: impl FnOnce(&mut Library) -> T) -> T {
        let out = f(&mut self.as_mut().rust_mut().lib);
        self.publish(recent);
        out
    }

    pub fn refresh_recent(self: Pin<&mut Self>) {
        self.publish(true);
    }

    pub fn remove_recent(self: Pin<&mut Self>, path: &QString) {
        let p = path.to_string();
        self.edit(true, |l| l.remove_recent(&p));
    }

    pub fn create_playlist(self: Pin<&mut Self>, name: &QString) -> bool {
        let n = name.to_string();
        self.edit(false, |l| l.sets().create(&n))
    }

    pub fn rename_playlist(self: Pin<&mut Self>, i: i32, name: &QString) -> bool {
        let n = name.to_string();
        self.edit(false, |l| {
            usize::try_from(i).is_ok_and(|i| l.sets().rename(i, &n))
        })
    }

    pub fn delete_playlist(self: Pin<&mut Self>, i: i32) {
        if let Ok(i) = usize::try_from(i) {
            self.edit(false, |l| l.sets().delete(i));
        }
    }

    pub fn select_playlist(self: Pin<&mut Self>, i: i32) {
        if let Ok(i) = usize::try_from(i) {
            self.edit(false, |l| l.sets().select(i));
        }
    }

    pub fn add_recent_to(self: Pin<&mut Self>, i: i32, path: &QString) -> bool {
        let p = path.to_string();
        self.edit(false, |l| {
            usize::try_from(i).is_ok_and(|i| l.add_recent_to(i, &p))
        })
    }

    pub fn add_recent(self: Pin<&mut Self>, path: &QString) -> bool {
        let p = path.to_string();
        self.edit(false, |l| l.add_recent(&p))
    }

    pub fn add_track(self: Pin<&mut Self>, url: &QString) {
        if let Some(p) = local_path(&url.to_string()) {
            self.edit(false, |l| l.sets().add_active(&p, None));
        }
    }

    pub fn remove_track(self: Pin<&mut Self>, i: i32) {
        if let Ok(i) = usize::try_from(i) {
            self.edit(false, |l| l.sets().remove_track(i));
        }
    }

    pub fn move_track(self: Pin<&mut Self>, from: i32, to: i32) {
        if let (Ok(f), Ok(t)) = (usize::try_from(from), usize::try_from(to)) {
            self.edit(false, |l| l.sets().move_track(f, t));
        }
    }

    pub fn import_playlist(self: Pin<&mut Self>, url: &QString) -> bool {
        let Some(p) = local_path(&url.to_string()) else {
            return false;
        };
        self.edit(false, |l| l.sets().import(&p))
    }

    pub fn play_track(self: Pin<&mut Self>, i: i32) -> QString {
        let Ok(i) = usize::try_from(i) else {
            return QString::default();
        };
        path_text(self.edit(false, |l| l.sets().play_track(i)))
    }

    pub fn step(self: Pin<&mut Self>, forward: bool) -> QString {
        path_text(self.edit(false, |l| l.sets().step(forward)))
    }

    pub fn note_opened(self: Pin<&mut Self>, path: &QString) {
        let p = PathBuf::from(path.to_string());
        self.edit(true, |l| l.sets().note_opened(&p));
    }

    pub fn audio_globs(&self) -> QString {
        let g: Vec<String> = AUDIO_EXTS.iter().map(|e| format!("*.{e}")).collect();
        QString::from(&g.join(" "))
    }

    pub fn local_path(&self, url: &QString) -> QString {
        path_text(local_path(&url.to_string()))
    }

    pub fn drop_urls(self: Pin<&mut Self>, urls: &QString) -> QString {
        let u = urls.to_string();
        path_text(self.edit(false, |l| l.drop_urls(&u)))
    }
}
