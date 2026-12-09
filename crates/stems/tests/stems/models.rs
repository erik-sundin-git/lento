// SPDX-License-Identifier: GPL-3.0-or-later
//! SPEC-DSP-041 AC8: model manifest, verified store, download (local HTTP server, no internet).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lento_stems::{ModelInfo, ModelStore, StemError};
use sha2::{Digest, Sha256};

fn sha_hex(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn payload(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 % 251) as u8).collect()
}

/// A manifest entry for `data` (hash string leaked: tests only).
fn info_for(data: &[u8], hash: &str) -> ModelInfo {
    ModelInfo {
        id: "tiny",
        stem_names: &["a", "b"],
        url: "",
        size: data.len() as u64,
        sha256: Box::leak(hash.to_owned().into_boxed_str()),
        licence: "test",
    }
}

/// Serves `body` to every connection, `chunk` bytes at a time with `delay` between chunks.
fn serve(body: Vec<u8>, chunk: usize, delay: Duration, status: u16) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut s) = conn else { continue };
            let body = body.clone();
            std::thread::spawn(move || {
                let mut req = [0u8; 2048];
                let _ = s.read(&mut req);
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                if s.write_all(head.as_bytes()).is_err() {
                    return;
                }
                for c in body.chunks(chunk) {
                    if s.write_all(c).is_err() {
                        return;
                    }
                    std::thread::sleep(delay);
                }
            });
        }
    });
    format!("http://{addr}/m.onnx")
}

fn parts(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|r| {
            r.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".part"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn manifest_lists_both_models_with_default_htdemucs() {
    assert_eq!(lento_stems::DEFAULT_MODEL_ID, "htdemucs");
    assert_eq!(lento_stems::default_model().id, "htdemucs");
    let ft = lento_stems::model("htdemucs_ft").unwrap();
    assert_eq!(ft.stem_names().len(), 4);
    assert!(lento_stems::model("nope").is_none());
    for m in lento_stems::MODELS {
        assert!(m.url.starts_with("https://"));
        assert_eq!(m.stem_set().names, m.stem_names());
    }
}

#[test]
fn good_file_downloads_verifies_and_renames_atomically() {
    let data = payload(300_000);
    let url = serve(data.clone(), 8192, Duration::ZERO, 200);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::at(dir.path().join("models"));
    let info = info_for(&data, &sha_hex(&data));
    assert!(store.verified_path(&info).is_none());
    let calls = Mutex::new(Vec::new());
    let path = store
        .download_from(
            &info,
            &url,
            &|p| calls.lock().unwrap().push(p),
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), data);
    assert!(parts(store.dir()).is_empty());
    let calls = calls.into_inner().unwrap();
    assert_eq!(calls.last(), Some(&1.0));
    assert!(calls.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(store.verified_path(&info), Some(path));
}

#[test]
fn wrong_hash_deletes_temp_and_gives_checksum_error() {
    let data = payload(50_000);
    let url = serve(data.clone(), 8192, Duration::ZERO, 200);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::at(dir.path());
    let info = info_for(&data, &sha_hex(b"something else"));
    let err = store
        .download_from(&info, &url, &|_| {}, &AtomicBool::new(false))
        .unwrap_err();
    assert!(matches!(err, StemError::Checksum { .. }), "{err}");
    assert!(parts(dir.path()).is_empty());
    assert!(!store.path(&info).exists());
}

#[test]
fn cancel_midway_returns_within_a_second_and_removes_temp() {
    let data = payload(2_000_000);
    // 64 KiB chunks every 50 ms: about 1.6 s for the whole file.
    let url = serve(data.clone(), 64 * 1024, Duration::from_millis(50), 200);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::at(dir.path());
    let info = info_for(&data, &sha_hex(&data));
    let cancel = AtomicBool::new(false);
    let cancelled_at = Mutex::new(None::<Instant>);
    let err = store
        .download_from(
            &info,
            &url,
            &|p| {
                if p > 0.0 && !cancel.swap(true, Ordering::SeqCst) {
                    *cancelled_at.lock().unwrap() = Some(Instant::now());
                }
            },
            &cancel,
        )
        .unwrap_err();
    assert!(matches!(err, StemError::Cancelled), "{err}");
    let waited = cancelled_at.lock().unwrap().unwrap().elapsed();
    assert!(waited < Duration::from_secs(1), "{waited:?}");
    assert!(parts(dir.path()).is_empty());
    assert!(!store.path(&info).exists());
}

#[test]
fn connection_refused_and_http_error_are_errors_not_panics() {
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::at(dir.path());
    let data = payload(100);
    let info = info_for(&data, &sha_hex(&data));
    // A port that was just free and is now closed.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let err = store
        .download_from(
            &info,
            &format!("http://127.0.0.1:{port}/m"),
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap_err();
    assert!(matches!(err, StemError::Download(_)), "{err}");
    let url = serve(b"nope".to_vec(), 4, Duration::ZERO, 404);
    let err = store
        .download_from(&info, &url, &|_| {}, &AtomicBool::new(false))
        .unwrap_err();
    assert!(matches!(err, StemError::Download(_)), "{err}");
    assert!(parts(dir.path()).is_empty());
}

#[test]
fn unknown_model_id_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::at(dir.path());
    assert!(store.path_if_present("nope").is_none());
    let err = store
        .download("nope", &|_| {}, &AtomicBool::new(false))
        .unwrap_err();
    assert!(matches!(err, StemError::UnknownModel(_)), "{err}");
}

#[test]
fn sidecar_caches_the_verified_hash_by_size_and_mtime() {
    let data = payload(10_000);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::at(dir.path());
    let info = info_for(&data, &sha_hex(&data));
    let file: PathBuf = store.path(&info);
    std::fs::write(&file, &data).unwrap();
    assert_eq!(store.verified_path(&info), Some(file.clone()));
    assert!(dir.path().join("tiny.onnx.sha256ok").is_file());
    let set_mtime = |t| {
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(t)
            .unwrap();
    };
    // Same size, same mtime, different bytes: the sidecar is trusted, no re-hash.
    let mtime = std::fs::metadata(&file).unwrap().modified().unwrap();
    let mut bad = data.clone();
    bad[0] ^= 0xff;
    std::fs::write(&file, &bad).unwrap();
    set_mtime(mtime);
    assert_eq!(store.verified_path(&info), Some(file.clone()), "cache hit");
    // A new mtime invalidates it and the corrupt file is rejected.
    set_mtime(mtime + Duration::from_secs(5));
    assert!(store.verified_path(&info).is_none());
    // Wrong size is rejected without hashing.
    std::fs::write(&file, &data[..100]).unwrap();
    assert!(store.verified_path(&info).is_none());
}

#[test]
fn two_concurrent_downloads_of_one_model_both_succeed() {
    let data = payload(400_000);
    let url = serve(data.clone(), 16 * 1024, Duration::from_millis(2), 200);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::at(dir.path());
    let info = info_for(&data, &sha_hex(&data));
    std::thread::scope(|s| {
        let jobs: Vec<_> = (0..2)
            .map(|_| s.spawn(|| store.download_from(&info, &url, &|_| {}, &AtomicBool::new(false))))
            .collect();
        for j in jobs {
            j.join().unwrap().unwrap();
        }
    });
    assert_eq!(std::fs::read(store.path(&info)).unwrap(), data);
    assert!(parts(dir.path()).is_empty());
}
