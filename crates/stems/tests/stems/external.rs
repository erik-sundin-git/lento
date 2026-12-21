// SPDX-License-Identifier: GPL-3.0-or-later
//! External backends (SPEC-DSP-041 AC1, AC2, AC9) against fake shell-script tools.

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lento_stems::{ExternalSeparator, ExternalTool, StemError, StemSeparator};

fn install(dir: &Path, name: &str, body: &str) -> OsString {
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir.as_os_str().to_owned()
}

/// Fake demucs: copies the input to `<out>/m/song/<stem>.wav` for each stem name.
fn demucs_script(stems: &str, extra: &str) -> String {
    format!(
        r#"out=; while [ $# -gt 1 ]; do case "$1" in -o) out="$2"; shift;; esac; shift; done
in="$1"; mkdir -p "$out/m/song"
{extra}
for s in {stems}; do cp "$in" "$out/m/song/$s.wav"; done"#
    )
}

fn run(
    tool: ExternalTool,
    path: &OsString,
    secs: f32,
) -> (Result<lento_stems::Stems, StemError>, Vec<f32>) {
    let work = tempfile::tempdir().unwrap();
    let pcm = crate::song(work.path(), secs);
    let mut sep = ExternalSeparator::with_search_path(tool, "m", path).unwrap();
    let seen = Mutex::new(Vec::new());
    let r = sep.separate(
        &pcm,
        &|p| seen.lock().unwrap().push(p),
        &AtomicBool::new(false),
    );
    (r, seen.into_inner().unwrap())
}

#[test]
fn demucs_three_stems_come_back_sorted_and_match_input() {
    let d = tempfile::tempdir().unwrap();
    let path = install(d.path(), "demucs", &demucs_script("vocals drums bass", ""));
    let (r, seen) = run(ExternalTool::Demucs, &path, 1.0);
    let stems = r.unwrap();
    let names: Vec<String> = stems.names().iter().map(ToString::to_string).collect();
    assert_eq!(names, ["bass", "drums", "vocals"]);
    assert_eq!(stems.iter().next().unwrap().pcm.frames(), 44100);
    assert_eq!(*seen.last().unwrap(), 1.0);
}

#[test]
fn demucs_five_stems_are_not_assumed_to_be_four() {
    let d = tempfile::tempdir().unwrap();
    let path = install(
        d.path(),
        "demucs",
        &demucs_script("vocals drums bass guitar piano", ""),
    );
    let (r, _) = run(ExternalTool::Demucs, &path, 1.0);
    assert_eq!(r.unwrap().len(), 5);
}

#[test]
fn audio_separator_names_come_from_the_parenthesised_suffix() {
    let d = tempfile::tempdir().unwrap();
    let body = r#"out=; in="$1"; shift; while [ $# -gt 0 ]; do case "$1" in --output_dir) out="$2"; shift;; esac; shift; done
cp "$in" "$out/song_(Bass)_htdemucs.wav"; cp "$in" "$out/song_(Other Stuff)_htdemucs.wav""#;
    let path = install(d.path(), "audio-separator", body);
    let (r, _) = run(ExternalTool::AudioSeparator, &path, 1.0);
    let names: Vec<String> = r.unwrap().names().iter().map(ToString::to_string).collect();
    assert_eq!(names, ["bass", "other_stuff"]);
}

#[test]
fn progress_percentages_are_parsed_and_repeated_each_second() {
    let d = tempfile::tempdir().unwrap();
    let extra = r"printf ' 10%%|#\r 50%%|##\r' >&2; sleep 2.5";
    let path = install(d.path(), "demucs", &demucs_script("vocals", extra));
    let (r, seen) = run(ExternalTool::Demucs, &path, 1.0);
    r.unwrap();
    assert!(seen.contains(&(0.5 * 0.99)), "{seen:?}");
    let repeats = seen.iter().filter(|p| **p == 0.5 * 0.99).count();
    assert!(repeats >= 3, "silent tool must be re-reported: {seen:?}");
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
}

#[test]
fn nonzero_exit_reports_the_tools_last_message() {
    let d = tempfile::tempdir().unwrap();
    let path = install(d.path(), "demucs", "echo 'CUDA out of memory' >&2; exit 3");
    let (r, _) = run(ExternalTool::Demucs, &path, 1.0);
    let msg = r.unwrap_err().to_string();
    assert!(
        msg.contains("demucs failed") && msg.contains("out of memory"),
        "{msg}"
    );
}

#[test]
fn missing_tool_is_a_clear_error() {
    let d = tempfile::tempdir().unwrap();
    let e = ExternalSeparator::with_search_path(ExternalTool::Demucs, "m", d.path().as_os_str())
        .unwrap_err();
    assert!(e.to_string().contains("`demucs` was not found"), "{e}");
}

#[test]
fn output_with_a_different_length_is_rejected() {
    let d = tempfile::tempdir().unwrap();
    // Writes a shorter file than the input (0.5 s vs 1 s).
    let body = r#"out=; while [ $# -gt 1 ]; do case "$1" in -o) out="$2"; shift;; esac; shift; done
mkdir -p "$out/m/song"; head -c 100044 "$1" > "$out/m/song/vocals.wav""#;
    let path = install(d.path(), "demucs", body);
    let (r, _) = run(ExternalTool::Demucs, &path, 1.0);
    assert!(r.is_err());
}

#[test]
fn hanging_tool_is_killed_within_a_second_of_cancel_and_temp_dir_removed() {
    let d = tempfile::tempdir().unwrap();
    let path = install(d.path(), "demucs", "exec sleep 30");
    let work = tempfile::tempdir().unwrap();
    let pcm = crate::song(work.path(), 1.0);
    let mut sep = ExternalSeparator::with_search_path(ExternalTool::Demucs, "m", &path).unwrap();
    let cancel = AtomicBool::new(false);
    let at = Mutex::new(None);
    let r = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(400));
            *at.lock().unwrap() = Some(Instant::now());
            cancel.store(true, Ordering::Relaxed);
        });
        sep.separate(&pcm, &|_| {}, &cancel)
    });
    assert!(matches!(r, Err(StemError::Cancelled)));
    let waited = at.lock().unwrap().unwrap().elapsed();
    assert!(waited < Duration::from_secs(1), "{waited:?}");
    let prefix = format!("lento-stems-{}-", std::process::id());
    let left = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(&prefix)
        })
        .count();
    assert_eq!(left, 0);
}

/// Fake audio-separator for lead/backing: fails unless the profile's extra args are present,
/// then writes the given output names (Instrumental first on purpose).
fn lead_backing_script(names: &[&str]) -> String {
    let copies: String = names
        .iter()
        .map(|n| format!(r#"cp "$in" "$out/song_({n})_model.wav"; "#))
        .collect();
    format!(
        r#"in="$1"; out=; for a in "$@"; do if [ "$p" = --output_dir ]; then out="$a"; fi; p="$a"; done
case " $* " in *" --mdxc_overlap 2 "*) ;; *) echo "missing overlap" >&2; exit 3;; esac
case " $* " in *" -m mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt "*) ;; *) exit 4;; esac
{copies}"#
    )
}

fn run_lead_backing(names: &[&str]) -> Result<lento_stems::Stems, StemError> {
    let d = tempfile::tempdir().unwrap();
    let path = install(d.path(), "audio-separator", &lead_backing_script(names));
    let work = tempfile::tempdir().unwrap();
    let pcm = crate::song(work.path(), 1.0);
    let mut sep = ExternalSeparator::lead_backing_with_search_path(
        lento_stems::LEAD_BACKING_DEFAULT.model,
        &path,
    )
    .unwrap();
    sep.separate(&pcm, &|_| {}, &AtomicBool::new(false))
}

/// M7-04 AC1 + AC2: the default profile passes `--mdxc_overlap 2`; outputs are mapped by name.
#[test]
fn lead_backing_maps_vocals_and_instrumental_by_name() {
    let stems = run_lead_backing(&["Instrumental", "Vocals"]).unwrap();
    let names: Vec<String> = stems.names().iter().map(ToString::to_string).collect();
    assert_eq!(names, ["backing", "lead"]);
    // The other file order gives the same result.
    let again = run_lead_backing(&["Vocals", "Instrumental"]).unwrap();
    assert_eq!(again.names(), stems.names());
}

/// M7-04 AC2: an unknown output name, or a missing one, is an error.
#[test]
fn lead_backing_unknown_or_missing_stem_names_are_errors() {
    let e = run_lead_backing(&["Vocals", "Drums"])
        .unwrap_err()
        .to_string();
    assert!(e.contains("drums"), "{e}");
    let e = run_lead_backing(&["Vocals"]).unwrap_err().to_string();
    assert!(e.contains("backing"), "{e}");
}

/// M7-04 AC1: both profiles are known; any other model is refused.
#[test]
fn lead_backing_profiles_are_the_two_models_and_nothing_else() {
    let models: Vec<_> = lento_stems::LEAD_BACKING_PROFILES
        .iter()
        .map(|p| p.model)
        .collect();
    assert_eq!(
        models,
        [
            "mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt",
            "UVR_MDXNET_KARA_2.onnx"
        ]
    );
    let d = tempfile::tempdir().unwrap();
    let e = ExternalSeparator::lead_backing_with_search_path("other.ckpt", d.path().as_os_str())
        .unwrap_err();
    assert!(matches!(e, StemError::UnknownModel(_)), "{e}");
}

/// M7-04 AC3: progress and cancel are the shared external code path.
#[test]
fn lead_backing_reports_progress_and_cancels() {
    let d = tempfile::tempdir().unwrap();
    let body = r"printf ' 40%%|#\r' >&2; exec sleep 30";
    let path = install(d.path(), "audio-separator", body);
    let work = tempfile::tempdir().unwrap();
    let pcm = crate::song(work.path(), 1.0);
    let mut sep = ExternalSeparator::lead_backing_with_search_path(
        lento_stems::LEAD_BACKING_FAST.model,
        &path,
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    let seen = Mutex::new(Vec::new());
    let start = Instant::now();
    let r = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(500));
            cancel.store(true, Ordering::Relaxed);
        });
        sep.separate(&pcm, &|p| seen.lock().unwrap().push(p), &cancel)
    });
    assert!(matches!(r, Err(StemError::Cancelled)));
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .any(|p| (*p - 0.4 * 0.99).abs() < 1e-6)
    );
}
