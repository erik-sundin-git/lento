// SPDX-License-Identifier: GPL-3.0-or-later
//! `lento batch` (SPEC-CLI-020, SPEC-EXP-030): many inputs, one set of flags, `-j` parallel
//! jobs. One failing file never stops the others (AC3); each file's own session supplies its
//! named loops and markers (AC4); `--speed 60,70` gives one output per speed (AC5).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;

use crate::args::{BatchArgs, Global, Progress, RenderArgs};
use crate::exit::{CliError, Exit};
use crate::render::{self, Events};
use crate::signal::INTERRUPTED;

/// What happened to one input.
enum Outcome {
    Done(Vec<PathBuf>),
    Failed {
        code: u8,
        message: String,
    },
    /// The batch was interrupted before or while this file ran.
    Cancelled,
}

pub fn run(g: &Global, b: &BatchArgs, cfg: &lento_config::Config) -> Result<Exit, CliError> {
    if g.session.is_some() {
        return Err(CliError::Usage(
            "--session names one session: batch uses each file's own".into(),
        ));
    }
    render::check_flags(&RenderArgs::from(b), cfg)?;
    let inputs = expand_all(&b.inputs)?;
    check_names(b, &inputs)?;
    std::fs::create_dir_all(&b.out_dir).map_err(|e| CliError::Output(e.to_string()))?;
    crate::signal::install();
    if g.quiet == 0 {
        eprintln!("{}", tr!("cli-batch-starting", "total" => inputs.len()));
    }

    let jobs = b
        .jobs
        .map(usize::from)
        .or_else(|| std::thread::available_parallelism().ok().map(Into::into))
        .unwrap_or(1)
        .clamp(1, inputs.len().max(1));
    // Workers print nothing but a line per finished file: no bars, no events of their own.
    let quiet = Global {
        progress: Progress::Never,
        json: false,
        ..g.clone()
    };
    let events = Events {
        json: false,
        stderr: true,
        progress: false,
    };
    let results: Vec<Mutex<Option<Outcome>>> = inputs.iter().map(|_| Mutex::new(None)).collect();
    let (next, finished) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| {
                while !INTERRUPTED.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(input) = inputs.get(i) else { break };
                    // A panic in one file is that file's failure (SPEC-EXP-030 AC3).
                    let run =
                        std::panic::AssertUnwindSafe(|| one(&quiet, b, cfg, &events, input, i + 1));
                    let out = std::panic::catch_unwind(run).unwrap_or_else(|p| {
                        let m = p
                            .downcast_ref::<&str>()
                            .map(ToString::to_string)
                            .or_else(|| p.downcast_ref::<String>().cloned())
                            .unwrap_or_else(|| "internal error".into());
                        Outcome::Failed {
                            code: Exit::Failure.code(),
                            message: format!("internal error: {m}"),
                        }
                    });
                    let n = finished.fetch_add(1, Ordering::Relaxed) + 1;
                    if g.quiet == 0 && !matches!(g.progress, Progress::Never) {
                        eprintln!("[{n}/{}] {}", inputs.len(), line(input, &out));
                    }
                    *results[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(out);
                }
            });
        }
    });
    let outcomes: Vec<Outcome> = results
        .into_iter()
        .map(|m| {
            m.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or(Outcome::Cancelled)
        })
        .collect();
    summary(g, &inputs, &outcomes)
}

/// Renders one input into the output directory.
fn one(
    g: &Global,
    b: &BatchArgs,
    cfg: &lento_config::Config,
    events: &Events,
    input: &Path,
    n: usize,
) -> Outcome {
    if INTERRUPTED.load(Ordering::Relaxed) {
        return Outcome::Cancelled;
    }
    let mut r = RenderArgs::from(b);
    r.input = input.to_path_buf();
    r.output = Some(b.out_dir.clone());
    r.name_index = n;
    match render::render(g, &r, cfg, events, false) {
        Ok(paths) => Outcome::Done(paths),
        Err(CliError::Render(lento_render::RenderError::Cancelled)) => Outcome::Cancelled,
        Err(e) => Outcome::Failed {
            code: e.exit().code(),
            message: e.to_string(),
        },
    }
}

fn line(input: &Path, o: &Outcome) -> String {
    let name = input.display();
    match o {
        Outcome::Done(p) if p.len() == 1 => tr!("cli-batch-ok-one", "name" => name),
        Outcome::Done(p) => tr!("cli-batch-ok", "name" => name, "n" => p.len()),
        Outcome::Failed { message, .. } => {
            tr!("cli-batch-failed", "name" => name, "message" => message)
        }
        Outcome::Cancelled => tr!("cli-batch-cancelled", "name" => name),
    }
}

/// The summary (SPEC-EXP-030 AC3): failures by name; exit 8 on any, 130 if interrupted.
fn summary(g: &Global, inputs: &[PathBuf], outcomes: &[Outcome]) -> Result<Exit, CliError> {
    let count = |f: fn(&Outcome) -> bool| outcomes.iter().filter(|o| f(o)).count();
    let ok = count(|o| matches!(o, Outcome::Done(_)));
    let failed = count(|o| matches!(o, Outcome::Failed { .. }));
    let cancelled = count(|o| matches!(o, Outcome::Cancelled));
    if g.json {
        let files: Vec<_> = inputs
            .iter()
            .zip(outcomes)
            .map(|(i, o)| match o {
                Outcome::Done(p) => json!({"input": i, "status": "ok", "outputs": p}),
                Outcome::Failed { code, message } => {
                    json!({"input": i, "status": "failed", "code": code, "message": message})
                }
                Outcome::Cancelled => json!({"input": i, "status": "cancelled"}),
            })
            .collect();
        let doc = json!({"schema": 1, "total": inputs.len(), "ok": ok, "failed": failed,
            "cancelled": cancelled, "files": files});
        crate::write_stdout(&(doc.to_string() + "\n"))?;
    }
    if g.quiet == 0 || failed > 0 {
        let extra = if cancelled > 0 {
            tr!("cli-batch-extra-cancelled", "n" => cancelled)
        } else {
            String::new()
        };
        eprintln!(
            "{}",
            tr!("cli-batch-summary", "ok" => ok, "total" => inputs.len(), "failed" => failed, "extra" => extra)
        );
        for (i, o) in inputs.iter().zip(outcomes) {
            if let Outcome::Failed { message, .. } = o {
                eprintln!(
                    "{}",
                    tr!("cli-batch-fail-line", "name" => i.display(), "message" => message)
                );
            }
        }
    }
    Ok(if INTERRUPTED.load(Ordering::Relaxed) {
        Exit::Interrupted
    } else if failed > 0 {
        Exit::BatchPartial
    } else {
        Exit::Success
    })
}

/// Two inputs with the same file stem would write the same output name.
fn check_names(b: &BatchArgs, inputs: &[PathBuf]) -> Result<(), CliError> {
    if b.name_template
        .as_deref()
        .is_some_and(|t| t.contains("{n}"))
    {
        return Ok(());
    }
    let mut seen = std::collections::HashSet::new();
    for p in inputs {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase());
        if !seen.insert(stem) {
            return Err(CliError::Usage(format!(
                "{} has the same name as another input: add {{n}} to --name-template",
                p.display()
            )));
        }
    }
    Ok(())
}

/// Every input argument: a file name as is, or a pattern with `*` / `?` in its last part.
fn expand_all(args: &[String]) -> Result<Vec<PathBuf>, CliError> {
    let mut all: Vec<PathBuf> = Vec::new();
    for a in args {
        for p in expand(a)? {
            if !all.contains(&p) {
                all.push(p);
            }
        }
    }
    Ok(all)
}

fn expand(arg: &str) -> Result<Vec<PathBuf>, CliError> {
    let path = Path::new(arg);
    let wild = |s: &str| s.contains(['*', '?']);
    let (dir, pat) = (
        path.parent().filter(|d| !d.as_os_str().is_empty()),
        path.file_name().map(|n| n.to_string_lossy().into_owned()),
    );
    let Some(pat) = pat.filter(|p| wild(p)) else {
        if wild(arg) {
            return Err(CliError::Usage(format!(
                "{arg:?}: wildcards work in the file name only, not in directories"
            )));
        }
        return Ok(vec![path.to_path_buf()]);
    };
    if dir.is_some_and(|d| wild(&d.to_string_lossy())) {
        return Err(CliError::Usage(format!(
            "{arg:?}: wildcards work in the file name only, not in directories"
        )));
    }
    let pat: Vec<char> = pat.chars().collect();
    let read = std::fs::read_dir(dir.unwrap_or(Path::new(".")))
        .map_err(|e| CliError::Usage(format!("{arg:?}: {e}")))?;
    let mut found: Vec<PathBuf> = read
        .filter_map(Result::ok)
        .filter(|e| e.path().is_file())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            !name.starts_with('.') && matches(&pat, &name.chars().collect::<Vec<_>>())
        })
        .map(|e| dir.map_or_else(|| PathBuf::from(e.file_name()), |d| d.join(e.file_name())))
        .collect();
    if found.is_empty() {
        return Err(CliError::Usage(format!("{arg:?} matches no files")));
    }
    found.sort();
    Ok(found)
}

/// `*` (any run) and `?` (one character) against `s`.
fn matches(pat: &[char], s: &[char]) -> bool {
    match pat.split_first() {
        None => s.is_empty(),
        Some(('*', rest)) => (0..=s.len()).any(|i| matches(rest, &s[i..])),
        Some((&c, rest)) => s
            .split_first()
            .is_some_and(|(&h, tail)| (c == '?' || c == h) && matches(rest, tail)),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn m(p: &str, s: &str) -> bool {
        matches(
            &p.chars().collect::<Vec<_>>(),
            &s.chars().collect::<Vec<_>>(),
        )
    }

    #[test]
    fn wildcards_match_like_a_shell_in_one_name() {
        assert!(m("*.wav", "a.wav") && m("*.wav", ".wav") && m("t?.wav", "t1.wav"));
        assert!(m("a*b*c", "a-b-c") && m("*", "") && !m("*.wav", "a.flac"));
        assert!(!m("t?.wav", "t.wav") && !m("t?.wav", "t12.wav"));
    }

    #[test]
    fn a_plain_name_is_kept_even_when_missing_and_dir_wildcards_are_refused() {
        assert_eq!(expand("nope/x.wav").unwrap(), [PathBuf::from("nope/x.wav")]);
        assert!(matches!(expand("*/x.wav"), Err(CliError::Usage(_))));
        assert!(matches!(
            expand("/nonexistent-dir/*.wav"),
            Err(CliError::Usage(_))
        ));
    }
}
