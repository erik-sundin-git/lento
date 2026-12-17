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
