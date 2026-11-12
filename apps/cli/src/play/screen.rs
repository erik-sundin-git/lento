// SPDX-License-Identifier: GPL-3.0-or-later
//! Drawing: a minimal ratatui frame (the full layout is M2-09b), the `--no-tui` status
//! line, and the terminal guard.

use std::io::{self, Stdout, Write};

use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Frame, Terminal, backend::Backend, backend::CrosstermBackend, widgets::Paragraph};
use slowdown_engine::PlayState;

use super::actions::View;
use super::fmt_time;
use crate::exit::CliError;

pub trait Screen {
    fn draw(&mut self, v: &View) -> Result<(), CliError>;
}

fn term_err(e: impl std::fmt::Display) -> CliError {
    CliError::Other(format!("terminal: {e}"))
}

fn state_name(s: PlayState) -> &'static str {
    match s {
        PlayState::Playing => "playing",
        PlayState::Paused => "paused",
        PlayState::Ready => "stopped",
        _ => "loading",
    }
}

fn loop_text(v: &View) -> String {
    match v.region {
        Some(r) => format!(
            "loop {}-{} {}",
            fmt_time(r.a().secs()),
            fmt_time(r.b().secs()),
            if v.looping { "on" } else { "off" }
        ),
        None => "no loop".into(),
    }
}

fn pitch_text(v: &View) -> String {
    format!("{:+.2} st", f64::from(v.pitch.total_cents()) / 100.0)
}

/// The single `--no-tui` status line.
pub fn status_line(v: &View) -> String {
    let mut s = format!(
        "{} {}/{}  {:.1}%  {}  {}",
        state_name(v.state),
        fmt_time(v.pos),
        fmt_time(v.duration),
        v.speed.percent(),
        pitch_text(v),
        loop_text(v)
    );
    if !v.msg.is_empty() {
        s.push_str("  | ");
        s.push_str(&v.msg);
    }
    s
}

/// Draws the minimal frame: title, time, speed/pitch/loop, message.
pub fn render(f: &mut Frame, title: &str, v: &View) {
    let text = format!(
        "{title}\n{} / {}  [{}]\nspeed {:.1}%  pitch {}  {}\n{}",
        fmt_time(v.pos),
        fmt_time(v.duration),
        state_name(v.state),
        v.speed.percent(),
        pitch_text(v),
        loop_text(v),
        v.msg
    );
    f.render_widget(Paragraph::new(text), f.area());
}

pub struct TuiScreen<B: Backend> {
    term: Terminal<B>,
    title: String,
}

impl TuiScreen<CrosstermBackend<Stdout>> {
    pub fn stdout(title: String) -> io::Result<Self> {
        Ok(Self {
            term: Terminal::new(CrosstermBackend::new(io::stdout()))?,
            title,
        })
    }
}

impl<B: Backend> TuiScreen<B> {
    #[cfg(test)]
    pub fn with(term: Terminal<B>, title: String) -> Self {
        Self { term, title }
    }
    #[cfg(test)]
    pub fn terminal(&self) -> &Terminal<B> {
        &self.term
    }
}

impl<B: Backend> Screen for TuiScreen<B> {
    fn draw(&mut self, v: &View) -> Result<(), CliError> {
        self.term
            .draw(|f| render(f, &self.title, v))
            .map(|_| ())
            .map_err(term_err)
    }
}

/// `--no-tui`: one line on stderr, updated in place.
pub struct LineScreen<W: Write> {
    out: W,
    last: String,
}

impl<W: Write> LineScreen<W> {
    pub fn new(out: W) -> Self {
        Self {
            out,
            last: String::new(),
        }
    }
    pub fn finish(&mut self) {
        let _ = writeln!(self.out);
    }
}

impl<W: Write> Screen for LineScreen<W> {
    fn draw(&mut self, v: &View) -> Result<(), CliError> {
        let line = status_line(v);
        if line != self.last {
            write!(self.out, "\r\x1b[K{line}")
                .and_then(|()| self.out.flush())
                .map_err(term_err)?;
            self.last = line;
        }
        Ok(())
    }
}

/// Raw mode (and the alternate screen for the TUI). Restored on drop, also while unwinding
/// from a panic, and by a panic hook so the message is not printed into raw mode.
pub struct Guard(bool);

impl Guard {
    pub fn new(alt_screen: bool) -> io::Result<Self> {
        enable_raw_mode()?;
        if alt_screen {
            execute!(io::stdout(), EnterAlternateScreen)?;
        }
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore(alt_screen);
            prev(info);
        }));
        Ok(Guard(alt_screen))
    }
}

fn restore(alt_screen: bool) {
    if alt_screen {
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
    let _ = disable_raw_mode();
}

impl Drop for Guard {
    fn drop(&mut self) {
        restore(self.0);
    }
}
