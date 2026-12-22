// SPDX-License-Identifier: GPL-3.0-or-later
//! Snapshot tests: `lento-gui-qt --shot <png>` against goldens in `snapshots/`.
//!
//! Needs the RHI path (Xvfb + lavapipe), so the app tests skip unless
//! `LENTO_QT_TEST_PLATFORM=xcb` (CI sets it; also `QSG_RHI_BACKEND=vulkan` and
//! `VK_DRIVER_FILES=$LAVAPIPE_ICD`). Re-record with `LENTO_QT_UPDATE_SNAPSHOTS=1`.
//! A mismatch writes `<name>.actual.png` and `<name>.diff.png` to `target/qt-snapshots/`.

use std::path::{Path, PathBuf};

use crate::harness::{is_xcb, text};

/// Allowed share of differing pixels (0.01 %).
const TOLERANCE: f64 = 0.0001;

/// A decoded RGBA8 image.
#[derive(Debug)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub fn load_png(path: &Path) -> Rgba {
    let file = std::fs::File::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = dec.read_info().expect("png header");
    let mut buf = vec![0; reader.output_buffer_size().expect("png size")];
    let info = reader.next_frame(&mut buf).expect("png frame");
    buf.truncate(info.buffer_size());
    let data = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .chunks(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        other => panic!("unsupported PNG colour type {other:?}"),
    };
    Rgba {
        width: info.width,
        height: info.height,
        data,
    }
}

pub fn save_png(path: &Path, img: &Rgba) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    let file = std::fs::File::create(path).expect("create png");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&img.data))
        .expect("write png");
}

/// Result of comparing two images.
#[derive(Debug)]
pub struct Diff {
    pub differing: usize,
    pub total: usize,
    /// Red where pixels differ, faded actual elsewhere (same size as the inputs).
    pub image: Option<Rgba>,
}

/// Compare two images pixel by pixel; `None` when the sizes differ.
pub fn compare(actual: &Rgba, golden: &Rgba) -> Option<Diff> {
    if (actual.width, actual.height) != (golden.width, golden.height) {
        return None;
    }
    let mut image = vec![0u8; actual.data.len()];
    let mut differing = 0;
    for ((a, g), out) in actual
        .data
        .chunks(4)
        .zip(golden.data.chunks(4))
        .zip(image.chunks_mut(4))
    {
        if a == g {
            out.copy_from_slice(&[a[0] / 4 + 190, a[1] / 4 + 190, a[2] / 4 + 190, 255]);
        } else {
            differing += 1;
            out.copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    let total = actual.data.len() / 4;
    Some(Diff {
        differing,
        total,
        image: Some(Rgba {
            width: actual.width,
            height: actual.height,
            data: image,
        }),
    })
}

fn within_tolerance(d: &Diff, tolerance: f64) -> bool {
    (d.differing as f64) <= (d.total as f64) * tolerance
}

fn out_dir() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"),
        PathBuf::from,
    );
    target.join("qt-snapshots")
}

/// Run the app with `args` (a `--shot` to `<name>.png` is appended) and compare with the golden
/// `snapshots/<name>.png`. Skips with a message unless the platform is xcb.
pub fn assert_snapshot(name: &str, args: &[&str]) {
    assert_snapshot_env(name, args, &[]);
}

/// [`assert_snapshot`] with extra environment variables for the app.
pub fn assert_snapshot_env(name: &str, args: &[&str], env: &[(&str, &std::ffi::OsStr)]) {
    if !is_xcb() {
        eprintln!(
            "SKIPPED snapshot `{name}`: needs the RHI path; run under Xvfb with \
             LENTO_QT_TEST_PLATFORM=xcb QSG_RHI_BACKEND=vulkan VK_DRIVER_FILES=$LAVAPIPE_ICD"
        );
        return;
    }
    let dir = out_dir();
    std::fs::create_dir_all(&dir).expect("mkdir target/qt-snapshots");
    let actual_path = dir.join(format!("{name}.actual.png"));
    let _ = std::fs::remove_file(&actual_path);
    let shot = actual_path.to_str().expect("utf-8 path");
    let mut full: Vec<&str> = vec!["--shot", shot];
    full.extend_from_slice(args);
    let out = crate::harness::run_app_env(&full, env);
    assert_eq!(
        out.status.code(),
        Some(0),
        "--shot failed (4 = no grab, 5 = save failed):\n{}",
        text(&out)
    );

    let golden_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/gui-qt/snapshots")
        .join(format!("{name}.png"));
    let actual = load_png(&actual_path);
    if std::env::var_os("LENTO_QT_UPDATE_SNAPSHOTS").is_some_and(|v| v == "1") {
        std::fs::create_dir_all(golden_path.parent().expect("parent")).expect("mkdir");
        std::fs::copy(&actual_path, &golden_path).expect("update golden");
        eprintln!("updated golden {}", golden_path.display());
        return;
    }
    assert!(
        golden_path.exists(),
        "no golden {}; record it with LENTO_QT_UPDATE_SNAPSHOTS=1",
        golden_path.display()
    );
    let golden = load_png(&golden_path);
    let Some(diff) = compare(&actual, &golden) else {
        panic!(
            "snapshot `{name}`: size {}x{} but golden is {}x{}; actual at {}",
            actual.width,
            actual.height,
            golden.width,
            golden.height,
            actual_path.display()
        );
    };
    if !within_tolerance(&diff, TOLERANCE) {
        let diff_path = dir.join(format!("{name}.diff.png"));
        if let Some(img) = &diff.image {
            save_png(&diff_path, img);
        }
        // DEBUG (throwaway branch, never merged): dump the PNGs into the CI log.
        if name == "settings_dark" || name == "trainer_page" {
            for p in [&actual_path, &diff_path] {
                let out = std::process::Command::new("base64")
                    .arg("-w76")
                    .arg(p)
                    .output();
                if let Ok(o) = out {
                    let tag = p
                        .file_name()
                        .map(|f| f.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    for line in String::from_utf8_lossy(&o.stdout).lines() {
                        eprintln!("B64 {tag} {line}");
                    }
                }
            }
        }
        panic!(
            "snapshot `{name}`: {} of {} pixels differ (limit {:.2} %); actual {}, diff {}",
            diff.differing,
            diff.total,
            TOLERANCE * 100.0,
            actual_path.display(),
            diff_path.display()
        );
    }
}

#[test]
fn empty_window_matches_golden() {
    assert_snapshot("empty_window", &["--size", "1920x420"]);
}

#[test]
fn compare_counts_differing_pixels_and_respects_tolerance() {
    let blank = |v: u8| Rgba {
        width: 100,
        height: 100,
        data: vec![v; 40_000],
    };
    let same = compare(&blank(7), &blank(7)).expect("same size");
    assert_eq!(same.differing, 0);
    assert!(within_tolerance(&same, TOLERANCE));
    // 10_000 px: 0.01 % is 1 px.
    let mut one = blank(7);
    one.data[0] = 9;
    let d = compare(&one, &blank(7)).expect("same size");
    assert_eq!(d.differing, 1);
    assert!(within_tolerance(&d, TOLERANCE));
    one.data[4] = 9;
    assert!(!within_tolerance(
        &compare(&one, &blank(7)).expect("same size"),
        TOLERANCE
    ));
    let small = Rgba {
        width: 1,
        height: 1,
        data: vec![0; 4],
    };
    assert!(compare(&small, &blank(7)).is_none());
}
