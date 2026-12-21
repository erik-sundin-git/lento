// SPDX-License-Identifier: GPL-3.0-or-later
//! `check --changed`: pick the workspace packages a diff touches. The decisions here are
//! pure (file list + package list in, plan out) so they can be unit-tested.

use std::collections::BTreeSet;

/// A workspace package: name, directory relative to the workspace root, and the names of
/// its path (workspace) dependencies.
#[derive(Debug, Clone, PartialEq)]
pub struct Pkg {
    pub name: String,
    pub dir: String,
    pub deps: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub enum Plan {
    /// A root file changed: run the whole `check`.
    Full,
    /// Only docs or files outside every package: fmt check and the name grep.
    Light,
    /// Changed packages plus their transitive reverse dependents.
    Packages {
        direct: Vec<String>,
        dependents: Vec<String>,
    },
}

fn is_root_file(f: &str) -> bool {
    matches!(f, "Cargo.toml" | "Cargo.lock")
        || f.starts_with("flake.")
        || f.starts_with(".config/")
        || f.starts_with("xtask/")
}

fn is_docs(f: &str) -> bool {
    f.starts_with("docs/") || f.ends_with(".md")
}

fn owner<'a>(f: &str, pkgs: &'a [Pkg]) -> Option<&'a Pkg> {
    // Longest directory prefix wins (nested packages).
    pkgs.iter()
        .filter(|p| !p.dir.is_empty() && f.starts_with(&format!("{}/", p.dir)))
        .max_by_key(|p| p.dir.len())
}

pub fn plan(files: &[String], pkgs: &[Pkg]) -> Plan {
    if files.iter().any(|f| is_root_file(f)) {
        return Plan::Full;
    }
    // A package's own markdown (README, CHANGELOG) does not need a rebuild.
    let direct: BTreeSet<String> = files
        .iter()
        .filter(|f| !is_docs(f))
        .filter_map(|f| owner(f, pkgs))
        .map(|p| p.name.clone())
        .collect();
    if direct.is_empty() {
        return Plan::Light;
    }
    let mut all = direct.clone();
    loop {
        let before = all.len();
        for p in pkgs {
            if p.deps.iter().any(|d| all.contains(d)) {
                all.insert(p.name.clone());
            }
        }
        if all.len() == before {
            break;
        }
    }
    let dependents = all.difference(&direct).cloned().collect();
    Plan::Packages {
        direct: direct.into_iter().collect(),
        dependents,
    }
}

/// The Qt GUI package: built only when asked, its cold C++ build costs minutes (ADR 0012).
pub const QT_PKG: &str = "lento-gui-qt";
/// Its directory, relative to the workspace root.
pub const QT_DIR: &str = "apps/gui-qt";

/// Whether a full `check --changed` must include the Qt GUI: its own files, or the inputs
/// that change its build (the flake's Qt, the lockfile's cxx-qt). Other root files (workspace
/// manifest, xtask, nextest config) keep the full check Qt-free.
pub fn touches_qt(files: &[String]) -> bool {
    files.iter().any(|f| {
        f.starts_with(&format!("{QT_DIR}/")) || f.starts_with("flake.") || f == "Cargo.lock"
    })
}

/// The `check --changed: ...` selection line.
pub fn describe(plan: &Plan) -> String {
    match plan {
        Plan::Full => "check --changed: root file changed, running the full check".into(),
        Plan::Light => "check --changed: no package changed (fmt + names only)".into(),
        Plan::Packages { direct, dependents } => {
            let mut s = format!("check --changed: {}", direct.join(", "));
            if !dependents.is_empty() {
                s.push_str(&format!(" (+ dependents: {})", dependents.join(", ")));
            }
            s
        }
    }
}

/// Parse `git status --porcelain` lines into paths (renames yield the new path).
pub fn porcelain_paths(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.len() > 3)
        .map(|l| {
            let p = &l[3..];
            p.rsplit(" -> ")
                .next()
                .unwrap_or(p)
                .trim_matches('"')
                .to_string()
        })
        .collect()
}

// ---- minimal JSON reader (xtask takes no dependencies; cargo metadata is well formed) ----

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(kv) => kv.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn arr(&self) -> &[Json] {
        match self {
            Json::Arr(a) => a,
            _ => &[],
        }
    }
}

pub fn parse_json(text: &str) -> Result<Json, String> {
    Parser {
        b: text.as_bytes(),
        i: 0,
    }
    .value()
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> Result<(), String> {
        self.ws();
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("json: expected '{}' at {}", c as char, self.i))
        }
    }
    fn lit(&mut self, word: &str, v: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(v)
        } else {
            Err(format!("json: bad literal at {}", self.i))
        }
    }
    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        match self.b.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                let mut kv = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Json::Obj(kv));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.eat(b':')?;
                    kv.push((k, self.value()?));
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Json::Obj(kv));
                        }
                        _ => return Err(format!("json: bad object at {}", self.i)),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Json::Arr(a));
                }
                loop {
                    a.push(self.value()?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Json::Arr(a));
                        }
                        _ => return Err(format!("json: bad array at {}", self.i)),
                    }
                }
            }
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.lit("true", Json::Bool(true)),
            Some(b'f') => self.lit("false", Json::Bool(false)),
            Some(b'n') => self.lit("null", Json::Null),
            Some(_) => {
                let s = self.i;
                while self.i < self.b.len()
                    && (self.b[self.i].is_ascii_digit() || b"+-.eE".contains(&self.b[self.i]))
                {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[s..self.i])
                    .ok()
                    .and_then(|t| t.parse().ok())
                    .map(Json::Num)
                    .ok_or_else(|| format!("json: bad number at {s}"))
            }
            None => Err("json: unexpected end".into()),
        }
    }
    fn string(&mut self) -> Result<String, String> {
        if self.b.get(self.i) != Some(&b'"') {
            return Err(format!("json: expected string at {}", self.i));
        }
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = *self.b.get(self.i).ok_or("json: unterminated string")?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).map_err(|e| e.to_string()),
                b'\\' => {
                    let e = *self.b.get(self.i).ok_or("json: bad escape")?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'u' => {
                            let h = std::str::from_utf8(
                                self.b.get(self.i..self.i + 4).ok_or("json: bad \\u")?,
                            )
                            .map_err(|e| e.to_string())?;
                            let cp = u32::from_str_radix(h, 16).map_err(|e| e.to_string())?;
                            self.i += 4;
                            let ch = char::from_u32(cp).unwrap_or('\u{fffd}');
                            out.extend_from_slice(ch.to_string().as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
    }
}

/// Packages of `cargo metadata --no-deps` output. `root` is the workspace root, used to
/// make manifest directories relative.
pub fn packages_from_metadata(meta: &Json, root: &str) -> Vec<Pkg> {
    let root = root.trim_end_matches('/');
    meta.get("packages")
        .map(Json::arr)
        .unwrap_or(&[])
        .iter()
        .filter_map(|p| {
            let name = p.get("name")?.str()?.to_string();
            let manifest = p.get("manifest_path")?.str()?;
            let dir = manifest.strip_suffix("/Cargo.toml")?;
            let dir = dir
                .strip_prefix(root)
                .unwrap_or(dir)
                .trim_start_matches('/')
                .to_string();
            let deps = p
                .get("dependencies")
                .map(Json::arr)
                .unwrap_or(&[])
                .iter()
                .filter(|d| d.get("path").and_then(Json::str).is_some())
                .filter_map(|d| d.get("name")?.str().map(String::from))
                .collect();
            Some(Pkg { name, dir, deps })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qt_gui_is_checked_only_when_its_files_or_build_inputs_change() {
        let f = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(touches_qt(&f(&["apps/gui-qt/qml/Main.qml"])));
        assert!(touches_qt(&f(&["flake.lock"])));
        assert!(touches_qt(&f(&["Cargo.lock", "crates/dsp/src/lib.rs"])));
        assert!(!touches_qt(&f(&["Cargo.toml", "xtask/src/main.rs"])));
        assert!(!touches_qt(&f(&["apps/gui/src/app.rs", "apps/gui-qtx/a"])));
    }

    fn pkg(name: &str, dir: &str, deps: &[&str]) -> Pkg {
        Pkg {
            name: name.into(),
            dir: dir.into(),
            deps: deps.iter().map(|s| s.to_string()).collect(),
        }
    }
    fn fake() -> Vec<Pkg> {
        vec![
            pkg("lento-types", "crates/types", &[]),
            pkg("lento-dsp", "crates/dsp", &["lento-types"]),
            pkg(
                "lento-engine",
                "crates/engine",
                &["lento-dsp", "lento-types"],
            ),
            pkg("lento-cli", "apps/cli", &["lento-engine"]),
            pkg("lento-other", "crates/other", &[]),
            pkg("xtask", "xtask", &[]),
        ]
    }
    fn files(f: &[&str]) -> Vec<String> {
        f.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn maps_file_to_package_and_closes_over_dependents() {
        let p = plan(&files(&["crates/dsp/src/lib.rs"]), &fake());
        assert_eq!(
            p,
            Plan::Packages {
                direct: vec!["lento-dsp".into()],
                dependents: vec!["lento-cli".into(), "lento-engine".into()],
            }
        );
        assert_eq!(
            describe(&p),
            "check --changed: lento-dsp (+ dependents: lento-cli, lento-engine)"
        );
    }

    #[test]
    fn leaf_package_has_no_dependents() {
        let p = plan(
            &files(&["crates/other/tests/a.rs", "apps/cli/src/main.rs"]),
            &fake(),
        );
        assert_eq!(
            p,
            Plan::Packages {
                direct: vec!["lento-cli".into(), "lento-other".into()],
                dependents: vec![],
            }
        );
    }

    #[test]
    fn root_file_falls_back_to_full() {
        for f in [
            "Cargo.lock",
            "Cargo.toml",
            "flake.nix",
            ".config/nextest.toml",
            "xtask/src/main.rs",
        ] {
            let fl = files(&["crates/dsp/src/lib.rs", f]);
            assert_eq!(plan(&fl, &fake()), Plan::Full, "{f}");
        }
    }

    #[test]
    fn docs_only_is_light() {
        let f = files(&["docs/api/dsp.md", "PLAN.md", "crates/dsp/README.md"]);
        assert_eq!(plan(&f, &fake()), Plan::Light);
        assert_eq!(plan(&[], &fake()), Plan::Light);
    }

    #[test]
    fn prefix_must_be_a_directory_boundary() {
        let f = files(&["crates/dsp-extra/src/lib.rs"]);
        assert_eq!(plan(&f, &fake()), Plan::Light);
    }

    #[test]
    fn porcelain_parsing() {
        let t = " M crates/dsp/src/lib.rs\n?? new file.rs\nR  a.rs -> b.rs\n";
        assert_eq!(
            porcelain_paths(t),
            vec!["crates/dsp/src/lib.rs", "new file.rs", "b.rs"]
        );
    }

    #[test]
    fn metadata_parsing() {
        let j = r#"{"packages":[
          {"name":"a","manifest_path":"/w/crates/a/Cargo.toml","dependencies":[]},
          {"name":"b","manifest_path":"/w/apps/b/Cargo.toml","dependencies":[
            {"name":"a","path":"/w/crates/a"},{"name":"serde","path":null}]}],
          "workspace_root":"/w"}"#;
        let pk = packages_from_metadata(&parse_json(j).unwrap(), "/w");
        assert_eq!(
            pk,
            vec![pkg("a", "crates/a", &[]), pkg("b", "apps/b", &["a"])]
        );
    }
}
