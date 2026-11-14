// SPDX-License-Identifier: GPL-3.0-or-later
//! Drawing: the ratatui player screen (SPEC-CLI-012 AC1), the `--no-tui` status
//! line, and the terminal guard.

use std::io::{self, Stdout, Write};

use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Frame, Terminal,
    backend::{Backend, CrosstermBackend},
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};
use slowdown_engine::{DecodeJob, Peaks, PlayState};

use super::actions::{HELP, View};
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

fn tempo_text(v: &View) -> String {
    match v.aux.grid {
        Some(g) => format!("{:.1} bpm snap {}", g.bpm(), super::actions::snap_text(v)),
        None => "no tempo".into(),
    }
}

fn pitch_text(v: &View) -> String {
    format!("{:+.2} st", f64::from(v.pitch.total_cents()) / 100.0)
}

/// The message line: the prompt being typed, else the last message.
fn msg_text(v: &View) -> String {
    match &v.aux.prompt {
        Some(p) => format!("{}: {}_", p.kind.label(), p.buf),
        None => v.msg.clone(),
    }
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
    if v.aux.pr.running() {
        s.push_str("  ");
        s.push_str(&v.trainer_text());
    }
    let m = if v.aux.help {
        "keys: see the full screen (without --no-tui) for ?".to_owned()
    } else {
        msg_text(v)
    };
    if !m.is_empty() {
        s.push_str("  | ");
        s.push_str(&m);
    }
    s
}

/// Bar glyphs, one eighth of a cell each.
const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Column of a time in a row of `w` cells.
fn col_of(t: f64, dur: f64, w: usize) -> usize {
    if dur <= 0.0 || w == 0 {
        return 0;
    }
    ((t / dur).clamp(0.0, 1.0) * (w - 1) as f64).round() as usize
}

/// One line carrying `marks` (column, char); later marks win.
fn mark_line(w: usize, marks: &[(usize, char)], style: Style) -> Line<'static> {
    let mut cells = vec![' '; w];
    for &(c, ch) in marks {
        if let Some(x) = cells.get_mut(c) {
            *x = ch;
        }
    }
    Line::styled(cells.into_iter().collect::<String>(), style)
}

/// The waveform rows (bottom-aligned bars), the loop region tinted, the playhead highlighted.
fn wave_lines(peaks: &Peaks, w: usize, h: usize, v: &View) -> Vec<Line<'static>> {
    let cols = peaks.resample(w);
    let levels = h * 8;
    let amp: Vec<usize> = cols
        .bins()
        .iter()
        .map(|&(lo, hi)| (lo.abs().max(hi.abs()).min(1.0) * levels as f32).ceil() as usize)
        .collect();
    let head = col_of(v.pos, v.duration, w);
    let region = v.region.map(|r| {
        (
            col_of(r.a().secs(), v.duration, w),
            col_of(r.b().secs(), v.duration, w),
        )
    });
    (0..h)
        .map(|row| {
            let below = (h - 1 - row) * 8;
            let spans: Vec<Span> = (0..w)
                .map(|c| {
                    let fill = amp.get(c).map_or(0, |a| a.saturating_sub(below).min(8));
                    let mut st = Style::new();
                    if region.is_some_and(|(a, b)| (a..=b).contains(&c)) {
                        st = st.fg(Color::Cyan);
                    }
                    if c == head {
                        st = Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD);
                        if fill == 0 {
                            return Span::styled("│", st);
                        }
                    }
                    let ch = if fill == 0 { ' ' } else { BARS[fill - 1] };
                    Span::styled(ch.to_string(), st)
                })
                .collect();
            Line::from(spans)
        })
        .collect()
}

/// Draws the player screen: title, overview, status lines (80x24 is the target; it degrades
/// down to about 40x10).
pub fn render(f: &mut Frame, title: &str, v: &View, peaks: &Peaks) {
    let area = f.area();
    let w = usize::from(area.width);
    let [head, bracket, wave, markers, info, msg] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(2),
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .areas(area);
    let bold = Style::new().add_modifier(Modifier::BOLD);
    f.render_widget(
        Line::from(vec![
            Span::styled(title.to_owned(), bold),
            Span::raw(format!("  [{}]", state_name(v.state))),
        ]),
        head,
    );
    let dur = v.duration;
    let mut br = Vec::new();
    if let Some(r) = v.region {
        br.push((col_of(r.a().secs(), dur, w), '['));
        br.push((col_of(r.b().secs(), dur, w), ']'));
    } else {
        br.extend(v.a.map(|a| (col_of(a, dur, w), '[')));
        br.extend(v.b.map(|b| (col_of(b, dur, w), ']')));
    }
    f.render_widget(mark_line(w, &br, Style::new().fg(Color::Cyan)), bracket);
    let lines = wave_lines(peaks, w, usize::from(wave.height), v);
    f.render_widget(Paragraph::new(lines), wave);
    // Marker ticks carry their number (time order, the digit that jumps to them), `^` beyond nine.
    let mut times: Vec<f64> = v.session.markers.iter().map(|m| m.t).collect();
    times.sort_by(f64::total_cmp);
    let ticks: Vec<_> = times
        .iter()
        .enumerate()
        .map(|(i, &t)| {
            let ch = u32::try_from(i + 1)
                .ok()
                .and_then(|n| char::from_digit(n, 10))
                .filter(|_| i < 9)
                .unwrap_or('^');
            (col_of(t, dur, w), ch)
        })
        .collect();
    f.render_widget(
        mark_line(w, &ticks, Style::new().fg(Color::Magenta)),
        markers,
    );
    let text = format!(
        "{} / {}  {}\nspeed {:.1}%  pitch {}  {}\n{}  {}  cpu --",
        fmt_time(v.pos),
        fmt_time(v.duration),
        v.trainer_text(),
        v.speed.percent(),
        pitch_text(v),
        tempo_text(v),
        loop_text(v),
        v.practice_text(),
    );
    f.render_widget(Paragraph::new(text), info);
    f.render_widget(Line::raw(msg_text(v)), msg);
    if v.aux.help {
        f.render_widget(Clear, area);
        f.render_widget(
            Paragraph::new(HELP.join("\n")).wrap(Wrap { trim: false }),
            area,
        );
    }
}

/// Peaks of the song, computed once from our own decode when it finishes (the engine's copy
/// is not exposed to front ends). The copy and the compute run on a helper thread, so a long
/// song never stalls the UI loop.
pub struct PeakSource {
    job: Option<DecodeJob>,
    rx: Option<std::sync::mpsc::Receiver<Peaks>>,
    fine: Peaks,
}

impl PeakSource {
    pub fn open(path: &std::path::Path) -> Self {
        let job = slowdown_engine::start_decode(path).ok().map(|(_, j)| j);
        Self {
            job,
            rx: None,
            fine: Peaks::default(),
        }
    }

    /// Polls the decode; once it is complete, hands it to a thread that computes the
    /// overview, and picks the result up on a later poll. A failed decode stays blank.
    pub fn poll(&mut self) -> &Peaks {
        if self.job.as_ref().is_some_and(DecodeJob::is_finished) {
            if let Some(job) = self.job.take() {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    if let Ok(pcm) = job.join() {
                        let ch = usize::from(pcm.channels());
                        let _ = tx.send(Peaks::compute(&pcm.to_interleaved(), ch, 2048));
                    }
                });
                self.rx = Some(rx);
            }
        }
        if let Some(p) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            (self.fine, self.rx) = (p, None);
        }
        &self.fine
    }
}

pub struct TuiScreen<B: Backend> {
    pub(super) term: Terminal<B>,
    title: String,
    peaks: PeakSource,
}

impl<B: Backend> TuiScreen<B> {
    pub fn new(term: Terminal<B>, title: String, peaks: PeakSource) -> Self {
        Self { term, title, peaks }
    }
}

impl TuiScreen<CrosstermBackend<Stdout>> {
    pub fn stdout(title: String, peaks: PeakSource) -> io::Result<Self> {
        let term = Terminal::new(CrosstermBackend::new(io::stdout()))?;
        Ok(Self::new(term, title, peaks))
    }
}

impl<B: Backend> Screen for TuiScreen<B> {
    fn draw(&mut self, v: &View) -> Result<(), CliError> {
        let peaks = self.peaks.poll();
        self.term
            .draw(|f| render(f, &self.title, v, peaks))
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
        if alt_screen && let Err(e) = execute!(io::stdout(), EnterAlternateScreen) {
            let _ = disable_raw_mode();
            return Err(e);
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
