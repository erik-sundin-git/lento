// SPDX-License-Identifier: GPL-3.0-or-later
//! Project automation. Run `cargo xtask <task>`.
//!
//! Tasks:
//! - `check`: everything CI runs (fmt, clippy, tests, licence and naming checks).
//!   `check --changed [--base <rev>] [--dry-run]` runs only what the diff touches.
//! - `names`: only the forbidden-name check.
//! - `golden-update`: regenerate `crates/render/tests/golden/references.txt` (PR needs the
//!   `golden-update` label).
//! - `bench-check`: release-mode performance budgets (live CPU, render speed).
//! - `man [out-dir]`: man pages from the CLI clap tree into `target/man/` (clap_mangen).
//! - `flatpak-sources`: regenerate `packaging/flatpak/cargo-sources.json` from `Cargo.lock`
//!   (needs flatpak-builder-tools).
//! - `dist`: release tarball, Corresponding Source tarball, SBOM and `SHA256SUMS` into `dist/`
//!   (needs patchelf, cargo-cyclonedx, jq). With `LENTO_QT_DIR`/`LENTO_QT_SRC` set (from
//!   `packaging/qt/fetch.sh`) also the `lento-gui-qt` tarball with a bundled Qt, its Qt source
//!   asset and SBOM (ADR 0012 amendment Q17); required in CI.
//! - `dist-qt`: only the `lento-gui-qt` tarball, Qt source asset and SBOM (scripts/qt-dist.sh).
//! - `release <version>`: validate CHANGELOG/metainfo, bump versions, commit; prints the tag
//!   command, never tags (ADR 0009).
//! - `fixtures`: encode the format fixture set into `target/fixtures/` (needs ffmpeg).

mod changed;
mod flatpak;
mod man;
mod progress;
mod qmlids;
mod qtdist;
mod release;

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_default();
    let result = match task.as_str() {
        "check" => {
            let rest: Vec<String> = std::env::args().skip(2).collect();
            match rest.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                [] => check(),
                // CI runs the two halves as parallel jobs.
                ["--part", "lint"] => check_parts(true, false),
                ["--part", "test"] => check_parts(false, true),
                // The Qt GUI alone (its own CI job, under Xvfb).
                ["--part", "qt"] => check_qt(true, true),
                _ => check_changed(&rest),
            }
        }
        "names" => names(),
        "fixtures" => fixtures(),
        "golden-update" => golden_update(),
        "bench-check" => bench_check(),
        "dist" => dist(),
        "dist-qt" => dist_qt(),
        "man" => man::run(std::env::args().nth(2)),
        "flatpak-sources" => flatpak::sources(),
        "aur-sums" => match std::env::args().nth(2) {
            Some(p) => release::aur_sums(&p),
            None => Err("usage: cargo xtask aur-sums <SHA256SUMS>".into()),
        },
        "release" => match std::env::args().nth(2) {
            Some(v) => release::release(&v),
            None => Err("usage: cargo xtask release <version>".into()),
        },
        _ => {
            eprintln!(
                "usage: cargo xtask <check|names|fixtures|golden-update|bench-check|man|flatpak-sources|dist|dist-qt|release|aur-sums>"
            );
            return ExitCode::from(2);
        }
    };
    if task == "check" {
        progress::finish(&result);
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in a subdirectory of the workspace")
        .to_path_buf()
}

/// Run a step quietly: on success print one line; on failure print only the relevant
/// part of its output (keeps agent contexts small). `XTASK_VERBOSE=1` streams everything.
fn run(args: &[&str]) -> Result<(), String> {
    run_env(args, &[])
}

fn run_env(args: &[&str], env: &[(&str, std::ffi::OsString)]) -> Result<(), String> {
    let label = args.join(" ");
    let start = Instant::now();
    progress::step_start(&progress::short_label(args));
    let mut cmd = Command::new(args[0]);
    cmd.args(&args[1..]).current_dir(root());
    cmd.envs(env.iter().map(|(k, v)| (k, v)));
    if args.get(1) == Some(&"nextest") {
        // One line per finished test, with its `(n/m)` counter, for the progress file.
        cmd.env("NEXTEST_STATUS_LEVEL", "pass");
    }
    if std::env::var_os("XTASK_VERBOSE").is_some() {
        eprintln!("$ {label}");
        let status = cmd
            .status()
            .map_err(|e| format!("failed to start {}: {e}", args[0]))?;
        progress::step_end();
        return if status.success() {
            Ok(())
        } else {
            Err(format!("`{label}` failed ({status})"))
        };
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to start {}: {e}", args[0]))?;
    let readers = [
        pump(child.stdout.take().expect("piped stdout")),
        pump(child.stderr.take().expect("piped stderr")),
    ];
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                progress::tick();
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            Err(e) => return Err(format!("waiting for {}: {e}", args[0])),
        }
    };
    let [out, err] = readers.map(|h| h.join().unwrap_or_default());
    progress::step_end();
    if status.success() {
        eprintln!("ok   {label} ({:.1}s)", start.elapsed().as_secs_f64());
        return Ok(());
    }
    eprintln!("FAIL {label} ({:.1}s)", start.elapsed().as_secs_f64());
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out),
        String::from_utf8_lossy(&err)
    );
    for line in failure_lines(&text) {
        eprintln!("  {line}");
    }
    Err(format!(
        "`{label}` failed ({status}); rerun with XTASK_VERBOSE=1 for full output"
    ))
}

/// Read a pipe to the end into memory, feeding each line to the progress file.
fn pump<R: std::io::Read + Send + 'static>(r: R) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let mut rd = std::io::BufReader::new(r);
        let mut line = Vec::new();
        loop {
            line.clear();
            match rd.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    progress::feed(&String::from_utf8_lossy(&line));
                    all.extend_from_slice(&line);
                }
            }
        }
        all
    })
}

/// The useful part of a failed step's output: error/warning blocks and test failures,
/// capped so a broken build cannot flood the terminal.
fn failure_lines(text: &str) -> Vec<&str> {
    const MAX: usize = 80;
    let keep = |l: &str| {
        let t = l.trim_start();
        t.starts_with("error")
            || t.starts_with("warning")
            || t.starts_with("-->")
            || t.starts_with("|")
            || t.starts_with("= ")
            || t.starts_with("Diff in")
            || t.starts_with("thread '")
            || t.contains("panicked")
            || t.contains("FAILED")
            // nextest: `FAIL [ 1.2s] crate::bin test`, timeouts, crashes, the summary.
            || t.starts_with("FAIL ")
            || t.starts_with("TIMEOUT")
            || t.starts_with("SIG")
            || t.starts_with("Summary")
            || t.starts_with("failures:")
            || t.starts_with("---- ")
            || t.starts_with("assertion")
            || t.starts_with("left:")
            || t.starts_with("right:")
            || t.starts_with("test result:")
            || (t.starts_with('+') || t.starts_with('-')) && !t.starts_with("---")
    };
    // After a `panicked at` line keep up to 3 lines of the message (until a blank line or `note:`).
    let lines: Vec<&str> = text.lines().collect();
    let mut picked: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        i += 1;
        if !keep(l) {
            continue;
        }
        picked.push(l);
        if l.contains("panicked at") {
            let mut n = 0;
            while n < 3 && i < lines.len() {
                let m = lines[i];
                if m.trim().is_empty() || m.trim_start().starts_with("note:") {
                    break;
                }
                if !keep(m) {
                    picked.push(m);
                }
                i += 1;
                n += 1;
            }
        }
    }
    if picked.is_empty() {
        // Unknown failure shape: show the tail.
        let all: Vec<&str> = text.lines().collect();
        return all[all.len().saturating_sub(40)..].to_vec();
    }
    picked.into_iter().take(MAX).collect()
}

fn check() -> Result<(), String> {
    check_parts(true, true)?;
    check_qt(true, true)
}

/// The Qt GUI (ADR 0012): `qmllint` over its QML, clippy and tests. Kept out of the
/// `--workspace` steps so the main CI jobs and Qt-free `--changed` runs never build Qt.
fn check_qt(lint: bool, test: bool) -> Result<(), String> {
    use changed::QT_PKG;
    // The release tarball bundles exactly the flake's Qt (ADR 0012 amendment Q17).
    if let Some(qmake) = std::env::var_os("QMAKE") {
        qtdist::check_version(&qmake.to_string_lossy(), &qtdist::pinned_version(&root())?)?;
    }
    if lint {
        run(&[
            "cargo",
            "clippy",
            "-p",
            QT_PKG,
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ])?;
        qmllint()?;
        qml_ids()?;
    }
    if test {
        if nextest_available() {
            run(&["cargo", "nextest", "run", "-p", QT_PKG, "--no-fail-fast"])?;
        } else {
            run(&["cargo", "test", "-p", QT_PKG])?;
        }
    }
    eprintln!("xtask check (qt): green");
    Ok(())
}

/// Every `Tr.t("id")` in the Qt GUI's QML exists in the en and sv `.ftl` files.
fn qml_ids() -> Result<(), String> {
    let root = root();
    let qml = root.join(changed::QT_DIR).join("qml");
    let mut files = Vec::new();
    collect_ext(&qml, "qml", &mut files);
    qmlids::check(&root.join("crates/control/i18n"), &files)
}

/// `qmllint` on every `.qml` file of the Qt GUI; any warning fails. The app's own QML module
/// (`org.lento.app`) is the one cxx-qt-build exports to `target/cxxqt/qml_modules`, so run this
/// after a build (or clippy) of `lento-gui-qt`.
fn qmllint() -> Result<(), String> {
    let root = root();
    let mut files = Vec::new();
    collect_ext(&root.join(changed::QT_DIR).join("qml"), "qml", &mut files);
    files.sort();
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let modules = target.join("cxxqt").join("qml_modules");
    if !modules.join("org/lento/app/qmldir").is_file() {
        return Err("qmllint: no built `org.lento.app` module; build lento-gui-qt first".into());
    }
    // All warning categories stay on (unknown imports and types must fail). Singleton files
    // (`pragma Singleton`) get a file-level false "not declared as singleton in qmldir" warning:
    // qmllint reads the source dir, not cxx-qt's generated qmldir, and an in-file directive
    // cannot silence a warning without a line. They are linted separately with only the
    // `import` category off; their types are still checked by the main run's users.
    let (singletons, rest): (Vec<PathBuf>, Vec<PathBuf>) = files.into_iter().partition(|f| {
        std::fs::read_to_string(f).is_ok_and(|t| t.lines().any(|l| l.trim() == "pragma Singleton"))
    });
    let lint = |extra: &[&str], files: &[PathBuf]| -> Result<(), String> {
        if files.is_empty() {
            return Ok(());
        }
        let mut args: Vec<String> = ["qmllint", "-E", "--max-warnings", "0"]
            .map(String::from)
            .into();
        args.extend(extra.iter().map(|a| (*a).to_owned()));
        args.push("-I".into());
        args.push(modules.to_string_lossy().into_owned());
        args.extend(files.iter().map(|f| f.to_string_lossy().into_owned()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        run(&args)
    };
    lint(&[], &rest)?;
    lint(&["--import", "disable"], &singletons)
}

/// Every file under `dir` with extension `ext`, recursively.
fn collect_ext(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_ext(&p, ext, out);
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
}

fn nextest_available() -> bool {
    Command::new("cargo")
        .args(["nextest", "--version"])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// `lint`: fmt, clippy, deny, desktop file, names. `test`: nextest (or `cargo test`) and doctests.
fn check_parts(lint: bool, test: bool) -> Result<(), String> {
    if lint {
        run(&["cargo", "fmt", "--all", "--check"])?;
        run(&[
            "cargo",
            "clippy",
            "--workspace",
            "--exclude",
            changed::QT_PKG,
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ])?;
        // The optional MP3 encoder (ADR 0007), separately: enabling it workspace-wide would
        // change the default build the CLI and GUI tests check.
        run(&[
            "cargo",
            "clippy",
            "-p",
            "lento-render",
            "--features",
            "mp3",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ])?;
    }
    if test {
        // GUI snapshots render in software Vulkan when the dev shell provides lavapipe.
        let env = lavapipe_env();
        // nextest (dev shell) runs every test in its own process, in parallel across binaries;
        // it skips doctests, so those run separately. Plain `cargo test` without nextest.
        if Command::new("cargo-nextest")
            .arg("--version")
            .output()
            .is_ok()
        {
            run_env(
                &[
                    "cargo",
                    "nextest",
                    "run",
                    "--workspace",
                    "--exclude",
                    changed::QT_PKG,
                    "--no-fail-fast",
                ],
                &env,
            )?;
            run(&[
                "cargo",
                "test",
                "--workspace",
                "--exclude",
                changed::QT_PKG,
                "--doc",
            ])?;
        } else {
            run_env(
                &["cargo", "test", "--workspace", "--exclude", changed::QT_PKG],
                &env,
            )?;
        }
        // Only the code the MP3 feature changes: the library's unit tests and the MP3 test file.
        run(&[
            "cargo",
            "test",
            "-p",
            "lento-render",
            "--features",
            "mp3",
            "--lib",
            "--test",
            "mp3",
        ])?;
    }
    if lint {
        // cargo-deny --offline needs every target's crates in the local cache.
        run(&["cargo", "fetch", "--quiet"])?;
        run(&[
            "cargo",
            "deny",
            "--offline",
            "check",
            "licenses",
            "bans",
            "sources",
        ])?;
        // Skipped when desktop-file-utils is not in the shell.
        if Command::new("desktop-file-validate")
            .arg("--help")
            .output()
            .is_ok()
        {
            run(&[
                "desktop-file-validate",
                "packaging/linux/io.github.erik_sundin_git.Lento.desktop",
            ])?;
        }
        // Skipped when appstream is not in the shell.
        if Command::new("appstreamcli")
            .arg("--version")
            .output()
            .is_ok()
        {
            run(&[
                "appstreamcli",
                "validate",
                "--no-net",
                "packaging/linux/io.github.erik_sundin_git.Lento.metainfo.xml",
            ])?;
        }
        names()?;
    }
    eprintln!("xtask check: all green");
    Ok(())
}

/// Env for steps that render GUI snapshots: software Vulkan when the shell has lavapipe.
fn lavapipe_env() -> Vec<(&'static str, std::ffi::OsString)> {
    let mut env = Vec::new();
    if let Some(icd) = std::env::var_os("LAVAPIPE_ICD") {
        env.push(("VK_DRIVER_FILES", icd));
    }
    env
}

fn capture(args: &[&str]) -> Result<String, String> {
    let out = Command::new(args[0])
        .args(&args[1..])
        .current_dir(root())
        .output()
        .map_err(|e| format!("failed to start {}: {e}", args[0]))?;
    if !out.status.success() {
        return Err(format!(
            "`{}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `check --changed [--base <rev>] [--dry-run]`: fmt, clippy, tests for the packages the
/// diff touches plus their reverse dependents; docs-only diffs run fmt and names; a root
/// file change falls back to the full check.
fn check_changed(args: &[String]) -> Result<(), String> {
    let (mut base, mut dry, mut changed_flag) = (None, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--changed" => changed_flag = true,
            "--dry-run" => dry = true,
            "--base" => base = Some(it.next().ok_or("--base needs a revision")?.clone()),
            other => return Err(format!("unknown check argument `{other}`")),
        }
    }
    if !changed_flag {
        return Err("usage: cargo xtask check [--changed [--base <rev>] [--dry-run]]".into());
    }
    let base = match base {
        Some(b) => b,
        None => capture(&["git", "merge-base", "HEAD", "main"])?
            .trim()
            .to_string(),
    };
    let mut files: Vec<String> = capture(&["git", "diff", "--name-only", &base])?
        .lines()
        .map(String::from)
        .collect();
    files.extend(changed::porcelain_paths(&capture(&[
        "git",
        "status",
        "--porcelain",
        "--untracked-files=all",
    ])?));
    files.sort();
    files.dedup();
    let meta = capture(&["cargo", "metadata", "--format-version", "1", "--no-deps"])?;
    let meta = changed::parse_json(&meta)?;
    let pkgs = changed::packages_from_metadata(&meta, &root().to_string_lossy());
    let plan = changed::plan(&files, &pkgs);
    eprintln!("{}", changed::describe(&plan));
    match plan {
        changed::Plan::Full => {
            let qt = changed::touches_qt(&files);
            if !qt {
                eprintln!("check --changed: Qt GUI untouched, skipping it");
            }
            if dry {
                return Ok(());
            }
            check_parts(true, true)?;
            if qt {
                check_qt(true, true)?;
            }
            Ok(())
        }
        changed::Plan::Light => {
            if dry {
                return Ok(());
            }
            run(&["cargo", "fmt", "--all", "--check"])?;
            names()?;
            eprintln!("xtask check --changed: all green");
            Ok(())
        }
        changed::Plan::Packages { direct, dependents } => {
            let mut sel: Vec<&str> = Vec::new();
            for p in direct.iter().chain(&dependents) {
                sel.push("-p");
                sel.push(p);
            }
            let nextest = nextest_available();
            let mut clippy = vec!["cargo", "clippy"];
            clippy.extend(&sel);
            clippy.extend(["--all-targets", "--", "-D", "warnings"]);
            let mut test = if nextest {
                vec!["cargo", "nextest", "run"]
            } else {
                vec!["cargo", "test"]
            };
            test.extend(&sel);
            if nextest {
                test.push("--no-fail-fast");
            }
            if dry {
                for step in [&clippy, &test] {
                    eprintln!("plan {}", step.join(" "));
                }
                return Ok(());
            }
            run(&["cargo", "fmt", "--all", "--check"])?;
            run(&clippy)?;
            run_env(&test, &lavapipe_env())?;
            if direct.iter().any(|p| p == changed::QT_PKG) {
                qmllint()?;
            }
            names()?;
            eprintln!("xtask check --changed: all green");
            Ok(())
        }
    }
}

/// Rewrite the golden render references from the current build.
fn golden_update() -> Result<(), String> {
    // Single-threaded here; the child inherits it.
    unsafe { std::env::set_var("LENTO_GOLDEN_UPDATE", "1") };
    run(&[
        "cargo",
        "test",
        "-q",
        "-p",
        "lento-render",
        "--test",
        "golden",
        "renders_match_references",
    ])?;
    eprintln!(
        "golden-update: references rewritten; review the diff and label the PR `golden-update`"
    );
    Ok(())
}

/// Timing budgets: ignored tests, run in release, output shown (the figures matter).
fn bench_check() -> Result<(), String> {
    let mut ok = true;
    for (pkg, test) in [
        ("lento-render", "budget"),
        ("lento-analysis", "pyramid"),
        ("lento-analysis", "analysis"),
    ] {
        let status = Command::new("cargo")
            .args([
                "test",
                "--release",
                "-q",
                "-p",
                pkg,
                "--test",
                test,
                "--",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .current_dir(root())
            .status()
            .map_err(|e| format!("failed to start cargo: {e}"))?;
        ok &= status.success();
    }
    if ok {
        Ok(())
    } else {
        Err("bench-check: a budget was missed".into())
    }
}

/// The release version (workspace `package.version`).
fn version() -> Result<String, String> {
    let toml = std::fs::read_to_string(root().join("Cargo.toml")).map_err(|e| e.to_string())?;
    toml.lines()
        .find_map(|l| l.strip_prefix("version = \""))
        .and_then(|l| l.strip_suffix('"'))
        .map(str::to_owned)
        .ok_or_else(|| "no version in Cargo.toml".to_string())
}

/// Run a command to completion and fail with its stderr tail.
fn sh(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| format!("{cmd:?}: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let tail: Vec<&str> = err.lines().rev().take(15).collect();
    Err(format!(
        "{cmd:?} failed:\n{}",
        tail.into_iter().rev().collect::<Vec<_>>().join("\n")
    ))
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to.parent().expect("has parent")).map_err(|e| e.to_string())?;
    std::fs::copy(from, to)
        .map(drop)
        .map_err(|e| format!("{}: {e}", from.display()))
}

/// Reproducible gzip tarball of `dir/<name>` written to `out`.
fn tar_gz(dir: &Path, name: &str, out: &Path) -> Result<(), String> {
    sh(Command::new("tar")
        .args([
            "--sort=name",
            "--owner=0",
            "--group=0",
            "--numeric-owner",
            "--mtime=@0",
        ])
        .arg("-czf")
        .arg(out)
        .arg("-C")
        .arg(dir)
        .arg(name))
}

/// Native GPL/BSD libraries that end up in the binary tarball: (nixpkgs attribute, licence).
const NATIVE_DEPS: &[(&str, &str)] = &[
    ("rubberband", "GPL-2.0-or-later"),
    ("fftw", "GPL-2.0-or-later"),
    ("libsamplerate", "BSD-2-Clause"),
];

/// Set by the release workflow (no Nix): the Rubber Band source tarball it built the static
/// library from, with the built-in FFT and resampler, so fftw and libsamplerate are not linked.
const RUBBERBAND_SRC_ENV: &str = "LENTO_RUBBERBAND_SRC";

/// [`native_sources`] for a Rubber Band built from `src` (`rubberband-<version>.tar.*`).
fn rubberband_source(src: &Path, dest: &Path) -> Result<String, String> {
    let file = src
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{RUBBERBAND_SRC_ENV}: odd path {}", src.display()))?;
    let version = file
        .strip_prefix("rubberband-")
        .and_then(|r| r.split(".tar").next())
        .ok_or_else(|| {
            format!("{RUBBERBAND_SRC_ENV}: expected rubberband-<version>.tar.*, got {file}")
        })?;
    copy(src, &dest.join(file))?;
    let sum = Command::new("sha256sum")
        .arg(dest.join(file))
        .output()
        .map_err(|e| e.to_string())?;
    let sum = String::from_utf8_lossy(&sum.stdout);
    let sha = sum.split_whitespace().next().unwrap_or("?");
    Ok(format!(
        "\nBundled or linked native libraries (sources in third_party/ of the source tarball)\n  \
         rubberband {version}  GPL-2.0-or-later (built-in FFT and resampler)\n    {file}  sha256 {sha}\n"
    ))
}

/// Copy the exact source tarballs (from the flake's pinned nixpkgs, through the nix store, no
/// upstream downloads by us) into `dest` and return a licence table for `THIRD-PARTY.txt`.
fn native_sources(root: &Path, dest: &Path) -> Result<String, String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    if let Some(src) = std::env::var_os(RUBBERBAND_SRC_ENV) {
        return rubberband_source(Path::new(&src), dest);
    }
    let nix = |args: &[&str]| -> Result<String, String> {
        let out = Command::new("nix")
            .args(args)
            .arg("--inputs-from")
            .arg(root)
            .current_dir(root)
            .output()
            .map_err(|e| format!("nix: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "nix {args:?} failed (needs nix with flakes and the repo's flake.lock): {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let mut table = String::from(
        "\nBundled or linked native libraries (sources in third_party/ of the source tarball)\n",
    );
    for (attr, licence) in NATIVE_DEPS {
        let version = nix(&["eval", "--raw", &format!("nixpkgs#{attr}.version")])?;
        let store = nix(&[
            "build",
            "--no-link",
            "--print-out-paths",
            &format!("nixpkgs#{attr}.src"),
        ])?;
        let from = Path::new(store.lines().next().unwrap_or(""));
        let file = if from.is_dir() {
            // Unpacked source trees (git fetches) are re-packed deterministically.
            let file = format!("{attr}-{version}-src.tar.gz");
            sh(Command::new("tar")
                .args(["--sort=name", "--owner=0", "--group=0", "--numeric-owner"])
                .args(["--mtime=@0", "-czf"])
                .arg(dest.join(&file))
                .arg("-C")
                .arg(from)
                .arg("."))?;
            file
        } else {
            let file = from
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.split_once('-').map(|(_, rest)| rest.to_owned()))
                .ok_or("odd store path")?;
            copy(from, &dest.join(&file))?;
            file
        };
        let sum = Command::new("sha256sum")
            .arg(dest.join(&file))
            .output()
            .map_err(|e| e.to_string())?;
        let sum = String::from_utf8_lossy(&sum.stdout);
        let sha = sum.split_whitespace().next().unwrap_or("?");
        table.push_str(&format!(
            "  {attr} {version}  {licence}\n    {file}  sha256 {sha}\n"
        ));
    }
    Ok(table)
}

/// `cargo xtask dist`: the CLI/GUI tarball (Nix-built, interpreter reset to the system loader;
/// ADR 0006 item 7) and the Corresponding Source tarball with `cargo vendor` output.
fn dist() -> Result<(), String> {
    let v = version()?;
    let root = root();
    let out = root.join("dist");
    let stage = out.join("stage");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;

    // Binaries: Rubber Band linked statically so no Nix store path stays referenced. Audio:
    // ALSA plus cpal's pure-Rust PulseAudio client, no `pipewire` feature, so libpipewire is not
    // NEEDED (ADR 0009 "Portable build"; the flake package keeps PipeWire).
    sh(Command::new("cargo")
        .args([
            "build",
            "--release",
            "--locked",
            "-p",
            "lento-cli",
            "-p",
            "lento-gui",
            "-p",
            "lento-dsp",
            "--no-default-features",
        ])
        .args([
            "--features",
            "lento-dsp/static,lento-cli/pulseaudio,lento-gui/pulseaudio",
        ])
        .current_dir(&root))?;
    let (arch, loader) = match std::env::consts::ARCH {
        "x86_64" => ("x86_64", "/lib64/ld-linux-x86-64.so.2"),
        "aarch64" => ("aarch64", "/lib/ld-linux-aarch64.so.1"),
        other => return Err(format!("dist: unsupported architecture {other}")),
    };
    let third = stage.join("third_party");
    let table = native_sources(&root, &third)?;
    let name = format!("lento-{v}-linux-{arch}");
    let bin = stage.join(&name);
    for exe in ["lento", "lento-gui"] {
        let dst = bin.join(exe);
        copy(&root.join("target/release").join(exe), &dst)?;
        sh(Command::new("strip").arg("--strip-all").arg(&dst))?;
        // Rubber Band's private deps (FFT, resampler) stay dynamic in its static .pc file:
        // bundle them next to the binary. Everything else comes from the system.
        let ldd = Command::new("ldd")
            .arg(&dst)
            .output()
            .map_err(|e| e.to_string())?;
        for line in String::from_utf8_lossy(&ldd.stdout).lines() {
            let mut it = line.split_whitespace();
            let (Some(lib), Some("=>"), Some(path)) = (it.next(), it.next(), it.next()) else {
                continue;
            };
            let target = bin.join("lib").join(lib);
            if (lib.starts_with("libfftw3") || lib.starts_with("libsamplerate")) && !target.exists()
            {
                copy(Path::new(path), &target)?;
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
                sh(Command::new("patchelf")
                    .args(["--set-rpath", "$ORIGIN"])
                    .arg(&target))?;
            }
        }
        sh(Command::new("patchelf")
            .args(["--set-interpreter", loader, "--set-rpath", "$ORIGIN/lib"])
            .arg(&dst))?;
        // Nothing may still point into the Nix store: read the ELF itself (patchelf), not
        // `ldd`, which resolves through this machine (the dev shell's LD_LIBRARY_PATH, and on
        // NixOS libc always comes from the store).
        let print = |flag: &str| -> Result<String, String> {
            let o = Command::new("patchelf")
                .arg(flag)
                .arg(&dst)
                .output()
                .map_err(|e| e.to_string())?;
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        };
        let bundled: Vec<String> = std::fs::read_dir(bin.join("lib"))
            .map(|d| {
                d.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        release::check_portable(
            exe,
            print("--print-interpreter")?.trim(),
            print("--print-rpath")?.trim(),
            &print("--print-needed")?,
            &bundled,
        )?;
    }
    for f in ["LICENSE", "README.md", "CHANGELOG.md"] {
        copy(&root.join(f), &bin.join(f))?;
    }
    let lic = root.join("packaging/licenses");
    let notice =
        std::fs::read_to_string(lic.join("THIRD-PARTY.txt")).map_err(|e| e.to_string())? + &table;
    std::fs::write(bin.join("THIRD-PARTY.txt"), &notice).map_err(|e| e.to_string())?;
    for f in std::fs::read_dir(lic.join("fonts"))
        .map_err(|e| e.to_string())?
        .flatten()
    {
        copy(&f.path(), &bin.join("fonts").join(f.file_name()))?;
    }
    man::generate(&bin.join("man/man1"))?;
    let bin_tar = out.join(format!("{name}.tar.gz"));
    tar_gz(&stage, &name, &bin_tar)?;
    let mut assets = vec![bin_tar.clone()];
    let with_qt = std::env::var_os(qtdist::QT_DIR_ENV).is_some();
    if with_qt {
        assets.extend(qtdist::build(
            &root,
            &out,
            &stage,
            &v,
            arch,
            notice_head(&notice),
            &table,
        )?);
    } else if std::env::var_os("CI").is_some() {
        return Err(format!(
            "dist: {} is not set; the release needs the Qt tarball (packaging/qt/fetch.sh)",
            qtdist::QT_DIR_ENV
        ));
    } else {
        eprintln!(
            "dist: {} not set, no lento-gui-qt tarball (scripts/qt-dist.sh builds it)",
            qtdist::QT_DIR_ENV
        );
    }

    // Corresponding Source: tracked files at HEAD plus every vendored crate.
    let src_name = format!("lento-{v}-src");
    let src = stage.join(&src_name);
    std::fs::create_dir_all(&src).map_err(|e| e.to_string())?;
    let archive = stage.join("tree.tar");
    sh(Command::new("git")
        .args(["archive", "HEAD", "-o"])
        .arg(&archive)
        .current_dir(&root))?;
    sh(Command::new("tar")
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(&src))?;
    for f in std::fs::read_dir(&third)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        copy(&f.path(), &src.join("third_party").join(f.file_name()))?;
    }
    std::fs::write(src.join("packaging/licenses/THIRD-PARTY.txt"), &notice)
        .map_err(|e| e.to_string())?;
    let cfg = Command::new("cargo")
        .args(["vendor", "--locked", "--versioned-dirs", "vendor"])
        .current_dir(&src) // a relative `directory = "vendor"`, so the tarball builds offline
        .output()
        .map_err(|e| e.to_string())?;
    if !cfg.status.success() {
        return Err("cargo vendor failed".into());
    }
    std::fs::create_dir_all(src.join(".cargo")).map_err(|e| e.to_string())?;
    let printed = String::from_utf8_lossy(&cfg.stdout);
    if !printed.contains("directory = \"vendor\"") {
        return Err(format!(
            "cargo vendor printed an unexpected config:\n{printed}"
        ));
    }
    // Keep the tracked config (the `xtask` alias) and add the vendor source after it.
    let cfg_path = src.join(".cargo/config.toml");
    let tracked = std::fs::read_to_string(&cfg_path).unwrap_or_default();
    std::fs::write(&cfg_path, format!("{tracked}\n{printed}")).map_err(|e| e.to_string())?;
    let src_tar = out.join(format!("{src_name}.tar.gz"));
    tar_gz(&stage, &src_name, &src_tar)?;
    let _ = std::fs::remove_dir_all(&stage);
    release::write_sbom(&out, &v, true, with_qt)?;
    release::write_sha256sums(&out)?;
    assets.push(src_tar);
    for t in &assets {
        let size = std::fs::metadata(t).map(|m| m.len()).unwrap_or(0);
        eprintln!("dist: {} ({} KiB)", t.display(), size / 1024);
    }
    Ok(())
}

/// The part of `THIRD-PARTY.txt` that applies to every binary (before the egui fonts section).
fn notice_head(notice: &str) -> &str {
    notice.split("\nFonts\n-----").next().unwrap_or(notice)
}

/// `cargo xtask dist-qt`: only the `lento-gui-qt` tarball, its Qt source asset and SBOM, plus
/// `SHA256SUMS` over `dist/` (the local container build in scripts/qt-dist.sh).
fn dist_qt() -> Result<(), String> {
    let v = version()?;
    let root = root();
    let out = root.join("dist");
    let stage = out.join("stage-qt");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| e.to_string())?;
    let arch = match std::env::consts::ARCH {
        "x86_64" | "aarch64" => std::env::consts::ARCH,
        other => return Err(format!("dist-qt: unsupported architecture {other}")),
    };
    let table = native_sources(&root, &stage.join("third_party"))?;
    let lic = root.join("packaging/licenses");
    let notice = std::fs::read_to_string(lic.join("THIRD-PARTY.txt")).map_err(|e| e.to_string())?;
    let assets = qtdist::build(&root, &out, &stage, &v, arch, notice_head(&notice), &table)?;
    let _ = std::fs::remove_dir_all(&stage);
    release::write_sbom(&out, &v, false, true)?;
    release::write_sha256sums(&out)?;
    for t in &assets {
        let size = std::fs::metadata(t).map(|m| m.len()).unwrap_or(0);
        eprintln!("dist-qt: {} ({} KiB)", t.display(), size / 1024);
    }
    Ok(())
}

/// Generate every format fixture (see `lento_testkit::fixtures`).
fn fixtures() -> Result<(), String> {
    use lento_testkit::fixtures;
    let dir = fixtures::fixtures_dir();
    eprintln!("fixtures: generating into {}", dir.display());
    let paths = fixtures::generate_all(&dir).map_err(|e| format!("fixtures: {e}"))?;
    for p in &paths {
        eprintln!("  {}", p.display());
    }
    eprintln!("fixtures: {} files ready", paths.len());
    Ok(())
}

/// Places where the original product's names may legitimately appear.
const NAME_ALLOWED: &[&str] = &[
    "docs/legal",
    "docs/research",
    "target",
    ".git",
    ".claude",
    ".direnv",
];

/// The forbidden names (CLAUDE.md rule 2) live in this file, so the names appear nowhere else.
const FORBIDDEN_FILE: &str = "docs/legal/forbidden-names.txt";

/// Parsed `docs/legal/forbidden-names.txt`: substrings (lowercase) and whole words.
#[derive(Debug, Default, PartialEq)]
struct Forbidden {
    substrings: Vec<String>,
    words: Vec<String>,
}

fn parse_forbidden(text: &str) -> Forbidden {
    let mut f = Forbidden::default();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match line.strip_prefix("word:") {
            Some(w) => f.words.push(w.trim().to_owned()),
            None => f.substrings.push(line.to_lowercase()),
        }
    }
    f
}

fn names() -> Result<(), String> {
    let root = root();
    let text = std::fs::read_to_string(root.join(FORBIDDEN_FILE))
        .map_err(|e| format!("{FORBIDDEN_FILE}: {e}"))?;
    let forbidden = parse_forbidden(&text);
    if forbidden.substrings.is_empty() {
        return Err(format!("{FORBIDDEN_FILE} lists no names"));
    }
    let mut hits = Vec::new();
    walk(&root, &root, &forbidden, &mut hits);
    if hits.is_empty() {
        eprintln!("names: ok");
        Ok(())
    } else {
        for h in &hits {
            eprintln!("  {h}");
        }
        Err(format!(
            "{} forbidden-name hit(s); see CLAUDE.md rule 2",
            hits.len()
        ))
    }
}

fn walk(root: &Path, dir: &Path, forbidden: &Forbidden, hits: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if NAME_ALLOWED
            .iter()
            .any(|a| rel == *a || rel.starts_with(&format!("{a}/")))
        {
            continue;
        }
        if path.is_dir() {
            // Build output anywhere in the tree (e.g. spikes/*/target) is never checked.
            if entry.file_name() == "target" {
                continue;
            }
            walk(root, &path, forbidden, hits);
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            let bad_word = forbidden
                .substrings
                .iter()
                .any(|f| lower.contains(f.as_str()));
            // A listed word standing alone, or that word (lowercased) or "clone" inside a package name.
            let bad_abbrev = line
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|w| forbidden.words.iter().any(|f| f == w));
            let bad_pkg = lower.trim_start().starts_with("name =")
                && (lower.contains("clone")
                    || forbidden
                        .words
                        .iter()
                        .any(|w| lower.contains(&w.to_lowercase())));
            if bad_word || bad_abbrev || bad_pkg {
                hits.push(format!("{rel}:{}: {}", n + 1, line.trim()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::failure_lines;

    #[test]
    fn forbidden_names_file_parses_substrings_and_words() {
        let f = super::parse_forbidden("# c\n\nFoo Bar\nword: XY\n");
        assert_eq!(f.substrings, vec!["foo bar".to_string()]);
        assert_eq!(f.words, vec!["XY".to_string()]);
        let real = std::fs::read_to_string(super::root().join(super::FORBIDDEN_FILE)).unwrap();
        let real = super::parse_forbidden(&real);
        assert!(!real.substrings.is_empty() && !real.words.is_empty());
    }

    #[test]
    fn panic_message_is_kept() {
        let text = "noise\nthread 'a::b' panicked at src/x.rs:3:5:\nassertion failed: x == 1\nextra detail\n\nnote: run with RUST_BACKTRACE=1\nmore noise\n";
        let got = failure_lines(text);
        assert!(got.contains(&"extra detail"), "{got:?}");
        assert!(!got.contains(&"more noise"));
        assert!(!got.iter().any(|l| l.starts_with("note:")));
    }

    #[test]
    fn metainfo_lists_every_changelog_release() {
        let changelog = std::fs::read_to_string(super::root().join("CHANGELOG.md")).unwrap();
        let metainfo = std::fs::read_to_string(
            super::root().join("packaging/linux/io.github.erik_sundin_git.Lento.metainfo.xml"),
        )
        .unwrap();
        let versions: Vec<&str> = changelog
            .lines()
            .filter_map(|l| l.strip_prefix("## "))
            .filter_map(|l| l.split_whitespace().next())
            .filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()))
            .collect();
        assert!(!versions.is_empty());
        for v in versions {
            assert!(
                metainfo.contains(&format!("<release version=\"{v}\"")),
                "metainfo.xml has no <release> for CHANGELOG.md {v}"
            );
        }
    }
}
