// SPDX-License-Identifier: GPL-3.0-or-later
//! Practice controls of `play`: trainer, count-in, pre-roll and gap (SPEC-TRAIN-001,
//! SPEC-LOOP-010/011/012/032). Plain state plus pure helpers on `View`; the engine
//! commands come out of `plan` and `View::practice_commands`.

use lento_engine::{Command, GapLen, TrainerProgress, TrainerSettings};
use lento_session::Session;
use lento_types::{Speed, TempoGrid};

use crate::actions::View;
use crate::practice::{Grid, parse_span};

/// A gap as typed: seconds of output, or beats (which follow the tempo and the speed).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gap {
    Secs(f64),
    Beats(f64),
}

/// The practice settings the player owns.
#[derive(Debug, Clone)]
pub struct Pr {
    pub pre_roll: f64,
    pub gap: Gap,
    pub count_in: u8,
    pub every_pass: bool,
    /// Tempo without a grid (SPEC-LOOP-012 AC2): beat = loop length / N.
    pub beats_per_loop: Option<u32>,
    pub trainer: TrainerSettings,
    pub progress: Option<TrainerProgress>,
    /// What `C` switched off, to switch back on.
    pub last_count: u8,
    pub last_pre: f64,
    /// The grid last sent to the engine (the real one, or the one made from `beats_per_loop`).
    pub sent_grid: Option<TempoGrid>,
    /// The gap equals the loop's length in output time (`SPEC-LOOP-011` AC1); `gap` is unused.
    pub gap_loop: bool,
    /// The gap (seconds) last sent for `gap_loop`, to resend only on a change.
    pub sent_gap: Option<f64>,
    /// Silence before playback starts, seconds (`SPEC-LOOP-013` AC1).
    pub start_delay: f64,
    /// Stop after N passes of the loop (`SPEC-LOOP-013` AC2); `None` loops forever.
    pub loop_count: Option<u32>,
}

impl Default for Pr {
    fn default() -> Self {
        Self {
            pre_roll: 0.0,
            gap: Gap::Secs(0.0),
            count_in: 0,
            every_pass: false,
            beats_per_loop: None,
            trainer: TrainerSettings::default(),
            progress: None,
            last_count: 4,
            last_pre: 0.0,
            sent_grid: None,
            gap_loop: false,
            sent_gap: None,
            start_delay: 0.0,
            loop_count: None,
        }
    }
}

/// `play` flags for the practice controls.
#[derive(Debug, Clone, Default)]
pub struct Flags {
    pub pre_roll: Option<String>,
    pub gap: Option<String>,
    pub count_in: Option<u32>,
    pub beats_per_loop: Option<u32>,
    /// Start the trainer on open.
    pub trainer: bool,
    pub trainer_start: Option<f64>,
    pub trainer_target: Option<f64>,
    pub trainer_step: Option<f64>,
    pub trainer_every: Option<u32>,
    /// Seconds to go back when playback stops (stored in the session, so it sticks).
    pub rewind_on_stop: Option<f64>,
    pub start_delay: Option<f64>,
    pub loop_count: Option<u32>,
    pub formant: bool,
}

const BEATS_KEY: &str = "beats_per_loop";
/// `Practice::gap_unit` of a gap that equals the loop length.
const GAP_LOOP: &str = "loop";

impl Pr {
    pub fn running(&self) -> bool {
        self.progress.is_some_and(|p| p.running)
    }

    pub fn from_session(s: &Session) -> Self {
        let p = &s.practice;
        let t = &s.trainer;
        let trainer = if t.step > 0.0 && t.repeats > 0 {
            TrainerSettings::new(
                Speed::from_ratio(t.start_speed).value,
                Speed::from_ratio(t.end_speed).value,
                t.step,
                t.repeats,
            )
        } else {
            TrainerSettings::default()
        };
        Self {
            pre_roll: p.pre_roll_s,
            gap: p.gap_in_beats().map_or(Gap::Secs(p.gap_s), Gap::Beats),
            gap_loop: p.gap_unit.as_deref() == Some(GAP_LOOP),
            count_in: p.count_in_beats.min(8) as u8,
            every_pass: p.every_pass,
            beats_per_loop: p
                .extra
                .get(BEATS_KEY)
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| u32::try_from(n).ok()),
            trainer,
            ..Self::default()
        }
    }

    /// Writes the settings into the session. A gap in beats is stored as beats, with the
    /// seconds at the current beat length (the stored seconds stay when none is known).
    pub fn store(&self, s: &mut Session, beat: Option<f64>) {
        s.practice.pre_roll_s = self.pre_roll;
        s.practice.count_in_beats = u32::from(self.count_in);
        s.practice.every_pass = self.every_pass;
        match (self.gap, beat) {
            (Gap::Secs(g), _) => s.practice.set_gap(g, None),
            (Gap::Beats(n), Some(b)) => s.practice.set_gap(n * b, Some(n)),
            (Gap::Beats(n), None) => {
                let secs = s.practice.gap_s;
                s.practice.set_gap(secs, Some(n));
            }
        }
        if self.gap_loop {
            s.practice.gap_unit = Some(GAP_LOOP.into());
        }
        match self.beats_per_loop {
            Some(n) => _ = s.practice.extra.insert(BEATS_KEY.into(), n.into()),
            None => _ = s.practice.extra.remove(BEATS_KEY),
        }
        let t = &self.trainer;
        s.trainer.enabled = self.running();
        s.trainer.start_speed = t.start.ratio();
        s.trainer.end_speed = t.target.ratio();
        s.trainer.step = t.step;
        s.trainer.repeats = t.every;
    }
}

fn is_beats(v: &str) -> bool {
    let v = v.trim();
    v.ends_with('b') || v.ends_with("bar")
}

/// Checks a span flag without a tempo (`2`, `1.5`, `2b`, `1bar`) so a typo is exit 2.
pub fn check_span(v: &str, flag: &str) -> Result<(), String> {
    let t = v.trim();
    let n = t
        .strip_suffix("bar")
        .or_else(|| t.strip_suffix('b'))
        .unwrap_or(t);
    n.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(|_| ())
        .ok_or_else(|| format!("bad {flag} {v:?}: use SECONDS, Nb or Nbar"))
}

impl View {
    /// Beat length in song seconds: the grid's, else the loop over `beats_per_loop`
    /// (SPEC-LOOP-012 AC2: beats per loop is the fallback without a grid; render agrees).
    pub fn beat_secs(&self) -> Option<f64> {
        let by_loop = || {
            self.region.and_then(|r| {
                let n = self.aux.pr.beats_per_loop.filter(|&n| n > 0)?;
                Some(r.len_secs() / f64::from(n))
            })
        };
        self.aux.grid.map(|g| g.beat_len()).or_else(by_loop)
    }

    /// The grid the engine should have: the real one, else one built from the loop and
    /// `beats_per_loop` (downbeat at A). The engine counts in and gaps in beats only with a grid.
    pub fn engine_grid(&self) -> Option<TempoGrid> {
        match (self.region, self.aux.pr.beats_per_loop) {
            _ if self.aux.grid.is_some() => self.aux.grid,
            (Some(r), Some(n)) if n > 0 => {
                Some(TempoGrid::new(60.0 * f64::from(n) / r.len_secs(), r.a(), 4).value)
            }
            _ => self.aux.grid,
        }
    }

    /// The loop's length in output seconds (at the speed shown), the gap of `gap_loop`.
    pub fn loop_gap(&self) -> Option<f64> {
        let len = self.region?.len_secs() / self.speed.ratio().max(0.01);
        (len > 0.0).then_some(len)
    }

    /// A `SetGap` when the gap that equals the loop length is out of date: the loop or the
    /// speed changed (`SPEC-LOOP-011` AC1). Call once per frame or after each action.
    pub fn sync_gap(&mut self) -> Option<Command> {
        if !self.aux.pr.gap_loop {
            return None;
        }
        let want = self.loop_gap();
        let same = match (want, self.aux.pr.sent_gap) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-3,
            (a, b) => a == b,
        };
        (!same).then(|| {
            self.aux.pr.sent_gap = want;
            Command::SetGap(want.map(GapLen::Seconds))
        })
    }

    /// A `SetTempoGrid` when what the engine has is out of date.
    pub fn sync_grid(&mut self) -> Option<Command> {
        let g = self.engine_grid();
        (g != self.aux.pr.sent_grid).then(|| {
            self.aux.pr.sent_grid = g;
            Command::SetTempoGrid(g)
        })
    }

    /// Pre-roll, gap and count-in for the engine.
    pub fn practice_commands(&self) -> Vec<Command> {
        let p = &self.aux.pr;
        vec![
            Command::SetPreRoll {
                secs: p.pre_roll,
                every_pass: p.every_pass,
            },
            Command::SetGap(match p.gap {
                _ if p.gap_loop => self.loop_gap().map(GapLen::Seconds),
                Gap::Secs(s) if s > 0.0 => Some(GapLen::Seconds(s)),
                Gap::Beats(n) if n > 0.0 => Some(GapLen::Beats(n)),
                _ => None,
            }),
            Command::SetCountIn {
                beats: p.count_in,
                every_pass: p.every_pass,
            },
            Command::SetStartDelay(p.start_delay),
            Command::SetLoopCount(p.loop_count),
        ]
    }

    /// Sets one practice value: `pre`, `gap` (seconds, `Nb`, `Nbar`), `count` (0-8), `beats`
    /// (beats per loop, 1-64, 0 or `off` clears), `every` (`on`/`off`).
    pub fn set_practice(&mut self, key: &str, val: &str) -> Result<(), String> {
        let grid = self.engine_grid().map(|g| Grid {
            grid: g,
            snap: None,
        });
        let span = |flag| parse_span(val, flag, grid.as_ref());
        let num = || {
            val.trim()
                .parse::<u32>()
                .map_err(|_| format!("bad {key} {val:?}: a whole number"))
        };
        match key {
            "pre" => self.aux.pr.pre_roll = span("pre")?.min(10.0),
            "gap" if matches!(val.trim(), "loop" | "=loop" | "loop-length") => {
                self.aux.pr.gap_loop = true;
            }
            "gap" => {
                self.aux.pr.gap_loop = false;
                let s = span("gap")?;
                self.aux.pr.gap = match grid {
                    Some(g) if is_beats(val) => Gap::Beats(s / g.grid.beat_len()),
                    _ => Gap::Secs(s),
                };
            }
            "count" => self.aux.pr.count_in = num()?.min(8) as u8,
            "beats" => {
                self.aux.pr.beats_per_loop = if matches!(val.trim(), "off" | "0") {
                    None
                } else {
                    Some(num()?.clamp(1, 64))
                };
            }
            "every" => match val.trim() {
                "on" | "1" => self.aux.pr.every_pass = true,
                "off" | "0" => self.aux.pr.every_pass = false,
                _ => return Err("every: on or off".into()),
            },
            "delay" => self.aux.pr.start_delay = span("delay")?.min(30.0),
            "passes" => {
                self.aux.pr.loop_count = match val.trim() {
                    "off" | "0" => None,
                    _ => Some(num()?.clamp(1, 999)),
                };
            }
            _ => return Err(format!("unknown {key:?}: pre gap count beats every")),
        }
        self.aux.dirty = true;
        Ok(())
    }

    /// The text of the `c` prompt: `pre 2 gap 1b count 4 beats 8 every on`.
    pub fn practice_prompt(&mut self, text: &str) -> Vec<Command> {
        let t: Vec<&str> = text.split_whitespace().collect();
        if t.is_empty() || !t.len().is_multiple_of(2) {
            self.msg = tr!("msg-type-pre-2-gap-1b-count");
            return vec![];
        }
        for kv in t.chunks(2) {
            if let Err(e) = self.set_practice(kv[0], kv[1]) {
                self.msg = e;
                return vec![];
            }
        }
        self.msg = self.practice_text();
        self.practice_commands()
    }

    /// `C`: count-in and pre-roll off, or back on as they were (count-in 4 at first).
    pub fn toggle_count(&mut self) -> Vec<Command> {
        let p = &mut self.aux.pr;
        if p.count_in > 0 || p.pre_roll > 0.0 {
            (p.last_count, p.last_pre) = (p.count_in.max(1), p.pre_roll);
            (p.count_in, p.pre_roll) = (0, 0.0);
        } else {
            (p.count_in, p.pre_roll) = (p.last_count, p.last_pre);
        }
        self.aux.dirty = true;
        let p = &self.aux.pr;
        self.msg = if p.count_in == 0 && p.pre_roll == 0.0 {
            tr!("msg-count-off")
        } else {
            tr!(
                "msg-count-on",
                "count" => p.count_in,
                "pre" => format!("{:.1}", p.pre_roll)
            )
        };
        if self.aux.pr.count_in > 0 && self.engine_grid().is_none() {
            self.msg += &format!("  {}", tr!("msg-count-needs-tempo"));
        }
        self.practice_commands()
    }

    /// The current values as the `c` prompt's starting text: `pre 1.5 gap 1b count 4 every off`.
    pub fn practice_prompt_text(&self) -> String {
        let p = &self.aux.pr;
        let gap = match p.gap {
            _ if p.gap_loop => "loop".to_owned(),
            Gap::Secs(s) => format!("{s}"),
            Gap::Beats(n) => format!("{n}b"),
        };
        let mut s = format!(
            "pre {} gap {gap} count {} every {}",
            p.pre_roll,
            p.count_in,
            if p.every_pass { "on" } else { "off" }
        );
        if let Some(n) = p.beats_per_loop {
            s += &format!(" beats {n}");
        }
        s
    }

    pub fn trainer_text(&self) -> String {
        let p = &self.aux.pr;
        match p.progress.filter(|p| p.running) {
            Some(t) => {
                let filled = (t.progress.clamp(0.0, 1.0) * 10.0).round() as usize;
                tr!(
                    "trainer-running",
                    "speed" => format!("{:.1}", t.speed.percent()),
                    "pass" => t.pass_in_step,
                    "every" => t.settings.every.clamp(1, 99),
                    "bar" => format!("{}{}", "#".repeat(filled), "-".repeat(10 - filled)),
                    "pct" => format!("{:.0}", t.progress * 100.0)
                )
            }
            None => {
                let t = &p.trainer;
                tr!(
                    "trainer-off",
                    "start" => format!("{:.0}", t.start.percent()),
                    "target" => format!("{:.0}", t.target.percent()),
                    "step" => t.step,
                    "every" => t.every
                )
            }
        }
    }

    /// The text of the `t` prompt: `START TARGET STEP EVERY` (leading values; `%` allowed).
    pub fn trainer_prompt(&mut self, text: &str) {
        let mut t = self.aux.pr.trainer;
        let mut vals: Vec<f64> = Vec::new();
        for w in text.split_whitespace().take(4) {
            match w.trim_end_matches('%').parse::<f64>() {
                Ok(v) if v.is_finite() && v > 0.0 => vals.push(v),
                _ => {
                    self.msg = tr!("msg-trainer-usage");
                    return;
                }
            }
        }
        if vals.is_empty() {
            self.msg = tr!("msg-trainer-usage");
            return;
        }
        t.start = Speed::from_percent(vals[0]).value;
        if let Some(&v) = vals.get(1) {
            t.target = Speed::from_percent(v).value;
        }
        if let Some(&v) = vals.get(2) {
            t.step = v.clamp(0.1, 50.0);
        }
        if let Some(&v) = vals.get(3) {
            t.every = (v as u32).clamp(1, 99);
        }
        self.aux.pr.trainer = t;
        self.aux.dirty = true;
        self.msg = self.trainer_text();
    }

    pub fn practice_text(&self) -> String {
        let p = &self.aux.pr;
        let gap = match p.gap {
            _ if p.gap_loop => tr!("practice-gap-loop"),
            Gap::Secs(s) => format!("{s:.1}s"),
            Gap::Beats(n) => format!("{n:.1}b"),
        };
        let mut s = tr!(
            "practice-text",
            "pre" => format!("{:.1}", p.pre_roll),
            "gap" => gap,
            "count" => p.count_in
        );
        if p.every_pass {
            s += &format!("  {}", tr!("practice-every-pass"));
        }
        if let Some(n) = p.beats_per_loop {
            s += &format!("  {}", tr!("practice-beats-loop", "n" => n));
        }
        s
    }

    /// Applies the `play` flags on top of the session's values.
    pub fn apply_flags(&mut self, f: &Flags) -> Result<(), String> {
        if let Some(n) = f.beats_per_loop {
            self.set_practice("beats", &n.to_string())?;
        }
        if let Some(v) = &f.pre_roll {
            self.set_practice("pre", v)?;
        }
        if let Some(v) = &f.gap {
            self.set_practice("gap", v)?;
        }
        if let Some(n) = f.count_in {
            self.set_practice("count", &n.to_string())?;
        }
        if let Some(v) = f.start_delay {
            self.set_practice("delay", &v.to_string())?;
        }
        if let Some(n) = f.loop_count {
            self.set_practice("passes", &n.to_string())?;
        }
        if let Some(v) = f.rewind_on_stop {
            self.session.playback.rewind_on_stop_s = v.clamp(0.0, 60.0);
        }
        if f.formant {
            self.session.playback.formant = true;
        }
        let t = &mut self.aux.pr.trainer;
        if let Some(v) = f.trainer_start {
            t.start = Speed::from_percent(v).value;
        }
        if let Some(v) = f.trainer_target {
            t.target = Speed::from_percent(v).value;
        }
        if let Some(v) = f.trainer_step {
            t.step = v.clamp(0.1, 50.0);
        }
        if let Some(n) = f.trainer_every {
            t.every = n.clamp(1, 99);
        }
        Ok(())
    }
}
