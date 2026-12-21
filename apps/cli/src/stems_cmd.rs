// SPDX-License-Identifier: GPL-3.0-or-later
//! `lento stems split|list` and the `render --stems` mix (SPEC-DSP-041). Everything goes
//! through `lento_control::stems`; the CLI never touches the stem crate itself.

use std::io::IsTerminal;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use lento_control::stems::{self as st, Backend, SongStems};
use lento_engine::{Pcm, StemLevel};

use crate::args::{Global, Progress, StemsCmd, StemsDownloadArgs, StemsListArgs, StemsSplitArgs};
use crate::exit::{CliError, Exit};
use crate::signal::INTERRUPTED;

/// Progress is redrawn at least this often (SPEC-DSP-041: at least once a second).
const TICK: Duration = Duration::from_millis(200);

pub fn run(g: &Global, c: &StemsCmd) -> Result<Exit, CliError> {
    match c {
        StemsCmd::Split(a) => split(g, a),
        StemsCmd::List(a) => list(g, a),
        StemsCmd::Download(a) => download(g, a),
        StemsCmd::Models => models(g),
    }
}

/// `--backend` and `--model` as a `Backend`. `fake:N` (N stems) and `fake-slow:N:MS` are for tests and hidden.
pub fn parse_backend(name: Option<&str>, model: Option<&str>) -> Result<Backend, CliError> {
    let m = model.map(str::to_string);
    Ok(match name.unwrap_or("builtin") {
        "builtin" => Backend::Builtin(m.unwrap_or_else(|| st::DEFAULT_MODEL_ID.to_string())),
        "demucs" => Backend::Demucs(m.unwrap_or_default()),
        "audio-separator" => Backend::AudioSeparator(m.unwrap_or_default()),
        other => match other.strip_prefix("fake:").map(str::parse::<usize>) {
            Some(Ok(n)) if n > 0 => Backend::Fake(n),
            // `fake-slow:N:MS`: a fake with a delay per chunk, for the Ctrl-C test.
            _ if other.starts_with("fake-slow:") => {
                let mut it = other["fake-slow:".len()..].split(':');
                match (
                    it.next().and_then(|n| n.parse::<usize>().ok()),
                    it.next().and_then(|m| m.parse::<u64>().ok()),
                ) {
                    (Some(n), Some(ms)) if n > 0 => Backend::FakeSlow(n, ms),
                    _ => {
                        return Err(CliError::Usage(
                            tr!("cli-err-bad-stem-backend", "other" => other),
                        ));
                    }
                }
            }
            _ => {
                return Err(CliError::Usage(
                    tr!("cli-err-unknown-stem-backend", "other" => other),
                ));
            }
        },
    })
}

/// The backends `list` and `render --stems` look at (see `stems::candidates`). Other
/// backends are reached with `--stems-backend`.
pub fn candidates() -> Vec<Backend> {
    st::candidates()
}

fn cache() -> Result<st::Cache, CliError> {
    st::default_cache().ok_or_else(|| CliError::Other(tr!("cli-err-no-stem-cache")))
}

pub fn fast_id(file: &Path) -> Result<String, CliError> {
    lento_session::fast_id(file).map_err(|e| {
        CliError::Usage(tr!("cli-err-cannot-read", "path" => file.display(), "e" => e))
    })
}

/// Decodes the whole file, polling for Ctrl-C.
pub fn decode(file: &Path) -> Result<Pcm, CliError> {
    let (_, job) = lento_engine::start_decode(file)?;
    while !job.is_finished() {
        if INTERRUPTED.load(Ordering::Relaxed) {
            job.cancel();
            return Err(CliError::Render(lento_render::RenderError::Cancelled));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(job.join()?)
}

fn split(g: &Global, a: &StemsSplitArgs) -> Result<Exit, CliError> {
    let cache = cache()?;
    let id = fast_id(&a.file)?;
    crate::signal::install();
    // The backend of the split that is shown, and either a first split or a second pass.
    let (backend, hit, parent) = match a.stem.as_deref() {
        Some(stem) => {
            let mut from = candidates();
            if a.backend.is_some() {
                from = vec![parse_backend(a.backend.as_deref(), None)?];
            }
            let song = from
                .into_iter()
                .find_map(|b| st::cached(&cache, &id, &b).map(|s| (b, s)))
                .ok_or_else(|| {
                    CliError::Usage(tr!("cli-err-no-cached-stems", "path" => a.file.display()))
                })?;
            let model = a.model.clone().unwrap_or_else(|| {
                st::lead_backing_profiles()
                    .first()
                    .map_or_else(String::new, |p| p.model.to_owned())
            });
            let child = Backend::LeadBacking(model);
            let hit = (!a.force && st::has_second_pass(&cache, &id, &song.0, stem, &child))
                .then(|| st::cached(&cache, &id, &song.0))
                .flatten();
            (child, hit, Some((song, stem)))
        }
        None => {
            let backend = parse_backend(a.backend.as_deref(), a.model.as_deref())?;
            let hit = (!a.force)
                .then(|| st::cached(&cache, &id, &backend))
                .flatten();
            (backend, hit, None)
        }
    };
    let stems = if let Some(s) = hit {
        if g.quiet == 0 {
            eprintln!("{}", tr!("cli-stems-cached"));
        }
        s
    } else {
        let job = match &parent {
            Some(((song_backend, song), stem)) => {
                st::start_nested(&cache, &id, song_backend, song, stem, &backend, None)
            }
            None => st::start(&cache, &id, &backend, decode(&a.file)?),
        }
        .map_err(CliError::Other)?;
        let human = !g.json
            && g.quiet == 0
            && match g.progress {
                Progress::Always => true,
                Progress::Auto => std::io::stderr().is_terminal(),
                Progress::Never => false,
            };
        let mut last = Instant::now()
            .checked_sub(TICK)
            .unwrap_or_else(Instant::now);
        while !job.is_finished() {
            if INTERRUPTED.load(Ordering::Relaxed) {
                job.cancel();
                break;
            }
            if human && last.elapsed() >= TICK {
                last = Instant::now();
                eprint!(
                    "\r{}",
                    tr!("cli-splitting", "pct" => format!("{:5.1}", job.progress() * 100.0))
                );
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if human {
            eprintln!();
        }
        let done = job.finish();
        if INTERRUPTED.load(Ordering::Relaxed) {
            return Err(CliError::Render(lento_render::RenderError::Cancelled));
        }
        let (stems, warning) = done.map_err(CliError::Other)?;
        if let (Some(w), 0) = (warning, g.quiet) {
            eprintln!("{}", tr!("cli-warning", "w" => w));
        }
        stems
    };
    let names = stems.names();
    let text = if g.json {
        serde_json::json!({"file": a.file.display().to_string(), "backend": backend.cache_model(), "stems": names}).to_string()
    } else {
        names.join("\n")
    };
    crate::write_stdout(&(text + "\n"))?;
    Ok(Exit::Success)
}

fn list(g: &Global, a: &StemsListArgs) -> Result<Exit, CliError> {
    let cache = cache()?;
    let id = fast_id(&a.file)?;
    let mut backends = candidates();
    if a.backend.is_some() {
        backends.push(parse_backend(a.backend.as_deref(), a.model.as_deref())?);
    }
    let mut found: Vec<(String, Vec<String>)> = backends
        .iter()
        .filter_map(|b| Some((b.cache_model(), st::cached(&cache, &id, b)?.names())))
        .collect();
    // Splits stored under any other model dir (a custom model, another tool) show up too.
    for m in cache.models(&id) {
        if found.iter().all(|(f, _)| *f != m)
            && let Some(s) = cache.load_model(&id, &m)
        {
            found.push((m, s.iter().map(|s| s.name.to_string()).collect()));
        }
    }
    let text = if g.json {
        let v: Vec<_> = found
            .iter()
            .map(|(m, n)| serde_json::json!({"model": m, "stems": n}))
            .collect();
        serde_json::json!({"file": a.file.display().to_string(), "cached": v}).to_string()
    } else if found.is_empty() {
        "none".to_string()
    } else {
        found
            .iter()
            .map(|(m, n)| format!("{m}: {}", n.join(", ")))
            .collect::<Vec<_>>()
            .join("\n")
    };
    crate::write_stdout(&(text + "\n"))?;
    Ok(Exit::Success)
}

fn store() -> Result<st::Models, CliError> {
    st::Models::default_location().ok_or_else(|| CliError::Other(tr!("cli-err-no-model-dir")))
}

fn mb(bytes: u64) -> u64 {
    bytes.div_ceil(1_000_000)
}

/// `lento stems models`: id, size, licence, downloaded.
fn models(g: &Global) -> Result<Exit, CliError> {
    models_in(g, &store()?)
}

fn models_in(g: &Global, store: &st::Models) -> Result<Exit, CliError> {
    let rows: Vec<_> = st::MODELS
        .iter()
        .map(|m| (m, st::model_path(store, m.id).is_some()))
        .collect();
    let text = if g.json {
        let v: Vec<_> = rows
            .iter()
            .map(|(m, d)| {
                serde_json::json!({"id": m.id, "size_mb": mb(m.size), "licence": m.licence,
                    "downloaded": d, "stems": m.stem_names})
            })
            .collect();
        serde_json::json!({"models": v}).to_string()
    } else {
        rows.iter()
            .map(|(m, d)| {
                format!(
                    "{}\t{} MB\t{}\t{}",
                    m.id,
                    mb(m.size),
                    m.licence,
                    if *d { "downloaded" } else { "not downloaded" }
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    crate::write_stdout(&(text + "\n"))?;
    Ok(Exit::Success)
}

/// `lento stems download [MODEL]`: fetch and verify the model; already present: just print it.
fn download(g: &Global, a: &StemsDownloadArgs) -> Result<Exit, CliError> {
    download_in(g, a, store()?)
}

fn download_in(g: &Global, a: &StemsDownloadArgs, store: st::Models) -> Result<Exit, CliError> {
    let id = a.model.as_deref().unwrap_or(st::DEFAULT_MODEL_ID);
    let info = st::MODELS.iter().find(|m| m.id == id).ok_or_else(|| {
        CliError::Usage(tr!(
            "cli-err-unknown-stem-model",
            "id" => id,
            "models" => st::MODELS
                .iter()
                .map(|m| m.id)
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })?;
    let print = |path: &Path| -> Result<Exit, CliError> {
        let text = if g.json {
            serde_json::json!({"model": id, "path": path.display().to_string()}).to_string()
        } else {
            path.display().to_string()
        };
        crate::write_stdout(&(text + "\n"))?;
        Ok(Exit::Success)
    };
    if let Some(p) = st::model_path(&store, id) {
        if g.quiet == 0 {
            eprintln!("{}", tr!("cli-model-downloaded", "id" => id));
        }
        return print(&p);
    }
    crate::signal::install();
    let human = !g.json
        && g.quiet == 0
        && match g.progress {
            Progress::Always => true,
            Progress::Auto => std::io::stderr().is_terminal(),
            Progress::Never => false,
        };
    if g.quiet == 0 {
        eprintln!(
            "{}",
            tr!("cli-downloading", "id" => id, "mb" => mb(info.size), "licence" => info.licence)
        );
    }
    let job = st::ModelDownload::start(store, id).map_err(CliError::Other)?;
    let mut last = Instant::now()
        .checked_sub(TICK)
        .unwrap_or_else(Instant::now);
    while !job.is_finished() {
        if INTERRUPTED.load(Ordering::Relaxed) {
            job.cancel();
            break;
        }
        if human && last.elapsed() >= TICK {
            last = Instant::now();
            eprint!(
                "\r{}",
                tr!("cli-download-pct", "pct" => format!("{:5.1}", job.progress() * 100.0))
            );
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if human {
        eprintln!();
    }
    let done = job.finish();
    if INTERRUPTED.load(Ordering::Relaxed) {
        return Err(CliError::Render(lento_render::RenderError::Cancelled));
    }
    print(&done.map_err(CliError::Other)?)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    Mute,
    Solo,
    Gain(f32),
}

/// One `--stems` entry's level: `off`/`mute`, `solo`, `0dB` or `±N dB`.
pub fn parse_level(v: &str) -> Result<Change, String> {
    let l = v.trim().to_ascii_lowercase();
    match l.as_str() {
        "off" | "mute" => Ok(Change::Mute),
        "solo" => Ok(Change::Solo),
        _ => l
            .strip_suffix("db")
            .and_then(|n| n.trim().parse::<f32>().ok())
            .filter(|n| n.is_finite())
            .map(Change::Gain)
            .ok_or_else(|| format!("bad stem level '{v}': use off, solo or a gain like -6dB")),
    }
}

/// Applies `spec` ("bass=off,drums=-6dB") on top of `levels` (one per name, in order).
/// Names match case-insensitively; an unknown name lists the available ones.
pub fn apply_spec(
    spec: &str,
    names: &[String],
    mut levels: Vec<StemLevel>,
) -> Result<Vec<StemLevel>, CliError> {
    for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (name, value) = part
            .split_once('=')
            .ok_or_else(|| CliError::Usage(tr!("cli-err-bad-stems-entry", "part" => part)))?;
        let i = names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| {
                CliError::Usage(tr!(
                    "cli-err-unknown-stem",
                    "name" => name.trim(),
                    "names" => names.join(", ")
                ))
            })?;
        let l = &mut levels[i];
        match parse_level(value).map_err(CliError::Usage)? {
            Change::Mute => l.mute = true,
            Change::Solo => l.solo = true,
            Change::Gain(db) => {
                l.gain_db = db;
                l.mute = false;
            }
        }
    }
    Ok(levels)
}

/// `render --stems`: the cached stems of `file` mixed per the flag, as the song to export.
/// The session's saved stem mix is the starting point, the flag changes it.
pub fn mixed_song(
    file: &Path,
    spec: &str,
    backend: Option<&str>,
    model: Option<&str>,
    session: Option<&lento_session::Session>,
) -> Result<Pcm, CliError> {
    let cache = cache()?;
    let id = fast_id(file)?;
    let stems: SongStems = match backend {
        Some(_) => st::cached(&cache, &id, &parse_backend(backend, model)?),
        None => candidates().iter().find_map(|b| st::cached(&cache, &id, b)),
    }
    .ok_or_else(|| CliError::Usage(tr!("cli-err-no-cached-stems", "path" => file.display())))?;
    let names = stems.names();
    let base = names
        .iter()
        .map(|n| {
            session
                .and_then(|s| s.stems.get(n))
                .map_or_else(StemLevel::default, |s| StemLevel {
                    gain_db: s.gain_db,
                    mute: s.mute,
                    solo: s.solo,
                })
        })
        .collect();
    let levels = apply_spec(spec, &names, base)?;
    let tracks = stems.tracks().map_err(CliError::Other)?;
    Ok(lento_render::mix_stems(tracks.pcm(), &levels)?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn levels_parse() {
        assert_eq!(parse_level("OFF"), Ok(Change::Mute));
        assert_eq!(parse_level("mute"), Ok(Change::Mute));
        assert_eq!(parse_level("Solo"), Ok(Change::Solo));
        assert_eq!(parse_level("-6dB"), Ok(Change::Gain(-6.0)));
        assert_eq!(parse_level("+3 db"), Ok(Change::Gain(3.0)));
        assert_eq!(parse_level("0dB"), Ok(Change::Gain(0.0)));
        assert!(parse_level("loud").is_err());
        assert!(parse_level("infdB").is_err());
        assert!(parse_level("-inf dB").is_err());
        // Above +6 dB parses; the mixer clamps it to +6 dB.
        assert_eq!(parse_level("+12dB"), Ok(Change::Gain(12.0)));
    }

    #[test]
    fn spec_last_entry_wins_and_needs_an_equals_sign() {
        let names: Vec<String> = ["bass", "drums"].map(String::from).to_vec();
        let l = apply_spec("bass=off,,bass=-6dB", &names, vec![StemLevel::default(); 2]).unwrap();
        assert!(!l[0].mute && l[0].gain_db == -6.0, "{l:?}");
        assert!(apply_spec("bass", &names, vec![StemLevel::default(); 2]).is_err());
    }

    /// M7-03 AC4: `--stems` takes nested names (`vocals/lead`, ADR 0011).
    #[test]
    fn spec_accepts_nested_stem_names() {
        let names: Vec<String> = ["vocals", "vocals/lead", "vocals/backing", "drums"]
            .map(String::from)
            .to_vec();
        let l = apply_spec(
            "vocals/lead=solo, Vocals/Backing=-6dB,vocals=off",
            &names,
            vec![StemLevel::default(); 4],
        )
        .unwrap();
        assert!(l[1].solo && !l[1].mute);
        assert!(l[2].gain_db == -6.0 && !l[2].mute);
        assert!(l[0].mute && !l[3].mute && !l[3].solo);
        let e = apply_spec("vocals/choir=off", &names, vec![StemLevel::default(); 4]).unwrap_err();
        assert!(e.to_string().contains("vocals/lead"), "{e}");
    }

    #[test]
    fn spec_applies_by_name_and_rejects_unknown() {
        let names: Vec<String> = ["bass", "drums"].map(String::from).to_vec();
        let l = apply_spec(
            "BASS=off, drums=-6dB",
            &names,
            vec![StemLevel::default(); 2],
        )
        .unwrap();
        assert!(l[0].mute && l[1].gain_db == -6.0);
        let e = apply_spec("guitar=off", &names, vec![StemLevel::default(); 2]).unwrap_err();
        assert!(e.to_string().contains("bass, drums"), "{e}");
    }
}
