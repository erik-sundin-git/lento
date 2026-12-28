// SPDX-License-Identifier: GPL-3.0-or-later
//! Q12: the library presenter (recent rows, playlists, drops, URLs) on temp directories, no Qt
//! application; and the QML `FileDrop`/sidebar behaviour is in `qml/pass/tst_sidebar.qml`.

use std::path::{Path, PathBuf};

use lento_gui::files::{Library, is_audio, is_playlist, local_path};
use lento_session::Store;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lento-gui-q12-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

/// A library over `<dir>/sessions` with the playlists beside it (`LENTO_PLAYLIST_DIR` is not
/// read here: `playlist_dir` falls back to the sibling when it is unset).
fn lib(dir: &Path) -> (Library, Store) {
    let store = Store::new(dir.join("sessions"));
    (Library::new(Some(store.clone())), store)
}

fn file(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, b"x").expect("write");
    p
}

fn rows(json: &str) -> Vec<(String, bool)> {
    // `[{"title":"a","path":"..","missing":false}, ...]`: titles and the missing flag only.
    json.split("\"title\":\"")
        .skip(1)
        .map(|r| {
            let t = r.split('"').next().unwrap_or("").to_owned();
            (t, r.contains("\"missing\":true"))
        })
        .collect()
}

#[test]
fn recent_rows_are_newest_first_with_title_or_file_name_and_missing_flag() {
    let d = temp("recent");
    let (l, store) = lib(&d);
    let a = file(&d, "a.wav");
    let b = file(&d, "b.wav");
    store.touch_recent(&a, Some("Song A")).expect("touch");
    store.touch_recent(&b, None).expect("touch");
    std::fs::remove_file(&a).expect("rm");
    assert_eq!(
        rows(&l.recent_json()),
        vec![("b.wav".to_owned(), false), ("Song A".to_owned(), true)]
    );
}

#[test]
fn a_recent_song_goes_to_the_chosen_playlist_with_its_title() {
    let d = temp("add");
    let (mut l, store) = lib(&d);
    let a = file(&d, "a.wav");
    store.touch_recent(&a, Some("Song A")).expect("touch");
    assert!(l.sets().create("One"));
    assert!(l.sets().create("Two"));
    assert!(l.add_recent_to(0, &a.to_string_lossy()));
    assert!(!l.add_recent_to(5, &a.to_string_lossy()));
    l.sets().select(0);
    assert_eq!(
        rows(&l.sets().tracks_json()),
        vec![("Song A".to_owned(), false)]
    );
    l.sets().select(1);
    assert!(rows(&l.sets().tracks_json()).is_empty());
}

#[test]
fn playlists_create_rename_delete_and_survive_a_restart() {
    let d = temp("lists");
    let (l, _) = lib(&d);
    assert!(l.sets().create("Jazz"));
    assert!(
        !l.sets().create("jazz"),
        "names are unique, case-insensitively"
    );
    assert!(!l.sets().create("  "));
    assert!(l.sets().create("Rock/Pop"));
    let t = file(&d, "t.wav");
    l.sets().add(1, &t, None);
    assert!(l.sets().rename(1, "Rock"));
    let (again, _) = lib(&d);
    assert_eq!(again.sets().lists_json().matches("\"name\"").count(), 2);
    assert!(
        again
            .sets()
            .lists_json()
            .contains("\"name\":\"Rock\",\"count\":1")
    );
    l.sets().delete(0);
    let (again, _) = lib(&d);
    assert_eq!(again.sets().len(), 1);
}

#[test]
fn tracks_reorder_remove_and_step_through_the_list() {
    let d = temp("tracks");
    let (l, _) = lib(&d);
    l.sets().create("L");
    for n in ["a.wav", "b.wav", "c.wav"] {
        let p = file(&d, n);
        l.sets().add_active(&p, None);
    }
    l.sets().move_track(2, 0);
    assert_eq!(
        rows(&l.sets().tracks_json())
            .iter()
            .map(|r| r.0.as_str())
            .collect::<Vec<_>>(),
        ["c.wav", "a.wav", "b.wav"]
    );
    l.sets().remove_track(1);
    let first = l.sets().play_track(0).expect("path");
    assert!(first.ends_with("c.wav"));
    assert!(l.sets().step(true).expect("next").ends_with("b.wav"));
    assert!(l.sets().step(true).is_none(), "no wrap by default");
    assert!(l.sets().step(false).expect("prev").ends_with("c.wav"));
}

#[test]
fn a_missing_track_is_greyed_and_refused() {
    let d = temp("missing");
    let (l, _) = lib(&d);
    l.sets().create("L");
    l.sets().add_active(&d.join("gone.wav"), None);
    assert_eq!(
        rows(&l.sets().tracks_json()),
        vec![("gone.wav".to_owned(), true)]
    );
    assert!(l.sets().play_track(0).is_none());
}

#[test]
fn urls_decode_and_drops_open_the_first_song_and_queue_the_rest() {
    assert_eq!(
        local_path("file:///tmp/a%20b.wav"),
        Some(PathBuf::from("/tmp/a b.wav"))
    );
    assert_eq!(local_path("/tmp/x.wav"), Some(PathBuf::from("/tmp/x.wav")));
    assert_eq!(local_path("http://x/y.wav"), None);
    assert_eq!(local_path("file://host/x.wav"), None);
    assert!(is_audio(Path::new("A.FLAC")) && !is_audio(Path::new("a.txt")));
    assert!(is_playlist(Path::new("x.m3u8")));

    let d = temp("drop");
    let (mut l, _) = lib(&d);
    let (a, b) = (file(&d, "a.wav"), file(&d, "b.wav"));
    let urls = format!(
        "file://{}\nfile://{}\nfile://{}/notes.txt",
        a.display(),
        b.display(),
        d.display()
    );
    let open = l.drop_urls(&urls).expect("a song to open");
    assert_eq!(open, a);
    assert_eq!(
        rows(&l.sets().tracks_json()),
        vec![("b.wav".to_owned(), false)]
    );
}

#[test]
fn a_dropped_playlist_file_is_imported() {
    let d = temp("m3u");
    let (mut l, _) = lib(&d);
    let a = file(&d, "a.wav");
    let m3u = d.join("set.m3u8");
    std::fs::write(&m3u, format!("#EXTM3U\n{}\n", a.display())).expect("write");
    assert!(l.drop_urls(&format!("file://{}", m3u.display())).is_none());
    assert!(
        l.sets()
            .lists_json()
            .contains("\"name\":\"set\",\"count\":1")
    );
}

/// The sidebar with recent files and a playlist (xcb only; generated temp files).
#[test]
fn sidebar_with_recent_files_and_a_playlist_matches_golden() {
    let d = temp("shot");
    let store = Store::new(d.join("sessions"));
    let names = ["Blue Train.flac", "Autumn Leaves.wav", "So What.mp3"];
    for n in names {
        let p = file(&d, n);
        store.touch_recent(&p, None).expect("touch");
    }
    store
        .touch_recent(&d.join("Moved away.wav"), None)
        .expect("touch");
    let lists = d.join("playlists");
    std::fs::create_dir_all(&lists).expect("mkdir");
    let m3u: String = names
        .iter()
        .map(|n| format!("{}\n", d.join(n).display()))
        .collect();
    std::fs::write(lists.join("Warm up.m3u8"), format!("#EXTM3U\n{m3u}")).expect("write");
    // Paths in the picture are the file names only (titles), so the temp dir name stays out.
    crate::snapshot::assert_snapshot_env(
        "sidebar_library",
        &["--size", "1280x720"],
        &[
            ("LENTO_SESSION_DIR", d.join("sessions").as_os_str()),
            ("LENTO_PLAYLIST_DIR", lists.as_os_str()),
        ],
    );
}
