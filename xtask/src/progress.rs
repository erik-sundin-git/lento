// SPDX-License-Identifier: GPL-3.0-or-later
//! Progress file for `scripts/watch`: one line per running `cargo xtask`, rewritten at most
//! every 10 s and at each step start/end. Path: `$LENTO_PROGRESS_DIR/<name>.txt`, else
//! `$XDG_RUNTIME_DIR/lento-progress/<name>.txt`
//! (fallback `/tmp/lento-progress-$USER/`); `<name>` is the worktree directory name or
//! `LENTO_PROGRESS_NAME`. Best effort: write errors are ignored.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    label: String,
    crates: u32,
    done: u32,
    total: u32,
    failed: u32,
    last_write: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    label: String::new(),
    crates: 0,
    done: 0,
    total: 0,
    failed: 0,
    last_write: None,
});
static START: OnceLock<Instant> = OnceLock::new();

/// What one output line says about progress.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Crate,
    Total(u32),
    Test { done: u32, total: u32, failed: bool },
}

/// Parse one line of cargo or nextest output.
pub fn parse_line(line: &str) -> Option<Event> {
    let t = line.trim_start();
    if t.starts_with("Compiling ") || t.starts_with("Checking ") {
        return Some(Event::Crate);
    }
    if let Some(rest) = t.strip_prefix("Starting ") {
        let n: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if rest[n.len()..].starts_with(" test") {
            return n.parse().ok().map(Event::Total);
        }
    }
    // `PASS [ 0.1s] ( 3/120) crate::bin test`: the counter is the first `(n/m)`.
    let first = t.split_whitespace().next()?;
    let status = matches!(first, "PASS" | "FAIL" | "TIMEOUT" | "LEAK") || first.starts_with("SIG");
    if !status {
        return None;
    }
    let open = t.find('(')?;
    let close = t[open..].find(')')? + open;
    let (a, b) = t[open + 1..close].split_once('/')?;
    let (done, total) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    Some(Event::Test {
        done,
        total,
        failed: first != "PASS" && first != "LEAK",
    })
}

/// Shorten a command to a step label: `nextest`, `clippy`, `mp3 test`.
pub fn short_label(args: &[&str]) -> String {
    let sub = args.get(1).copied().unwrap_or(args[0]);
    if args.contains(&"mp3") {
        format!("mp3 {sub}")
    } else {
        sub.to_string()
    }
}

fn path() -> PathBuf {
    let dir = match (
        std::env::var_os("LENTO_PROGRESS_DIR"),
        std::env::var_os("XDG_RUNTIME_DIR"),
    ) {
        (Some(d), _) if !d.is_empty() => PathBuf::from(d),
        (_, Some(d)) if !d.is_empty() => PathBuf::from(d).join("lento-progress"),
        _ => PathBuf::from(format!(
            "/tmp/lento-progress-{}",
            std::env::var("USER").unwrap_or_default()
        )),
    };
    let name = std::env::var("LENTO_PROGRESS_NAME").unwrap_or_else(|_| {
        crate::root()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "lento".into())
    });
    dir.join(format!("{name}.txt"))
}

fn name() -> String {
    path()
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn write(text: &str) {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, format!("{text}\n")).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

fn elapsed() -> String {
    let s = START.get_or_init(Instant::now).elapsed().as_secs();
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn format_line(name: &str, s: &State, elapsed: &str) -> String {
    let mut parts = vec![name.to_string(), s.label.clone()];
    if s.crates > 0 {
        parts.push(format!("compiled {} crates", s.crates));
    }
    if s.total > 0 {
        parts.push(format!("tests {}/{}", s.done, s.total));
    }
    if s.failed > 0 {
        parts.push(format!("failed {}", s.failed));
    }
    parts.push(elapsed.to_string());
    parts.join(" | ")
}

fn flush(s: &mut State) {
    s.last_write = Some(Instant::now());
    write(&format_line(&name(), s, &elapsed()));
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A step starts: reset the per-step counters and write at once.
pub fn step_start(label: &str) {
    START.get_or_init(Instant::now);
    let mut s = lock();
    *s = State {
        label: label.to_string(),
        ..State::default()
    };
    flush(&mut s);
}

/// Feed one output line; writes if the last write is 10 s old.
pub fn feed(line: &str) {
    let mut s = lock();
    match parse_line(line) {
        Some(Event::Crate) => s.crates += 1,
        Some(Event::Total(n)) => s.total = n,
        Some(Event::Test {
            done,
            total,
            failed,
        }) => {
            s.done = done;
            s.total = total;
            s.failed += u32::from(failed);
        }
        None => {}
    }
    tick_locked(&mut s);
}

/// Periodic refresh while a step is silent.
pub fn tick() {
    tick_locked(&mut lock());
}

fn tick_locked(s: &mut State) {
    if s.last_write
        .is_none_or(|t| t.elapsed() >= Duration::from_secs(10))
    {
        flush(s);
    }
}

/// Step end: write the final counters.
pub fn step_end() {
    flush(&mut lock());
}

/// End of a `check`: all green, or the failed step.
pub fn finish(result: &Result<(), String>) {
    let s = lock();
    let verdict = match result {
        Ok(()) => "done: all green".to_string(),
        Err(_) => format!("done: FAILED {}", s.label),
    };
    write(&format!("{} | {verdict} | {}", name(), elapsed()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_lines() {
        assert_eq!(
            parse_line("   Compiling lento-dsp v0.1.0 (/x)"),
            Some(Event::Crate)
        );
        assert_eq!(parse_line("    Checking serde v1.0.0"), Some(Event::Crate));
        assert_eq!(parse_line("warning: unused"), None);
    }

    #[test]
    fn nextest_lines() {
        assert_eq!(
            parse_line("     Starting 412 tests across 31 binaries (2 skipped)"),
            Some(Event::Total(412))
        );
        assert_eq!(
            parse_line("        PASS [   0.012s] (  7/412) lento-dsp tests::a"),
            Some(Event::Test {
                done: 7,
                total: 412,
                failed: false
            })
        );
        assert_eq!(
            parse_line("        FAIL [   0.5s] ( 99/412) lento-dsp tests::b"),
            Some(Event::Test {
                done: 99,
                total: 412,
                failed: true
            })
        );
        // Not a status line.
        assert_eq!(parse_line("  note (1/2) something"), None);
    }

    #[test]
    fn labels_and_lines() {
        assert_eq!(short_label(&["cargo", "nextest", "run"]), "nextest");
        assert_eq!(
            short_label(&["cargo", "test", "-p", "x", "--features", "mp3"]),
            "mp3 test"
        );
        let s = State {
            label: "nextest".into(),
            crates: 3,
            done: 5,
            total: 10,
            failed: 1,
            last_write: None,
        };
        assert_eq!(
            format_line("wt", &s, "01:05"),
            "wt | nextest | compiled 3 crates | tests 5/10 | failed 1 | 01:05"
        );
    }
}
