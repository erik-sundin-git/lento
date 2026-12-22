// SPDX-License-Identifier: GPL-3.0-or-later
//! The `lento-gui-qt` release tarball with a bundled Qt (ADR 0012, amendment Q17).
//!
//! Built natively against the official aqtinstall Qt on the release image (ubuntu-22.04,
//! glibc 2.35), never against the Nix Qt: `LENTO_QT_DIR` is the aqt prefix
//! (`<dir>/<version>/gcc_64`), `LENTO_QT_SRC` the directory with the Qt source tarballs listed
//! in `packaging/qt/sources.sha256` (both printed by `packaging/qt/fetch.sh`). Layout:
//! `lento-gui-qt` (launcher), `bin/lento-gui-qt` + `bin/qt.conf`, `lib/` (only the Qt libraries
//! the binary and the bundled plugins need), `plugins/`, `qml/`, `licenses/`, notices.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{copy, release, sh, tar_gz};

pub const QT_DIR_ENV: &str = "LENTO_QT_DIR";
pub const QT_SRC_ENV: &str = "LENTO_QT_SRC";

/// Plugin directories to bundle, with the file-name prefixes to keep (empty: all files).
const PLUGINS: &[(&str, &[&str])] = &[
    (
        "platforms",
        &["libqxcb.", "libqwayland", "libqoffscreen.", "libqminimal."],
    ),
    ("xcbglintegrations", &[]),
    ("wayland-decoration-client", &[]),
    ("wayland-graphics-integration-client", &[]),
    ("wayland-shell-integration", &[]),
    ("imageformats", &[]),
    ("platforminputcontexts", &[]),
    ("iconengines", &[]),
    // File dialogs through the XDG desktop portal (ADR 0012 plan section 7); not gtk3.
    ("platformthemes", &["libqxdgdesktopportal."]),
];

/// QML module trees to bundle (our QML imports QtQuick, Controls, Layouts, Dialogs; they pull
/// in QtQml, QtCore and the Controls/Dialogs implementation modules).
const QML_MODULES: &[&str] = &["QtCore", "QtQml", "QtQuick"];

/// Parts of those trees our QML never loads: the other Controls styles (only Basic and Fusion
/// are bundled), 3D, PDF, virtual keyboard, particles and the Design Studio metadata.
const QML_DROP: &[&str] = &[
    "QtQuick/Controls/Material",
    "QtQuick/Controls/Universal",
    "QtQuick/Controls/Imagine",
    "QtQuick/Controls/FluentWinUI3",
    "QtQuick/Controls/iOS",
    "QtQuick/Controls/macOS",
    "QtQuick/Controls/Windows",
    "QtQuick/NativeStyle",
    "QtQuick/Scene2D",
    "QtQuick/Scene3D",
    "QtQuick/Pdf",
    "QtQuick/VirtualKeyboard",
    "QtQuick/Particles",
    "QtQuick/Timeline",
    "QtQuick/LocalStorage",
];

/// Libraries the bundle may take from the user's system, by soname (`*` ends a glibc-family
/// prefix whose sonames vary by architecture). Each one is in a package listed in
/// `packaging/qt/debian-12-packages.txt` and docs/user/install.md; anything else must be bundled.
const QT_SYSTEM_LIBS: &[&str] = &[
    "libc.so.6",
    "libm.so.6",
    "libdl.so.2",
    "libpthread.so.0",
    "librt.so.1",
    "libresolv.so.2",
    "ld-linux*",
    "libgcc_s.so.1",
    "libstdc++.so.6",
    "libasound.so.2",
    "libz.so.1",
    "libzstd.so.1",
    "libbrotlicommon.so.1",
    "libbrotlidec.so.1",
    "libSM.so.6",
    "libICE.so.6",
    "libX11.so.6",
    "libX11-xcb.so.1",
    "libxcb.so.1",
    "libxcb-cursor.so.0",
    "libxcb-glx.so.0",
    "libxcb-icccm.so.4",
    "libxcb-image.so.0",
    "libxcb-keysyms.so.1",
    "libxcb-randr.so.0",
    "libxcb-render-util.so.0",
    "libxcb-render.so.0",
    "libxcb-shape.so.0",
    "libxcb-shm.so.0",
    "libxcb-sync.so.1",
    "libxcb-util.so.1",
    "libxcb-xfixes.so.0",
    "libxcb-xinput.so.0",
    "libxcb-xkb.so.1",
    "libxkbcommon.so.0",
    "libxkbcommon-x11.so.0",
    "libGL.so.1",
    "libEGL.so.1",
    "libOpenGL.so.0",
    "libGLX.so.0",
    "libfontconfig.so.1",
    "libfreetype.so.6",
    "libglib-2.0.so.0",
    "libgthread-2.0.so.0",
    "libdbus-1.so.3",
    "libgssapi_krb5.so.2",
    "libwayland-client.so.0",
    "libwayland-cursor.so.0",
    "libwayland-egl.so.1",
    "libdrm.so.2",
    "libgbm.so.1",
];

/// A non-Qt library that Qt's `lib/` ships and the bundle carries, with what its licence and
/// SBOM entries need. The soname's real file must end in `.so.<version>`.
pub struct ExtraLib {
    pub sonames: &'static [&'static str],
    pub name: &'static str,
    pub version: &'static str,
    pub spdx: &'static str,
    /// Licence text in `packaging/licenses/`, copied into the bundle's `licenses/`.
    pub licence: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
}

pub const QT_EXTRA_LIBS: &[ExtraLib] = &[ExtraLib {
    sonames: &["libicudata.so.73", "libicui18n.so.73", "libicuuc.so.73"],
    name: "icu4c",
    version: "73.2",
    spdx: "Unicode-DFS-2016 AND ICU",
    licence: "ICU-73.txt",
    url: "https://github.com/unicode-org/icu/releases/download/release-73-2/icu4c-73_2-src.tgz",
    sha256: "818a80712ed3caacd9b652305e01afc7fa167e6f2e94996da44b90c2ab604ce1",
}];

/// The Qt source module (`packaging/qt/sources.sha256`) a bundled `libQt6*` library is built from.
pub fn qt_module(lib: &str) -> Option<&'static str> {
    let stem = lib.strip_prefix("libQt6")?.split(".so").next()?;
    const BASE: &[&str] = &[
        "Core",
        "DBus",
        "Gui",
        "Network",
        "OpenGL",
        "Test",
        "XcbQpa",
        "Widgets",
        "Concurrent",
        "Xml",
        "Sql",
        "PrintSupport",
        "OpenGLWidgets",
    ];
    if BASE.contains(&stem) {
        Some("qtbase")
    } else if stem.starts_with("Qml") || stem.starts_with("Quick") || stem.starts_with("Labs") {
        Some("qtdeclarative")
    } else if stem.starts_with("Wayland") || stem.starts_with("Wl") {
        Some("qtwayland")
    } else if stem.starts_with("Svg") {
        Some("qtsvg")
    } else {
        None
    }
}

/// `KEY=value` from `packaging/qt/bundle.env` text.
pub fn env_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .filter_map(|l| l.trim().split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.trim())
}

/// The pinned Qt version (`QT_VERSION` in `packaging/qt/bundle.env`).
pub fn pinned_version(root: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(root.join("packaging/qt/bundle.env"))
        .map_err(|e| format!("packaging/qt/bundle.env: {e}"))?;
    env_value(&text, "QT_VERSION")
        .map(str::to_owned)
        .ok_or_else(|| "packaging/qt/bundle.env: no QT_VERSION".into())
}

/// `Ok` when `qmake` reports the pinned version; the error names both.
pub fn check_version(qmake: &str, pinned: &str) -> Result<(), String> {
    let out = Command::new(qmake)
        .args(["-query", "QT_VERSION"])
        .output()
        .map_err(|e| format!("{qmake}: {e}"))?;
    let found = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if found == pinned {
        Ok(())
    } else {
        Err(format!(
            "{qmake} reports Qt {found:?}, packaging/qt/bundle.env pins {pinned}: the bundled Qt \
             must equal the flake's Qt (update QT_VERSION and sources.sha256 together)"
        ))
    }
}

/// `(sha256, file)` lines of `packaging/qt/sources.sha256`.
pub fn parse_sources(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once("  "))
        .map(|(s, f)| (s.to_owned(), f.trim().to_owned()))
        .collect()
}

/// `$ORIGIN`-relative RUNPATH from a file at `rel` (relative to the bundle root) to `lib/`.
pub fn rpath_to_lib(rel: &Path) -> String {
    let depth = rel.components().count().saturating_sub(1);
    format!("$ORIGIN/{}lib", "../".repeat(depth))
}

/// Whether `lib` (a `NEEDED` entry) may come from the user's system.
pub fn is_system_lib(lib: &str) -> bool {
    QT_SYSTEM_LIBS.iter().any(|s| match s.strip_suffix('*') {
        Some(prefix) => lib.starts_with(prefix),
        None => lib == *s,
    })
}

fn is_elf(p: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 4];
    std::fs::File::open(p)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && magic == *b"\x7fELF"
}

fn needed(p: &Path) -> Result<Vec<String>, String> {
    let o = Command::new("patchelf")
        .arg("--print-needed")
        .arg(p)
        .output()
        .map_err(|e| format!("patchelf: {e}"))?;
    if !o.status.success() {
        return Err(format!("patchelf --print-needed {} failed", p.display()));
    }
    Ok(String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect())
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_symlink() {
            continue;
        } else if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn cp_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to.parent().expect("has parent")).map_err(|e| e.to_string())?;
    sh(Command::new("cp").arg("-a").arg(from).arg(to))
}

fn set_rpath(p: &Path, rpath: &str) -> Result<(), String> {
    sh(Command::new("patchelf").args(["--set-rpath", rpath]).arg(p))
}

/// Copy plugins, QML modules and the library closure from `qt` into `bundle`, set every
/// RUNPATH, and return the system libraries the bundle needs (for the notice and the check).
fn bundle_qt(qt: &Path, bundle: &Path) -> Result<BTreeSet<String>, String> {
    for (dir, keep) in PLUGINS {
        let from = qt.join("plugins").join(dir);
        let Ok(entries) = std::fs::read_dir(&from) else {
            return Err(format!("Qt has no plugins/{dir} ({})", from.display()));
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if keep.is_empty() || keep.iter().any(|k| name.starts_with(k)) {
                copy(&e.path(), &bundle.join("plugins").join(dir).join(&name))?;
            }
        }
    }
    for m in QML_MODULES {
        cp_tree(&qt.join("qml").join(m), &bundle.join("qml").join(m))?;
    }
    for d in QML_DROP {
        let _ = std::fs::remove_dir_all(bundle.join("qml").join(d));
    }
    let mut all = Vec::new();
    files(&bundle.join("qml"), &mut all);
    for p in &all {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        // Design Studio metadata and tooling type files are not needed at run time.
        if p.components().any(|c| c.as_os_str() == "designer") {
            std::fs::remove_file(p).map_err(|e| e.to_string())?;
        } else if name.ends_with(".qmltypes") || name == "plugins.qmltypes" {
            std::fs::remove_file(p).map_err(|e| e.to_string())?;
        }
    }
    // The library closure: start from every ELF in the bundle, follow NEEDED into Qt's lib/.
    let mut elves = Vec::new();
    files(bundle, &mut elves);
    elves.retain(|p| is_elf(p));
    let mut todo = elves.clone();
    let mut system = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut unknown = Vec::new();
    while let Some(p) = todo.pop() {
        for lib in needed(&p)? {
            let dst = bundle.join("lib").join(&lib);
            let src = qt.join("lib").join(&lib);
            if dst.exists() || !seen.insert(lib.clone()) {
                continue;
            }
            if src.exists() {
                copy(&src, &dst)?; // follows the SONAME symlink
                todo.push(dst);
            } else if is_system_lib(&lib) {
                system.insert(lib);
            } else {
                let rel = p.strip_prefix(bundle).unwrap_or(&p).display().to_string();
                unknown.push(format!("{lib} (for {rel})"));
            }
        }
    }
    if !unknown.is_empty() {
        return Err(format!(
            "not in Qt's lib/ and not allowed system libraries (QT_SYSTEM_LIBS in \
             xtask/src/qtdist.rs and the documented packages): {}",
            unknown.join(", ")
        ));
    }
    let mut elves = Vec::new();
    files(bundle, &mut elves);
    for p in elves.iter().filter(|p| is_elf(p)) {
        let rel = p.strip_prefix(bundle).expect("inside the bundle");
        set_rpath(p, &rpath_to_lib(rel))?;
    }
    let n = std::fs::read_dir(bundle.join("lib"))
        .map_err(|e| e.to_string())?
        .count();
    eprintln!("dist-qt: {n} Qt libraries bundled");
    Ok(system)
}

/// Every library in the bundle's `lib/` is accounted for: a `libQt6*` maps to a Qt source module
/// in `packaging/qt/sources.sha256` (the LGPL source offer), anything else is in
/// [`QT_EXTRA_LIBS`] with the version its real file in Qt's `lib/` carries. Returns the extras
/// bundled.
fn check_bundled_libs(
    qt: &Path,
    bundle: &Path,
    sources: &[(String, String)],
) -> Result<Vec<&'static ExtraLib>, String> {
    let mut bad = Vec::new();
    let mut extras: Vec<&'static ExtraLib> = Vec::new();
    let entries = std::fs::read_dir(bundle.join("lib")).map_err(|e| e.to_string())?;
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for lib in names {
        if lib.starts_with("libQt6") {
            let covered = qt_module(&lib).is_some_and(|m| {
                sources
                    .iter()
                    .any(|(_, f)| f.starts_with(&format!("{m}-everywhere-src-")))
            });
            if !covered {
                bad.push(format!(
                    "{lib} (no Qt source module in packaging/qt/sources.sha256)"
                ));
            }
            continue;
        }
        let Some(x) = QT_EXTRA_LIBS
            .iter()
            .find(|x| x.sonames.contains(&lib.as_str()))
        else {
            bad.push(format!(
                "{lib} (not in QT_EXTRA_LIBS: no licence or SBOM entry)"
            ));
            continue;
        };
        let real = std::fs::canonicalize(qt.join("lib").join(&lib)).map_err(|e| e.to_string())?;
        let real = real.file_name().unwrap_or_default().to_string_lossy();
        if !real.ends_with(&format!(".so.{}", x.version)) {
            bad.push(format!("{lib} is {real}, QT_EXTRA_LIBS says {}", x.version));
        }
        if !extras.iter().any(|e| e.name == x.name) {
            extras.push(x);
        }
    }
    if bad.is_empty() {
        Ok(extras)
    } else {
        Err(format!(
            "bundled libraries not accounted for: {}",
            bad.join(", ")
        ))
    }
}

const LAUNCHER: &str = r#"#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Starts lento-gui-qt with the Qt bundled next to this script (lib/, plugins/, qml/; see
# bin/qt.conf). Qt plugins or QML modules from the system Qt cannot load into it, so their
# search paths are cleared. Only the Fusion and Basic styles are bundled (LENTO_QT_STYLE picks
# one); desktop styles such as org.kde.desktop need a system Qt build of Lento.
here=$(dirname "$(readlink -f "$0")")
unset QT_PLUGIN_PATH QT_QPA_PLATFORM_PLUGIN_PATH QML2_IMPORT_PATH QML_IMPORT_PATH
QT_QUICK_CONTROLS_STYLE=${LENTO_QT_STYLE:-Fusion}
# File dialogs through the XDG desktop portal when one runs, else Qt's own dialog.
QT_QPA_PLATFORMTHEME=${LENTO_QT_PLATFORMTHEME:-xdgdesktopportal}
export QT_QUICK_CONTROLS_STYLE QT_QPA_PLATFORMTHEME
exec "$here/bin/lento-gui-qt" "$@"
"#;

/// Licence texts (union of the Qt sources' `LICENSES/`) into `dest`, and the attribution list
/// built from every `qt_attribution.json`. Returns the source table for `THIRD-PARTY.txt`.
fn qt_licences(root: &Path, src: &Path, dest: &Path, work: &Path) -> Result<String, String> {
    let sums = std::fs::read_to_string(root.join("packaging/qt/sources.sha256"))
        .map_err(|e| e.to_string())?;
    let sources = parse_sources(&sums);
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut table = String::from("\nQt sources (lento-gui-qt-<version>-qt-src.tar)\n");
    let mut attributions = String::from(
        "Third-party components in the bundled Qt, from the qt_attribution.json files of the\n\
         Qt sources listed in THIRD-PARTY.txt. Not every component is used by the bundled\n\
         libraries. Licence texts: the other files in this directory.\n",
    );
    for (sum, file) in &sources {
        let tarball = src.join(file);
        let out = Command::new("sha256sum")
            .arg(&tarball)
            .output()
            .map_err(|e| e.to_string())?;
        let got = String::from_utf8_lossy(&out.stdout);
        if got.split_whitespace().next() != Some(sum.as_str()) {
            return Err(format!(
                "{}: sha256 does not match packaging/qt/sources.sha256",
                tarball.display()
            ));
        }
        let unpack = work.join(file);
        std::fs::create_dir_all(&unpack).map_err(|e| e.to_string())?;
        // GNU tar exits 2 when one pattern matches nothing (a module without attributions):
        // judge by what was extracted instead.
        let _ = Command::new("tar")
            .arg("-xJf")
            .arg(&tarball)
            .arg("-C")
            .arg(&unpack)
            .args(["--wildcards", "*/LICENSES/*", "*qt_attribution.json"])
            .output();
        let mut found = Vec::new();
        files(&unpack, &mut found);
        found.sort();
        if !found
            .iter()
            .any(|f| f.to_string_lossy().contains("/LICENSES/"))
        {
            return Err(format!("{file}: no LICENSES/ directory extracted"));
        }
        for f in &found {
            let name = f.file_name().unwrap_or_default().to_string_lossy();
            if f.parent().and_then(Path::file_name) == Some("LICENSES".as_ref()) {
                copy(f, &dest.join(&*name))?;
            } else if name == "qt_attribution.json" {
                let json = std::fs::read_to_string(f).map_err(|e| e.to_string())?;
                let rel = f.strip_prefix(&unpack).unwrap_or(f).display().to_string();
                if let Some(text) = attribution_text(&json)? {
                    attributions.push_str(&text);
                } else {
                    // An odd file must not sink the run: name it, the source tarball has it.
                    eprintln!("xtask: warning: could not read {rel}, listed by path");
                    attributions.push_str(&format!("\n(unparsed) {rel}\n"));
                }
            }
        }
        let module = file.split("-everywhere").next().unwrap_or(file);
        table.push_str(&format!(
            "  {module}  LGPL-3.0-only (and see licenses/)\n    {file}  sha256 {sum}\n"
        ));
    }
    std::fs::write(dest.join("QT-ATTRIBUTIONS.txt"), attributions).map_err(|e| e.to_string())?;
    Ok(table)
}

/// One `qt_attribution.json` as text through [`ATTRIBUTION_FILTER`]; `None` when jq cannot read
/// it. Some Qt files have raw line breaks inside strings (not JSON): those are retried with every
/// line break turned into a space.
fn attribution_text(json: &str) -> Result<Option<String>, String> {
    for input in [json.to_string(), json.replace(['\r', '\n'], " ")] {
        let mut child = Command::new("jq")
            .args(["-r", ATTRIBUTION_FILTER])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("jq: {e}"))?;
        // A write error means jq quit early; its exit status tells.
        let _ = child
            .stdin
            .take()
            .map(|mut i| i.write_all(input.as_bytes()));
        let out = child.wait_with_output().map_err(|e| format!("jq: {e}"))?;
        if out.status.success() {
            return Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()));
        }
    }
    Ok(None)
}

const ATTRIBUTION_FILTER: &str = r#"(if type == "array" then .[] else . end)
  | select(type == "object")
  | def text: if type == "array" then map(tostring) | join("\n") elif . == null then "" else tostring end;
  "\n\(.Name // .Id | text)\(if .Version then " " + (.Version | text) else "" end)\n  Licence: \(.LicenseId // .License // "?" | text)\n  \(.Copyright | text | gsub("\n"; "\n  "))""#;

/// CycloneDX components for the bundled Qt (cargo-cyclonedx does not see native libraries).
pub fn qt_components(version: &str, sources: &[(String, String)]) -> String {
    let minor = version.rsplit_once('.').map_or(version, |(m, _)| m);
    let items: Vec<String> = sources
        .iter()
        .map(|(sum, file)| {
            let module = file.split("-everywhere").next().unwrap_or(file);
            let url = format!("https://download.qt.io/archive/qt/{minor}/{version}/submodules/{file}");
            format!(
                r#"{{"type":"library","bom-ref":"pkg:generic/qt/{module}@{version}","name":"{module}","version":"{version}","supplier":{{"name":"The Qt Project"}},"licenses":[{{"license":{{"id":"LGPL-3.0-only"}}}}],"purl":"pkg:generic/qt/{module}@{version}","externalReferences":[{{"type":"distribution","url":"{url}","hashes":[{{"alg":"SHA-256","content":"{sum}"}}]}}]}}"#
            )
        })
        .collect();
    let extras = QT_EXTRA_LIBS.iter().map(|x| {
        format!(
            r#"{{"type":"library","bom-ref":"pkg:generic/{n}@{v}","name":"{n}","version":"{v}","licenses":[{{"expression":"{l}"}}],"purl":"pkg:generic/{n}@{v}","externalReferences":[{{"type":"distribution","url":"{u}","hashes":[{{"alg":"SHA-256","content":"{h}"}}]}}]}}"#,
            n = x.name,
            v = x.version,
            l = x.spdx,
            u = x.url,
            h = x.sha256
        )
    });
    let items: Vec<String> = items.into_iter().chain(extras).collect();
    format!("[{}]", items.join(","))
}

/// GNU ld drops the cxx-qt init calls: cxx-qt-build links them as a `+whole-archive` library
/// that refers back to the crate's own C++ library, which GNU ld has already passed (archive
/// order). lld (and the dev shell's mold) resolve across archives, so the Qt build uses lld
/// unless the target's RUSTFLAGS are already set.
fn linker_env() -> Vec<(String, String)> {
    let key = format!(
        "CARGO_TARGET_{}_UNKNOWN_LINUX_GNU_RUSTFLAGS",
        std::env::consts::ARCH.to_uppercase()
    );
    if std::env::var_os(&key).is_some() {
        Vec::new()
    } else {
        vec![(key, "-C link-arg=-fuse-ld=lld".into())]
    }
}

/// Build the Qt tarball and the Qt source asset into `out`; returns their paths. `notice_head`
/// is the generic part of `THIRD-PARTY.txt`, `native` the native-library table.
pub fn build(
    root: &Path,
    out: &Path,
    stage: &Path,
    v: &str,
    arch: &str,
    notice_head: &str,
    native: &str,
) -> Result<Vec<PathBuf>, String> {
    let qt = PathBuf::from(std::env::var_os(QT_DIR_ENV).ok_or(format!("{QT_DIR_ENV} is not set"))?);
    let src =
        PathBuf::from(std::env::var_os(QT_SRC_ENV).ok_or(format!("{QT_SRC_ENV} is not set"))?);
    let qmake = qt.join("bin/qmake");
    let pinned = pinned_version(root)?;
    check_version(&qmake.to_string_lossy(), &pinned)?;
    sh(Command::new("cargo")
        .args([
            "build",
            "--release",
            "--locked",
            "-p",
            "lento-gui-qt",
            "-p",
            "lento-dsp",
        ])
        .args(["--no-default-features", "--features"])
        .arg("lento-dsp/static,lento-gui-qt/pulseaudio")
        .env("QMAKE", &qmake)
        .envs(linker_env())
        .current_dir(root))?;
    let name = format!("lento-gui-qt-{v}-linux-{arch}");
    let b = stage.join(&name);
    let _ = std::fs::remove_dir_all(&b);
    let exe = b.join("bin/lento-gui-qt");
    copy(&root.join("target/release/lento-gui-qt"), &exe)?;
    sh(Command::new("strip").arg("--strip-all").arg(&exe))?;
    std::fs::write(
        b.join("bin/qt.conf"),
        "[Paths]\nPrefix = ..\nLibraries = lib\nPlugins = plugins\nQml2Imports = qml\n",
    )
    .map_err(|e| e.to_string())?;
    let launcher = b.join("lento-gui-qt");
    std::fs::write(&launcher, LAUNCHER).map_err(|e| e.to_string())?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    let system = bundle_qt(&qt, &b)?;
    let sums = std::fs::read_to_string(root.join("packaging/qt/sources.sha256"))
        .map_err(|e| e.to_string())?;
    let extras = check_bundled_libs(&qt, &b, &parse_sources(&sums))?;
    // The binary itself: system loader, RUNPATH into lib/, nothing unknown.
    let print = |flag: &str| -> Result<String, String> {
        let o = Command::new("patchelf")
            .arg(flag)
            .arg(&exe)
            .output()
            .map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let mut allowed: Vec<String> = std::fs::read_dir(b.join("lib"))
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    allowed.extend(system.iter().cloned());
    release::check_portable(
        "lento-gui-qt",
        print("--print-interpreter")?.trim(),
        print("--print-rpath")?.trim(),
        &print("--print-needed")?,
        &allowed,
    )?;
    for f in ["LICENSE", "README.md", "CHANGELOG.md"] {
        copy(&root.join(f), &b.join(f))?;
    }
    let lic = root.join("packaging/licenses");
    let qt_notice = std::fs::read_to_string(lic.join("QT.txt")).map_err(|e| e.to_string())?;
    let mut table = qt_licences(root, &src, &b.join("licenses"), &stage.join("qt-licences"))?;
    let mut attributions = String::new();
    for x in &extras {
        copy(&lic.join(x.licence), &b.join("licenses").join(x.licence))?;
        table.push_str(&format!(
            "  {} {} ({}; as shipped in Qt's lib/)  {}, see licenses/{}\n    {}  sha256 {}\n",
            x.name,
            x.version,
            x.sonames.join(" "),
            x.spdx,
            x.licence,
            x.url,
            x.sha256
        ));
        attributions.push_str(&format!(
            "\n{} {} (bundled: {})\n  Licence: {}\n  Text: {}\n",
            x.name,
            x.version,
            x.sonames.join(" "),
            x.spdx,
            x.licence
        ));
    }
    let qa = b.join("licenses/QT-ATTRIBUTIONS.txt");
    let head = std::fs::read_to_string(&qa).map_err(|e| e.to_string())?;
    std::fs::write(&qa, head + &attributions).map_err(|e| e.to_string())?;
    let libs: Vec<&str> = system.iter().map(String::as_str).collect();
    let notice = format!(
        "{notice_head}\n{qt_notice}{table}{native}\nSystem libraries lento-gui-qt loads (not \
         bundled): {}\n",
        libs.join(" ")
    );
    std::fs::write(b.join("THIRD-PARTY.txt"), notice).map_err(|e| e.to_string())?;
    let tarball = out.join(format!("{name}.tar.gz"));
    tar_gz(stage, &name, &tarball)?;
    // The Corresponding Source of the bundled Qt: the pinned tarballs, uncompressed tar.
    let sums = std::fs::read_to_string(root.join("packaging/qt/sources.sha256"))
        .map_err(|e| e.to_string())?;
    let src_asset = out.join(format!("lento-gui-qt-{v}-qt-src.tar"));
    let mut cmd = Command::new("tar");
    cmd.args([
        "--sort=name",
        "--owner=0",
        "--group=0",
        "--numeric-owner",
        "--mtime=@0",
    ])
    .arg("-cf")
    .arg(&src_asset)
    .arg("-C")
    .arg(&src);
    for (_, f) in parse_sources(&sums) {
        cmd.arg(f);
    }
    sh(&mut cmd)?;
    eprintln!("dist-qt: system libraries: {}", libs.join(" "));
    Ok(vec![tarball, src_asset])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribution_filter_reads_arrays_and_copyright_lists() {
        // The kwin file of qtbase has a Copyright array; some files hold a list of entries.
        let json = r#"[{"Id":"a","Name":"A","Version":"1","LicenseId":"MIT","Copyright":["x","y"]},
                       {"Id":"b","License":"BSD","Copyright":"z"}, 3]"#;
        let text = attribution_text(json)
            .unwrap()
            .expect("jq (dev shell) reads it");
        assert!(text.contains("A 1\n  Licence: MIT\n  x\n  y"), "{text}");
        assert!(text.contains("b\n  Licence: BSD\n  z"), "{text}");
        // qtbase's corelib/text file: a raw line break inside a string.
        let raw = "{\"Id\":\"ucd\",\"Description\":\"two\n lines\",\"Copyright\":\"u\"}";
        let text = attribution_text(raw)
            .unwrap()
            .expect("retried without line breaks");
        assert!(text.contains("ucd\n  Licence: ?\n  u"), "{text}");
        assert_eq!(attribution_text("{nope").unwrap(), None);
    }

    #[test]
    fn rpath_climbs_to_lib_from_any_depth() {
        assert_eq!(
            rpath_to_lib(Path::new("lib/libQt6Core.so.6")),
            "$ORIGIN/../lib"
        );
        assert_eq!(
            rpath_to_lib(Path::new("plugins/platforms/libqxcb.so")),
            "$ORIGIN/../../lib"
        );
        assert_eq!(
            rpath_to_lib(Path::new(
                "qml/QtQuick/Controls/Fusion/libqtquickcontrols2fusionstyleplugin.so"
            )),
            "$ORIGIN/../../../../lib"
        );
    }

    #[test]
    fn bundle_env_and_sources_parse() {
        let env = "# c\nQT_VERSION=6.12.0\nAQT_VERSION=3.3.0\n";
        assert_eq!(env_value(env, "QT_VERSION"), Some("6.12.0"));
        assert_eq!(env_value(env, "NOPE"), None);
        let s = parse_sources("# h\nabc  qtbase-everywhere-src-6.12.0.tar.xz\n\n");
        assert_eq!(
            s,
            vec![("abc".into(), "qtbase-everywhere-src-6.12.0.tar.xz".into())]
        );
    }

    #[test]
    fn pinned_qt_sources_match_the_pinned_version() {
        let root = super::super::root();
        let v = pinned_version(&root).unwrap();
        let sums = std::fs::read_to_string(root.join("packaging/qt/sources.sha256")).unwrap();
        let sources = parse_sources(&sums);
        assert!(sources.len() >= 4);
        for (sum, file) in &sources {
            assert_eq!(sum.len(), 64, "{file}");
            assert!(
                file.ends_with(&format!("-everywhere-src-{v}.tar.xz")),
                "{file}"
            );
        }
        let json = qt_components(&v, &sources);
        assert!(json.contains("\"name\":\"qtbase\"") && json.contains("LGPL-3.0-only"));
        assert!(json.contains("\"name\":\"icu4c\"") && json.contains("Unicode-DFS-2016"));
    }

    #[test]
    fn system_libs_are_only_desktop_basics() {
        assert!(is_system_lib("libxcb-cursor.so.0"));
        assert!(is_system_lib("libgssapi_krb5.so.2"));
        assert!(!is_system_lib("libicuuc.so.73"));
        assert!(!is_system_lib("libQt6Core.so.6"));
        // Exact sonames: a new libxcb-* or libGL* dependency fails the build.
        assert!(!is_system_lib("libxcb-composite.so.0"));
        assert!(!is_system_lib("libGLESv2.so.2"));
        assert!(is_system_lib("ld-linux-x86-64.so.2"));
    }

    #[test]
    fn every_bundled_qt_library_maps_to_a_pinned_source_module() {
        let sums =
            std::fs::read_to_string(crate::root().join("packaging/qt/sources.sha256")).unwrap();
        let sources = parse_sources(&sums);
        // The q17k bundle's lib/ (Qt 6.12.0).
        for lib in [
            "libQt6Core.so.6",
            "libQt6DBus.so.6",
            "libQt6XcbQpa.so.6",
            "libQt6QmlMeta.so.6",
            "libQt6QuickVectorImageGenerator.so.6",
            "libQt6QmlDesignSupport.so.6",
            "libQt6Svg.so.6",
            "libQt6WaylandClient.so.6",
            "libQt6WlShellIntegration.so.6",
        ] {
            let m = qt_module(lib).unwrap_or_else(|| panic!("{lib}"));
            assert!(sources.iter().any(|(_, f)| f.starts_with(m)), "{lib}: {m}");
        }
        assert_eq!(qt_module("libQt6ShaderTools.so.6"), None);
        assert!(
            crate::root()
                .join("packaging/licenses")
                .join(QT_EXTRA_LIBS[0].licence)
                .exists()
        );
    }
}
