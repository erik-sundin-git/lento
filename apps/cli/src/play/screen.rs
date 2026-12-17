// SPDX-License-Identifier: GPL-3.0-or-later
//! Drawing: the ratatui player screen (SPEC-CLI-012 AC1), the `--no-tui` status
//! line, and the terminal guard.

use std::io::{self, Stdout, Write};

use crossterm::{
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use lento_engine::{Engine, Pcm, PlayState};
use ratatui::{
    Frame, Terminal,
    backend::{Backend, CrosstermBackend},
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

use super::fmt_time;
use crate::exit::CliError;
use lento_control::{HELP, HelpRow, View, WaveSource};

pub trait Screen {
    fn draw(&mut self, v: &View) -> Result<(), CliError>;
}

fn term_err(e: impl std::fmt::Display) -> CliError {
    CliError::Other(tr!("cli-err-terminal", "e" => e))
}

fn state_name(s: PlayState) -> String {
    match s {
        PlayState::Playing => tr!("tui-state-playing"),
        PlayState::Paused => tr!("tui-state-paused"),
        PlayState::Ready => tr!("tui-state-stopped"),
        _ => tr!("tui-state-loading"),
    }
}

/// The prompt's label, translated.
fn prompt_label(k: lento_control::PromptKind) -> String {
    use lento_control::PromptKind as K;
    match k {
        K::Bpm => tr!("tui-prompt-bpm"),
        K::Marker => tr!("tui-prompt-marker"),
        K::A => tr!("tui-prompt-a"),
        K::B => tr!("tui-prompt-b"),
        K::Goto => tr!("tui-prompt-goto"),
        K::Trainer => tr!("tui-prompt-trainer"),
        K::Practice => tr!("tui-prompt-practice"),
        K::LoopBeats => tr!("tui-prompt-loop-beats"),
        K::LoopMove => tr!("tui-prompt-loop-move"),
        K::MarkerRename => tr!("tui-prompt-marker-rename"),
        K::MarkerMove => tr!("tui-prompt-marker-move"),
        K::LoopRename => tr!("tui-prompt-loop-rename"),
    }
}

fn loop_text(v: &View) -> String {
    let mut s = match v.region {
        Some(r) => tr!(
            "tui-loop",
            "a" => fmt_time(r.a().secs()),
            "b" => fmt_time(r.b().secs()),
            "state" => if v.looping { tr!("tui-on") } else { tr!("tui-off") },
        ),
        None => tr!("tui-no-loop"),
    };
    // Tab makes the arrows move a loop point instead of the playhead: always say so.
    if v.aux.sel != lento_control::Sel::None {
        s += &tr!("tui-arrows-move", "sel" => v.aux.sel.name());
    }
    s
}

fn tempo_text(v: &View) -> String {
    match v.aux.grid {
        Some(g) => tr!(
            "tui-tempo",
            "bpm" => format!("{:.1}", g.bpm()),
            "snap" => lento_control::snap_text(v),
        ),
        None => tr!("tui-no-tempo"),
    }
}

fn pitch_text(v: &View) -> String {
    format!("{:+.2} st", f64::from(v.pitch.total_cents()) / 100.0)
}

/// The message line: the prompt being typed, else the last message.
fn msg_text(v: &View) -> String {
    match &v.aux.prompt {
        Some(p) => format!("{}: {}_", prompt_label(p.kind), p.buf),
        None => v.msg.clone(),
    }
}

/// The stem mixer as spans: `name level` per stem, `M`/`S` flags, the selected stem reversed
/// (bracketed when `plain`). None without stems.
fn mixer_spans(v: &View, plain: bool) -> Option<Vec<Span<'static>>> {
    let m = v.aux.stems.as_ref()?;
    let mut out = vec![Span::raw(if m.active {
        tr!("tui-stems-mixer")
    } else {
        tr!("tui-stems")
    })];
    for r in m.rows(&v.session.stems) {
        let flags = format!(
            "{}{}",
            if r.mute { " M" } else { "" },
            if r.solo { " S" } else { "" }
        );
        let t = format!("{} {}{flags}", r.name, r.gain);
        let hl = r.selected && m.active;
        out.push(if hl && plain {
            Span::raw(format!("[{t}]"))
        } else if hl {
            Span::styled(t, Style::new().add_modifier(Modifier::REVERSED))
        } else {
            Span::raw(t)
        });
        out.push(Span::raw("  "));
    }
    out.pop();
    Some(out)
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
    if let Some(fx) = lento_control::tui_mix::mix_status(v) {
        s.push_str("  ");
        s.push_str(&fx);
    }
    if let Some(sp) = mixer_spans(v, true) {
        s.push_str("  ");
        s.extend(sp.iter().map(|x| x.content.as_ref()));
    }
    let m = if v.aux.help {
        tr!("tui-keys-see-full")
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

const BAR: Color = Color::Gray;
const LOOP_BG: Color = Color::Indexed(24);
/// Quietest level drawn, in dB below the song's peak.
const FLOOR_DB: f32 = 40.0;
/// Smallest dB range drawn, so a flat-loud song does not look like noise.
const MIN_RANGE_DB: f32 = 12.0;

/// Bar height (0..=`levels`) per column: the mean of the bin peaks in the column (so a loud
/// passage and a quiet one differ even when both touch full scale now and then), in dB
/// relative to the loudest column, stretched so the quietest column sits near the floor
/// (at least a 12 dB, at most a 40 dB range). Silent columns are 0.
fn column_levels(bins: &[(f32, f32)], w: usize, levels: usize) -> Vec<usize> {
    let n = bins.len();
    if n == 0 || w == 0 {
        return vec![0; w];
    }
    let mean: Vec<f32> = (0..w)
        .map(|c| {
            let (s, e) = (c * n / w, ((c + 1) * n / w).max(c * n / w + 1).min(n));
            let sum: f32 = bins[s..e]
                .iter()
                .map(|&(lo, hi)| lo.abs().max(hi.abs()))
                .sum();
            sum / (e - s) as f32
        })
        .collect();
    let top = mean.iter().copied().fold(0.0_f32, f32::max);
    if top <= 0.0 {
        return vec![0; w];
    }
    let db = |m: f32| 20.0 * (m / top).log10();
    let quietest = mean
        .iter()
        .filter(|&&m| m > 0.0)
        .map(|&m| db(m))
        .fold(0.0_f32, f32::min);
    let range = (-quietest).clamp(MIN_RANGE_DB, FLOOR_DB) * 1.1;
    mean.iter()
        .map(|&m| {
            if m <= 0.0 {
                return 0;
            }
            let x = ((db(m) + range) / range).clamp(0.0, 1.0);
            ((x * levels as f32).ceil() as usize).max(1)
        })
        .collect()
}

/// The waveform rows (`h` odd: a centre line, bars mirrored above and below), amplitude in dB
/// relative to the song's peak, the loop region on a background colour, the playhead a
/// full-height line.
fn wave_lines(peaks: &[(f32, f32)], w: usize, h: usize, v: &View) -> Vec<Line<'static>> {
    let amp = column_levels(peaks, w, (h.saturating_sub(1) / 2) * 8);
    let half = h.saturating_sub(1) / 2;
    let head = col_of(v.pos, v.duration, w);
    let region = v.region.map(|r| {
        (
            col_of(r.a().secs(), v.duration, w),
            col_of(r.b().secs(), v.duration, w),
        )
    });
    (0..h)
        .map(|row| {
            let spans: Vec<Span> = (0..w)
                .map(|c| {
                    let a = amp.get(c).copied().unwrap_or(0);
                    let in_loop = region.is_some_and(|(x, y)| (x..=y).contains(&c));
                    let bg = if in_loop { LOOP_BG } else { Color::Reset };
                    if c == head {
                        let st = Style::new().fg(Color::Yellow).bg(bg);
                        return Span::styled("│", st.add_modifier(Modifier::BOLD));
                    }
                    let st = Style::new()
                        .fg(if in_loop { Color::Cyan } else { BAR })
                        .bg(bg);
                    if row < half {
                        // Upper half: eighths filled from the bottom of the cell.
                        let fill = a.saturating_sub((half - 1 - row) * 8).min(8);
                        let ch = if fill == 0 { ' ' } else { BARS[fill - 1] };
                        return Span::styled(ch.to_string(), st);
                    }
                    if row == half {
                        return Span::styled("─", st);
                    }
                    // Lower half: filled from the top (upper-block glyphs: an eighth, a half, full).
                    let ch = match a.saturating_sub((row - half - 1) * 8).min(8) {
                        0 => ' ',
                        1..=3 => '▔',
                        4..=7 => '▀',
                        _ => '█',
                    };
                    Span::styled(ch.to_string(), st)
                })
                .collect();
            Line::from(spans)
        })
        .collect()
}

/// The help overlay: groups in two columns (key column, action column), scrolled by
/// `help_scroll` when it does not fit `area`.
fn render_help(f: &mut Frame, v: &View, area: Rect) {
    let key_w = HELP
        .iter()
        .flat_map(|(_, rows)| rows.iter().map(|r| r.0.chars().count()))
        .max()
        .unwrap_or(0);
    let group = |title: &str, rows: &[HelpRow]| -> Vec<Line<'static>> {
        let head = Style::new().add_modifier(Modifier::BOLD).fg(Color::Cyan);
        let mut l = vec![Line::styled(crate::i18n::tr(title), head)];
        l.extend(rows.iter().map(|&(k, a)| {
            Line::from(vec![
                Span::styled(format!(" {k:<key_w$} "), Style::new().fg(Color::Yellow)),
                Span::raw(crate::i18n::tr(a)),
            ])
        }));
        l
    };
    let total: usize = HELP.iter().map(|(_, r)| r.len() + 2).sum();
    let mut cols: [Vec<Line>; 2] = Default::default();
    for (title, rows) in HELP {
        let i = usize::from(cols[0].len() + rows.len().div_ceil(2) > total / 2);
        if !cols[i].is_empty() {
            cols[i].push(Line::raw(""));
        }
        cols[i].extend(group(title, rows));
    }
    let vis = usize::from(area.height).saturating_sub(1);
    let longest = cols.iter().map(Vec::len).max().unwrap_or(0);
    let max = longest.saturating_sub(vis);
    v.aux.help_max.set(max);
    let scroll = v.aux.help_scroll.min(max);
    let body = Rect {
        height: area.height.saturating_sub(1),
        ..area
    };
    let halves = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]);
    let [left, right] = halves.areas(body);
    for (lines, rect) in cols.into_iter().zip([left, right]) {
        let shown: Vec<Line> = lines.into_iter().skip(scroll).take(vis).collect();
        f.render_widget(Paragraph::new(shown), rect);
    }
    let foot = if max > 0 {
        tr!("tui-help-foot-scroll")
    } else {
        tr!("tui-help-foot-close")
    };
    let last = Rect {
        y: area.y + area.height.saturating_sub(1),
        height: area.height.min(1),
        ..area
    };
    f.render_widget(Line::styled(foot, Style::new().fg(Color::Gray)), last);
}

/// Draws the player screen: title, overview, status lines (80x24 is the target; it degrades
/// down to about 40x10).
pub fn render(f: &mut Frame, title: &str, v: &View, peaks: &[(f32, f32)]) {
    let area = f.area();
    let w = usize::from(area.width);
    // The waveform is at most 7 rows (odd: a centre line); the spare rows stay blank.
    let stems_h = u16::from(v.aux.stems.is_some());
    let avail = usize::from(area.height.saturating_sub(stems_h))
        .saturating_sub(7)
        .min(7);
    let wave_h = if avail % 2 == 0 {
        avail.saturating_sub(1)
    } else {
        avail
    } as u16;
    let [head, bracket, wave, markers, _, info, stems, msg] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(wave_h),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(3),
        Constraint::Length(stems_h),
        Constraint::Length(1),
    ])
    .areas(area);
    let bold = Style::new().add_modifier(Modifier::BOLD);
    f.render_widget(
        Line::from(vec![
            Span::styled(title.to_owned(), bold),
            Span::raw(format!("  [{}]", state_name(v.state))),
            Span::styled(
                format!("  {}", lento_control::tui_mix::status_text(v)),
                Style::new().fg(Color::Green),
            ),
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
        "{} / {}  {}\n{}\n{}  {}  cpu --",
        fmt_time(v.pos),
        fmt_time(v.duration),
        v.trainer_text(),
        tr!(
            "tui-speed-pitch",
            "speed" => format!("{:.1}", v.speed.percent()),
            "pitch" => pitch_text(v),
            "tempo" => tempo_text(v),
        ),
        loop_text(v),
        v.practice_text(),
    );
    f.render_widget(Paragraph::new(text), info);
    if let Some(sp) = mixer_spans(v, false) {
        f.render_widget(Line::from(sp), stems);
    }
    f.render_widget(Line::raw(msg_text(v)), msg);
    if v.aux.help {
        f.render_widget(Clear, area);
        render_help(f, v, area);
    }
}

/// Overview bins of the engine's current song, from the shared waveform pyramid
/// (`control::WaveSource`): it fills in while the song decodes, with no second decode.
pub struct PeakSource {
    engine: Engine,
    wave: WaveSource,
    /// Frames in the pyramid and song length when `bins` was computed.
    valid: Option<(u64, u64)>,
    bins: Vec<(f32, f32)>,
}

/// Overview resolution; `column_levels` averages it down to the terminal width.
const BINS: usize = 2048;

impl PeakSource {
    pub fn new(engine: &Engine) -> Self {
        Self {
            engine: engine.clone(),
            wave: WaveSource::new(),
            valid: None,
            bins: Vec::new(),
        }
    }

    /// Follows the current song and recomputes the bins when the pyramid has grown.
    pub fn poll(&mut self) -> &[(f32, f32)] {
        self.wave.sync(&self.engine);
        let pcm = self.wave.pcm();
        // The whole song: the container's length while decoding, exact once decoded.
        let len = pcm.map_or(0, |p| p.length().unwrap_or_else(|| p.frames_ready()));
        let rate = pcm.map_or(1, Pcm::sample_rate);
        let now = (self.wave.valid_frames(), len);
        if self.valid != Some(now) {
            self.valid = Some(now);
            let secs = len as f64 / f64::from(rate);
            self.wave.columns(0.0..secs, BINS, &mut self.bins);
        }
        &self.bins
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
