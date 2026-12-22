// SPDX-License-Identifier: GPL-3.0-or-later
//! Release helpers (ADR 0009): `SHA256SUMS`, the SBOM and `cargo xtask release <version>`.
//! The text functions are pure and unit-tested; git and file IO stay in thin wrappers.

use std::path::Path;
use std::process::Command;

use super::{capture, root, sh};

/// `SHA256SUMS` content: one `<hex>  <name>` line per entry, sorted by name.
pub fn checksum_file(entries: &[(String, String)]) -> String {
    let mut sorted: Vec<&(String, String)> = entries.iter().collect();
    sorted.sort_by(|a, b| a.1.cmp(&b.1));
    sorted
        .iter()
        .map(|(hex, name)| format!("{hex}  {name}\n"))
        .collect()
}

/// Write `SHA256SUMS` into `dir`, covering every regular file in it (using coreutils `sha256sum`).
pub fn write_sha256sums(dir: &Path) -> Result<(), String> {
    let mut entries = Vec::new();
    for f in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if !f.path().is_file() || name == "SHA256SUMS" {
            continue;
        }
        let out = Command::new("sha256sum")
            .arg(f.path())
            .output()
            .map_err(|e| format!("sha256sum: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let hex = text.split_whitespace().next().unwrap_or_default();
        if !out.status.success() || hex.len() != 64 {
            return Err(format!("sha256sum failed for {name}"));
        }
        entries.push((hex.to_owned(), name));
    }
    std::fs::write(dir.join("SHA256SUMS"), checksum_file(&entries)).map_err(|e| e.to_string())
}

/// Name of the per-crate files `cargo cyclonedx` writes next to each manifest.
const PART: &str = "lento-sbom-part.json";

/// Write the CycloneDX 1.5 SBOMs into `dir`: with `egui`, `lento-<v>.cdx.json` (the CLI and egui
/// GUI SBOMs merged); with `qt`, `lento-gui-qt-<v>.cdx.json` (the Qt GUI's crates plus the
/// bundled Qt modules, added by hand: cargo-cyclonedx does not see native libraries). All
/// features on, so the optional encoders are listed.
pub fn write_sbom(dir: &Path, v: &str, egui: bool, qt: bool) -> Result<(), String> {
    let root = root();
    sh(Command::new("cargo")
        .args(["cyclonedx", "--format", "json", "--spec-version", "1.5"])
        .args(["--all-features", "--override-filename", "lento-sbom-part"])
        .current_dir(&root))?;
    let jq = |args: &[&str], files: &[&str]| -> Result<Vec<u8>, String> {
        let mut cmd = Command::new("jq");
        cmd.args(args);
        for f in files {
            cmd.arg(root.join("apps").join(f).join(PART));
        }
        let o = cmd.output().map_err(|e| format!("jq: {e}"))?;
        if o.status.success() {
            Ok(o.stdout)
        } else {
            Err(format!(
                "jq failed: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            ))
        }
    };
    let mut result = Ok(());
    if egui {
        result = jq(&["-s", MERGE_FILTER], &["gui", "cli"]).and_then(|json| {
            std::fs::write(dir.join(format!("lento-{v}.cdx.json")), json).map_err(|e| e.to_string())
        });
    }
    if qt && result.is_ok() {
        result = (|| {
            let qt_v = super::qtdist::pinned_version(&root)?;
            let sums = std::fs::read_to_string(root.join("packaging/qt/sources.sha256"))
                .map_err(|e| e.to_string())?;
            let comps = super::qtdist::qt_components(&qt_v, &super::qtdist::parse_sources(&sums));
            let json = jq(&["--argjson", "qt", &comps, QT_FILTER], &["gui-qt"])?;
            std::fs::write(dir.join(format!("lento-gui-qt-{v}.cdx.json")), json)
                .map_err(|e| e.to_string())
        })();
    }
    // Remove the per-crate files cargo-cyclonedx wrote next to each manifest.
    let mut dirs = vec![root.join("xtask")];
    for sub in ["apps", "crates"] {
        let entries = std::fs::read_dir(root.join(sub)).map_err(|e| e.to_string())?;
        dirs.extend(entries.flatten().map(|d| d.path()));
    }
    for d in dirs {
        let _ = std::fs::remove_file(d.join(PART));
    }
    result
}

const QT_FILTER: &str = r#".components = ((.components + $qt) | unique_by(."bom-ref"))
  | .metadata.component.name = "lento-gui-qt""#;

const MERGE_FILTER: &str = r#".[0] as $g | .[1] as $c | $g
  | .components = ((.components + $c.components) | unique_by(."bom-ref"))
  | .dependencies = (((.dependencies // []) + ($c.dependencies // [])) | unique_by(.ref))
  | .metadata.component.name = "lento""#;

/// Check that `changelog` has a `## <version>` heading and `metainfo` a matching `<release>`.
pub fn validate_release(version: &str, changelog: &str, metainfo: &str) -> Result<(), String> {
    let has_heading = changelog
        .lines()
        .filter_map(|l| l.strip_prefix("## "))
        .any(|l| l.split_whitespace().next() == Some(version));
    if !has_heading {
        return Err(format!("CHANGELOG.md has no `## {version}` heading"));
    }
    if !metainfo.contains(&format!("<release version=\"{version}\"")) {
        return Err(format!(
            "metainfo.xml has no <release version=\"{version}\">"
        ));
    }
    Ok(())
}

/// Replace the first `version = "..."` line (the `[workspace.package]` one) in root Cargo.toml.
pub fn bump_cargo_toml(text: &str, version: &str) -> Result<String, String> {
    let mut done = false;
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            if !done && l.starts_with("version = \"") {
                done = true;
                format!("version = \"{version}\"")
            } else {
                l.to_owned()
            }
        })
        .collect();
    if !done {
        return Err("no `version = \"...\"` line in Cargo.toml".into());
    }
    Ok(join_lines(out, text))
}

/// Replace the `version` line that follows `pname = "lento";` in flake.nix.
pub fn bump_flake(text: &str, version: &str) -> Result<String, String> {
    let mut after_pname = false;
    let mut done = false;
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            if after_pname && !done && l.trim_start().starts_with("version = \"") {
                done = true;
                let indent = &l[..l.len() - l.trim_start().len()];
                return format!("{indent}version = \"{version}\";");
            }
            if l.trim() == "pname = \"lento\";" {
                after_pname = true;
            }
            l.to_owned()
        })
        .collect();
    if !done {
        return Err("no version after `pname = \"lento\";` in flake.nix".into());
    }
    Ok(join_lines(out, text))
}

/// Bump `pkgver=` in the AUR PKGBUILD, reset `pkgrel=1` and the source checksum to `SKIP`.
pub fn bump_pkgbuild(text: &str, version: &str) -> Result<String, String> {
    let mut done = false;
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            if !done && l.starts_with("pkgver=") {
                done = true;
                format!("pkgver={version}")
            } else if l.starts_with("pkgrel=") {
                "pkgrel=1".to_owned()
            } else if l.starts_with("sha256sums=(") {
                "sha256sums=('SKIP') # replaced by `cargo xtask aur-sums` once the release assets exist"
                    .to_owned()
            } else {
                l.to_owned()
            }
        })
        .collect();
    if !done {
        return Err("no `pkgver=` line in PKGBUILD".into());
    }
    Ok(join_lines(out, text))
}

/// Bump `.SRCINFO`: `pkgver`, `pkgrel = 1`, the version inside `source` URLs, checksum `SKIP`.
pub fn bump_srcinfo(text: &str, version: &str) -> Result<String, String> {
    let old = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("pkgver = "))
        .ok_or("no `pkgver = ` line in .SRCINFO")?
        .trim()
        .to_owned();
    let out: Vec<String> = text
        .lines()
        .map(|l| {
            let t = l.trim_start();
            let indent = &l[..l.len() - t.len()];
            if t.starts_with("pkgver = ") {
                format!("{indent}pkgver = {version}")
            } else if t.starts_with("pkgrel = ") {
                format!("{indent}pkgrel = 1")
            } else if t.starts_with("sha256sums = ") {
                format!("{indent}sha256sums = SKIP")
            } else if t.starts_with("source = ") {
                l.replace(&format!("-{old}-src"), &format!("-{version}-src"))
                    .replace(&format!("/v{old}/"), &format!("/v{version}/"))
            } else {
                l.to_owned()
            }
        })
        .collect();
    Ok(join_lines(out, text))
}

/// The sha256 of `lento-<version>-src.tar.gz` from `SHA256SUMS` content.
pub fn src_sum(sums: &str, version: &str) -> Result<String, String> {
    let name = format!("lento-{version}-src.tar.gz");
    sums.lines()
        .filter_map(|l| l.split_once("  "))
        .find(|(_, n)| *n == name)
        .map(|(h, _)| h.to_owned())
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| format!("no valid checksum for {name} in SHA256SUMS"))
}

/// Put `sum` into the `sha256sums` line of PKGBUILD and .SRCINFO.
pub fn set_aur_sum(pkgbuild: &str, srcinfo: &str, sum: &str) -> (String, String) {
    let map = |text: &str, prefix: &str, new: String| {
        let out: Vec<String> = text
            .lines()
            .map(|l| {
                if l.trim_start().starts_with(prefix) {
                    let indent = &l[..l.len() - l.trim_start().len()];
                    format!("{indent}{new}")
                } else {
                    l.to_owned()
                }
            })
            .collect();
        join_lines(out, text)
    };
    (
        map(pkgbuild, "sha256sums=(", format!("sha256sums=('{sum}')")),
        map(srcinfo, "sha256sums = ", format!("sha256sums = {sum}")),
    )
}

/// `cargo xtask aur-sums <SHA256SUMS>`: fill the source checksum of the current `pkgver`.
pub fn aur_sums(sums_path: &str) -> Result<(), String> {
    let root = root();
    let (pb, si) = (
        root.join("packaging/aur/PKGBUILD"),
        root.join("packaging/aur/.SRCINFO"),
    );
    let rd = |p: &Path| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let pkgbuild = rd(&pb)?;
    let version = pkgbuild
        .lines()
        .find_map(|l| l.strip_prefix("pkgver="))
        .ok_or("no `pkgver=` in PKGBUILD")?;
    let sum = src_sum(&rd(Path::new(sums_path))?, version)?;
    let (pkgbuild, srcinfo) = set_aur_sum(&pkgbuild, &rd(&si)?, &sum);
    std::fs::write(&pb, pkgbuild).map_err(|e| e.to_string())?;
    std::fs::write(&si, srcinfo).map_err(|e| e.to_string())
}

/// `x.y.z` with an optional pre-release suffix (`1.0.0-rc1`).
fn is_version(v: &str) -> bool {
    let (core, pre) = v.split_once('-').unwrap_or((v, "x"));
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && !pre.is_empty()
        && pre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
}

fn join_lines(lines: Vec<String>, original: &str) -> String {
    let mut s = lines.join("\n");
    if original.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// `cargo xtask release <version>`: validate, bump, commit, print the tag command.
pub fn release(version: &str) -> Result<(), String> {
    if !is_version(version) {
        return Err(format!("`{version}` is not an x.y.z[-pre] version"));
    }
    let root = root();
    if !capture(&["git", "status", "--porcelain"])?
        .trim()
        .is_empty()
    {
        return Err("working tree is not clean".into());
    }
    let branch = capture(&["git", "rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch.trim() != "main" {
        return Err(format!(
            "on branch `{}`, releases are cut from main",
            branch.trim()
        ));
    }
    let read = |p: &str| std::fs::read_to_string(root.join(p)).map_err(|e| format!("{p}: {e}"));
    let metainfo = "packaging/linux/io.github.erik_sundin_git.Lento.metainfo.xml";
    validate_release(version, &read("CHANGELOG.md")?, &read(metainfo)?)?;
    let cargo = bump_cargo_toml(&read("Cargo.toml")?, version)?;
    let flake = bump_flake(&read("flake.nix")?, version)?;
    std::fs::write(root.join("Cargo.toml"), cargo).map_err(|e| e.to_string())?;
    std::fs::write(root.join("flake.nix"), flake).map_err(|e| e.to_string())?;
    let aur = |f: &str| format!("packaging/aur/{f}");
    let pkgbuild = bump_pkgbuild(&read(&aur("PKGBUILD"))?, version)?;
    let srcinfo = bump_srcinfo(&read(&aur(".SRCINFO"))?, version)?;
    std::fs::write(root.join(aur("PKGBUILD")), pkgbuild).map_err(|e| e.to_string())?;
    std::fs::write(root.join(aur(".SRCINFO")), srcinfo).map_err(|e| e.to_string())?;
    // Keep Cargo.lock's workspace crate versions in step.
    sh(Command::new("cargo")
        .args(["update", "--workspace", "--offline"])
        .current_dir(&root))?;
    sh(Command::new("git")
        .args(["commit", "-a", "-m", &format!("release: {version}")])
        .current_dir(&root))?;
    eprintln!("release: committed {version}. Tag it yourself (owner step):");
    eprintln!("  git tag -s v{version} -m \"Lento {version}\" && git push origin main v{version}");
    Ok(())
}

/// System libraries a release binary may need from the user's system (glibc, the C++ runtime,
/// ALSA and PipeWire for cpal). Everything else must be bundled in `lib/`.
const SYSTEM_LIBS: &[&str] = &[
    "libc.so",
    "libm.so",
    "libdl.so",
    "libpthread.so",
    "librt.so",
    "ld-linux",
    "libgcc_s.so",
    "libstdc++.so",
    "libasound.so",
];

/// A release binary is portable: interpreter and RUNPATH outside the Nix store, and every
/// `NEEDED` library either bundled or a known system library.
pub fn check_portable(
    exe: &str,
    interpreter: &str,
    rpath: &str,
    needed: &str,
    bundled: &[String],
) -> Result<(), String> {
    if interpreter.contains("/nix/store/") || !interpreter.starts_with('/') {
        return Err(format!(
            "{exe}: interpreter {interpreter:?} is not a system loader"
        ));
    }
    if rpath.contains("/nix/store/") {
        return Err(format!(
            "{exe}: RUNPATH {rpath:?} points into the Nix store"
        ));
    }
    for lib in needed.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !bundled.iter().any(|b| b == lib) && !SYSTEM_LIBS.iter().any(|s| lib.starts_with(s)) {
            return Err(format!(
                "{exe} needs {lib}: neither bundled in lib/ nor a known system library"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_binary_passes_and_store_paths_fail() {
        let needed = "libasound.so.2\nlibfftw3.so.3\nlibc.so.6\n";
        let bundled = vec!["libfftw3.so.3".to_string()];
        let ok = "/lib64/ld-linux-x86-64.so.2";
        assert!(check_portable("lento", ok, "$ORIGIN/lib", needed, &bundled).is_ok());
        assert!(
            check_portable(
                "lento",
                "/nix/store/x-glibc/lib/ld.so",
                "$ORIGIN/lib",
                needed,
                &bundled
            )
            .is_err()
        );
        assert!(check_portable("lento", ok, "/nix/store/x/lib", needed, &bundled).is_err());
        let err = check_portable("lento", ok, "$ORIGIN/lib", needed, &[]).unwrap_err();
        assert!(err.contains("libfftw3"), "{err}");
        // The tarball is ALSA-only: libpipewire is not a system library it may need.
        let pw = "libpipewire-0.3.so.0\nlibc.so.6\n";
        let err = check_portable("lento", ok, "$ORIGIN/lib", pw, &[]).unwrap_err();
        assert!(err.contains("libpipewire"), "{err}");
    }

    #[test]
    fn release_accepts_pre_release_versions() {
        assert!(is_version("1.0.0"));
        assert!(is_version("1.0.0-rc1"));
        assert!(!is_version("1.0"));
        assert!(!is_version("1.0.0-"));
        assert!(!is_version("v1.0.0"));
    }

    #[test]
    fn checksums_are_sorted_and_cover_all() {
        let e = vec![
            ("bb".to_string(), "b.tar.gz".to_string()),
            ("aa".to_string(), "a.json".to_string()),
        ];
        assert_eq!(checksum_file(&e), "aa  a.json\nbb  b.tar.gz\n");
    }

    #[test]
    fn sums_file_covers_every_asset() {
        let dir = std::env::temp_dir().join(format!("xtask-sums-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("z.txt"), "z").unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        write_sha256sums(&dir).unwrap();
        let sums = std::fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
        let lines: Vec<&str> = sums.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with("  a.txt") && lines[1].ends_with("  z.txt"));
        assert_eq!(lines[0].split("  ").next().unwrap().len(), 64);
        let _ = std::fs::remove_dir_all(&dir);
    }

    const CL: &str = "# Changelog\n\n## 0.4.0 (2027-01-01, M6)\n- x\n\n## 0.3.0 (d, M5)\n";
    const MI: &str = "<release version=\"0.4.0\" date=\"x\"/>";

    #[test]
    fn validates_changelog_and_metainfo() {
        assert!(validate_release("0.4.0", CL, MI).is_ok());
        assert!(
            validate_release("0.5.0", CL, MI)
                .unwrap_err()
                .contains("CHANGELOG")
        );
        assert!(
            validate_release("0.3.0", CL, MI)
                .unwrap_err()
                .contains("metainfo")
        );
        // a prefix is not a match
        assert!(validate_release("0.4", CL, MI).is_err());
    }

    #[test]
    fn bumps_cargo_toml() {
        let t = "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"0.3.0\"\nedition = \"2024\"\n";
        let got = bump_cargo_toml(t, "0.4.0").unwrap();
        assert_eq!(got, t.replace("0.3.0", "0.4.0"));
        assert!(bump_cargo_toml("x = 1\n", "0.4.0").is_err());
    }

    #[test]
    fn bumps_flake_package_version_only() {
        let t = "  inputs = { version = \"9\"; };\n    pname = \"lento\";\n    version = \"0.3.0\";\n    other = 1;\n  pname = \"x\";\n  version = \"0.3.0\";\n";
        let got = bump_flake(t, "0.4.0").unwrap();
        assert!(got.contains("    version = \"0.4.0\";\n    other"));
        assert!(got.contains("inputs = { version = \"9\"; }"));
        assert!(got.ends_with("  version = \"0.3.0\";\n"));
        assert!(bump_flake("nothing\n", "1.0.0").is_err());
    }

    const PB: &str = "pkgver=0.3.0\npkgrel=2\nsource=(\"x-$pkgver\")\nsha256sums=('abc')\n";
    const SI: &str = "pkgbase = lento\n\tpkgver = 0.3.0\n\tpkgrel = 2\n\tsource = lento-0.3.0-src.tar.gz::https://h/releases/download/v0.3.0/lento-0.3.0-src.tar.gz\n\tsha256sums = abc\n";

    #[test]
    fn bumps_pkgbuild_and_resets_rel_and_sum() {
        let got = bump_pkgbuild(PB, "0.4.0").unwrap();
        assert!(got.starts_with("pkgver=0.4.0\npkgrel=1\n"));
        assert!(got.contains("sha256sums=('SKIP')"));
        assert!(got.contains("source=(\"x-$pkgver\")"));
        assert!(bump_pkgbuild("nothing\n", "1.0.0").is_err());
    }

    #[test]
    fn bumps_srcinfo_including_source_url() {
        let got = bump_srcinfo(SI, "0.4.0").unwrap();
        assert!(got.contains("\tpkgver = 0.4.0\n\tpkgrel = 1\n"));
        assert!(got.contains(
            "lento-0.4.0-src.tar.gz::https://h/releases/download/v0.4.0/lento-0.4.0-src.tar.gz"
        ));
        assert!(!got.contains("0.3.0"));
        assert!(got.contains("\tsha256sums = SKIP\n"));
    }

    #[test]
    fn aur_sum_comes_from_the_src_tarball_line() {
        let h = "a".repeat(64);
        let sums = format!(
            "{}  lento-0.3.0-linux-x86_64.tar.gz\n{h}  lento-0.3.0-src.tar.gz\n",
            "b".repeat(64)
        );
        assert_eq!(src_sum(&sums, "0.3.0").unwrap(), h);
        assert!(src_sum(&sums, "0.4.0").is_err());
        let (pb, si) = set_aur_sum(PB, SI, &h);
        assert!(pb.contains(&format!("sha256sums=('{h}')")));
        assert!(si.contains(&format!("\tsha256sums = {h}\n")));
    }
}
