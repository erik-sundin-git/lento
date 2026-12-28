// SPDX-License-Identifier: GPL-3.0-or-later
//! `cargo xtask flatpak-sources`: regenerates `packaging/flatpak/cargo-sources.json` from
//! `Cargo.lock` with `flatpak-cargo-generator` (nixpkgs `flatpak-builder-tools`, in the devShell).

use std::process::Command;

#[cfg(test)]
const MANIFEST: &str = "packaging/flatpak/io.github.erik_sundin_git.Lento.yml";

pub fn sources() -> Result<(), String> {
    let root = crate::root();
    let out = root.join("packaging/flatpak/cargo-sources.json");
    crate::sh(
        Command::new("flatpak-cargo-generator")
            .arg(root.join("Cargo.lock"))
            .arg("-o")
            .arg(&out)
            .current_dir(&root),
    )?;
    println!("wrote {}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    fn manifest() -> String {
        std::fs::read_to_string(crate::root().join(super::MANIFEST)).expect("manifest exists")
    }

    /// The `--flag` of every `- --flag[=value] ...` list line (comments are skipped).
    fn finish_args(text: &str) -> Vec<String> {
        text.lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix("- --"))
            .map(|l| format!("--{}", l.split_whitespace().next().unwrap_or("")))
            .collect()
    }

    #[test]
    fn manifest_app_id_matches_desktop_file() {
        let text = manifest();
        let id = text
            .lines()
            .find_map(|l| l.strip_prefix("app-id:"))
            .expect("app-id")
            .trim();
        assert!(
            crate::root()
                .join(format!("packaging/linux/{id}.desktop"))
                .exists()
        );
        assert!(super::MANIFEST.ends_with(&format!("{id}.yml")));
    }

    #[test]
    fn manifest_uses_kde_runtime_and_sdk() {
        let text = manifest();
        for line in [
            "runtime: org.kde.Platform",
            "sdk: org.kde.Sdk",
            "command: lento-gui",
        ] {
            assert!(text.lines().any(|l| l == line), "missing {line}");
        }
    }

    #[test]
    fn offline_crates_match_lockfile() {
        // Both files are machine-generated. Compare archive checksums, including removals.
        let root = crate::root();
        let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
        let sources =
            std::fs::read_to_string(root.join("packaging/flatpak/cargo-sources.json")).unwrap();
        let mut expected: Vec<_> = lock
            .lines()
            .filter_map(|l| l.strip_prefix("checksum = "))
            .map(|v| v.trim_matches('"'))
            .collect();
        let archives = crate::changed::parse_json(&sources).expect("valid cargo-sources.json");
        let mut actual: Vec<_> = archives
            .arr()
            .iter()
            .filter_map(|entry| entry.get("sha256")?.str())
            .collect();
        expected.sort_unstable();
        actual.sort_unstable();
        assert!(
            !expected.is_empty() && actual == expected,
            "run cargo xtask flatpak-sources"
        );
    }

    #[test]
    fn manifest_finish_args_are_sandboxed() {
        let args = finish_args(&manifest());
        for want in ["--share=network", "--socket=pulseaudio", "--device=dri"] {
            assert!(args.iter().any(|a| a == want), "missing {want}");
        }
        for a in &args {
            assert!(
                !a.starts_with("--filesystem") || a == "--filesystem=xdg-music",
                "only the music folder (other files come through the portal): {a}"
            );
        }
    }
}
