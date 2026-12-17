// SPDX-License-Identifier: GPL-3.0-or-later
//! The trainer panel's logic (M4-17; SPEC-TRAIN-001 AC5, SPEC-TRAIN-002 AC1-AC4): what happens
//! at the target (keep looping, stop, ramp again), the manual gate, resuming from a loop's
//! saved speed, the personal best, and the chime.
//!
//! [`Driver`] sits beside `View`: the frontend calls [`Driver::observe`] once per frame and
//! [`Driver::on_wrap`] on each `Event::LoopWrapped`, and sends the commands they return. The
//! plain ramp is the engine's (`StartTrainer`); the gate runs the same steps here, because the
//! engine steps by itself after every N passes (a step lands up to a frame after the wrap).
//! Options are stored per song in `Session.trainer.extra`.

use lento_engine::{Command, TrainerSettings};
use lento_session::Session;
use lento_types::Speed;
use serde_json::Value;

use crate::actions::View;

/// What happens when the ramp reaches its target (SPEC-TRAIN-001 AC5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AtTarget {
    /// Keep looping at the target (the default).
    #[default]
    Keep,
    /// Stop the trainer, keep the speed.
    Stop,
    /// Drop back to the start speed and ramp again.
    Again,
}

impl AtTarget {
    pub const ALL: [AtTarget; 3] = [AtTarget::Keep, AtTarget::Stop, AtTarget::Again];

    pub fn label(self) -> &'static str {
        match self {
            AtTarget::Keep => "Keep looping",
            AtTarget::Stop => "Stop",
            AtTarget::Again => "Ramp again",
        }
    }

    fn name(self) -> &'static str {
        match self {
            AtTarget::Keep => "keep",
            AtTarget::Stop => "stop",
            AtTarget::Again => "again",
        }
    }
}

/// The panel's options (stored per song).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opts {
    pub at_target: AtTarget,
    /// Manual gate: the speed steps only after a clean pass is confirmed (TRAIN-002 AC1).
    pub gate: bool,
    /// Start from the speed the loop last reached (TRAIN-002 AC2).
    pub resume: bool,
    /// A soft chime at the target (TRAIN-002 AC4; default on).
    pub chime: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            at_target: AtTarget::Keep,
            gate: false,
            resume: false,
            chime: true,
        }
    }
}

impl Opts {
    pub fn load(s: &Session) -> Self {
        let e = &s.trainer.extra;
        let flag = |k: &str, d: bool| e.get(k).and_then(Value::as_bool).unwrap_or(d);
        let d = Self::default();
        Self {
            at_target: AtTarget::ALL
                .into_iter()
                .find(|a| e.get("at_target").and_then(Value::as_str) == Some(a.name()))
                .unwrap_or(d.at_target),
            gate: flag("gate", d.gate),
            resume: flag("resume", d.resume),
            chime: flag("chime", d.chime),
        }
    }

    pub fn store(&self, s: &mut Session) {
        let e = &mut s.trainer.extra;
        e.insert("at_target".into(), self.at_target.name().into());
        e.insert("gate".into(), self.gate.into());
        e.insert("resume".into(), self.resume.into());
        e.insert("chime".into(), self.chime.into());
    }
}

/// The manual gate's run.
#[derive(Debug, Clone, Copy)]
struct Gate {
    settings: TrainerSettings,
    tenths: i32,
    clean: u32,
    confirmed: bool,
}

/// Runs the trainer extras beside the `View`.
#[derive(Debug, Default)]
pub struct Driver {
    pub opts: Opts,
    gate: Option<Gate>,
    fired: bool,
    chimes: u32,
    song: Option<String>,
}

impl Driver {
    /// Whether a ramp runs (the engine's or the gate's).
    pub fn running(&self, v: &View) -> bool {
        self.gate.is_some() || v.aux.pr.running()
    }

    /// The gate's speed in percent while it runs.
    pub fn gate_speed(&self) -> Option<f64> {
        self.gate.map(|g| f64::from(g.tenths) / 10.0)
    }

    /// Whether a clean pass is confirmed for this pass (gate only).
    pub fn confirmed(&self) -> bool {
        self.gate.is_some_and(|g| g.confirmed)
    }

    /// Starts the ramp (SPEC-TRAIN-001 AC2): from the loop's reached speed when `resume` is
    /// on and it lies on the ramp.
    pub fn start(&mut self, v: &mut View) -> Vec<Command> {
        if v.region.is_none() {
            v.msg = tr!("msg-the-trainer-needs-a-loop-set");
            return vec![];
        }
        let mut s = v.aux.pr.trainer;
        if let Some(r) = self.opts.resume.then(|| reached(v)).flatten() {
            let (lo, hi) = (
                s.start.ratio().min(s.target.ratio()),
                s.start.ratio().max(s.target.ratio()),
            );
            if r > lo && r < hi {
                s.start = Speed::from_ratio(r).value;
                v.msg = tr!("msg-trainer-resuming", "pct" => format!("{:.0}", s.start.percent()));
            }
        }
        store_in_loop(v, &s);
        (v.looping, self.fired) = (true, false);
        v.aux.dirty = true;
        if self.opts.gate {
            self.gate = Some(Gate {
                settings: s,
                tenths: s.start.tenths(),
                clean: 0,
                confirmed: false,
            });
            vec![set_speed(v, s.start), Command::PlayFromA]
        } else {
            self.gate = None;
            vec![Command::StartTrainer(s)]
        }
    }

    /// Stops the ramp and keeps the speed.
    pub fn stop(&mut self) -> Vec<Command> {
        if self.gate.take().is_some() {
            vec![]
        } else {
            vec![Command::StopTrainer]
        }
    }

    /// Start or stop (the toggle and the `T` key).
    pub fn toggle(&mut self, v: &mut View) -> Vec<Command> {
        if self.running(v) {
            self.stop()
        } else {
            self.start(v)
        }
    }

    /// Stops the ramp and puts the speed back to the start speed.
    pub fn reset(&mut self, v: &mut View) -> Vec<Command> {
        let mut c = self.stop();
        c.push(set_speed(v, v.aux.pr.trainer.start));
        self.fired = false;
        c
    }

    /// `Ctrl+Enter`: the current pass was clean (TRAIN-002 AC1).
    pub fn confirm(&mut self, v: &mut View) {
        match self.gate.as_mut() {
            Some(g) => {
                g.confirmed = true;
                v.msg = tr!("msg-clean-pass");
            }
            None => v.msg = tr!("msg-the-manual-gate-is-off-or"),
        }
    }

    /// Call on each `Event::LoopWrapped`: the gate steps when the pass was confirmed and
    /// `every` clean passes are in.
    pub fn on_wrap(&mut self, v: &mut View) -> Vec<Command> {
        let Some(g) = self.gate.as_mut() else {
            return vec![];
        };
        if !std::mem::take(&mut g.confirmed) {
            return vec![];
        }
        g.clean += 1;
        if g.clean < g.settings.every.clamp(1, 99) {
            return vec![];
        }
        g.clean = 0;
        let (cur, target) = (g.tenths, g.settings.target.tenths());
        if cur == target {
            return vec![];
        }
        let step = (g.settings.step * 10.0).round().clamp(1.0, 500.0) as i32;
        g.tenths = if cur < target {
            (cur + step).min(target)
        } else {
            (cur - step).max(target)
        };
        let (tenths, at_target) = (g.tenths, g.tenths == target);
        let speed = Speed::from_tenths(tenths).value;
        let mut c = vec![set_speed(v, speed)];
        if at_target {
            c.extend(self.target_reached(v));
        }
        c
    }

    /// Per frame: song options, the loop's reached speed and personal best, the end of the
    /// ramp, and the end of a gate run after a speed change by hand.
    pub fn observe(&mut self, v: &mut View) -> Vec<Command> {
        let key = v.session.id.fast_id.clone().unwrap_or_default();
        if self.song.as_deref() != Some(key.as_str()) {
            self.song = Some(key);
            self.opts = Opts::load(&v.session);
            self.gate = None;
        }
        let run = v
            .aux
            .pr
            .progress
            .filter(|p| p.running)
            .map(|p| (p.speed, p.settings));
        self.observe_run(v, run)
    }

    /// `observe` for the engine's running ramp (`speed`, `settings`), or `None`.
    fn observe_run(&mut self, v: &mut View, run: Option<(Speed, TrainerSettings)>) -> Vec<Command> {
        if let Some(g) = self.gate
            && v.aux.pending_params == 0
            && v.speed.tenths() != g.tenths
        {
            self.gate = None;
            v.msg = tr!("msg-trainer-stopped-speed-changed-by-hand");
        }
        let gate = self.gate.map(|g| Speed::from_tenths(g.tenths).value);
        if let Some(sp) = run.map(|r| r.0).or(gate) {
            record(v, sp.ratio());
        }
        match run {
            Some((sp, s)) if sp.tenths() == s.target.tenths() => {
                if s.start.tenths() != s.target.tenths() && !self.fired {
                    return self.target_reached(v);
                }
            }
            _ => self.fired = self.fired && self.gate.is_some(),
        }
        vec![]
    }

    /// The target is reached: chime, and the chosen action.
    fn target_reached(&mut self, v: &mut View) -> Vec<Command> {
        self.fired = true;
        if self.opts.chime {
            self.chimes += 1;
        }
        v.msg = tr!("msg-trainer-reached", "pct" => format!("{:.0}", v.aux.pr.trainer.target.percent()));
        match self.opts.at_target {
            AtTarget::Keep => vec![],
            AtTarget::Stop => self.stop(),
            AtTarget::Again => {
                let s = v.aux.pr.trainer;
                // Engine ramp: `fired` stays set until a frame shows the restarted ramp below
                // the target (the `_` arm of `observe_run`), so the old frame cannot re-fire.
                if let Some(g) = self.gate.as_mut() {
                    self.fired = false;
                    (g.tenths, g.clean, g.confirmed) = (s.start.tenths(), 0, false);
                    vec![set_speed(v, s.start)]
                } else {
                    vec![Command::StartTrainer(s)]
                }
            }
        }
    }

    /// Whether a chime is due: once per target reached; call until it returns false.
    pub fn take_chime(&mut self) -> bool {
        let due = self.chimes > 0;
        self.chimes = self.chimes.saturating_sub(1);
        due
    }
}

/// A speed command the view already shows (the echo of the last one is the current one).
fn set_speed(v: &mut View, s: Speed) -> Command {
    v.speed = s;
    v.aux.pending_params += 1;
    Command::SetSpeed(s.ratio())
}

/// The speed (ratio) the active saved loop's ramp last reached.
fn reached(v: &View) -> Option<f64> {
    let id = v.session.active_loop.as_deref()?;
    v.session.loops.iter().find(|l| l.id == id)?.trainer_reached
}

/// Notes the speed in the active loop: `trainer_reached` and the personal best (AC2, AC3).
fn record(v: &mut View, ratio: f64) {
    let Some(id) = v.session.active_loop.clone() else {
        return;
    };
    let Some(l) = v.session.loops.iter_mut().find(|l| l.id == id) else {
        return;
    };
    let ratio = (ratio * 1000.0).round() / 1000.0;
    let best = l.personal_best.map_or(ratio, |b| b.max(ratio));
    if l.trainer_reached != Some(ratio) || l.personal_best != Some(best) {
        (l.trainer_reached, l.personal_best) = (Some(ratio), Some(best));
        v.aux.dirty = true;
    }
}

/// The ramp's settings go with the active saved loop (TRAIN-002 AC2).
fn store_in_loop(v: &mut View, s: &TrainerSettings) {
    let Some(id) = v.session.active_loop.clone() else {
        return;
    };
    if let Some(l) = v.session.loops.iter_mut().find(|l| l.id == id) {
        let t = l.trainer.get_or_insert_with(Default::default);
        (t.enabled, t.start_speed, t.end_speed, t.step, t.repeats) =
            (true, s.start.ratio(), s.target.ratio(), s.step, s.every);
    }
}

/// The rate [`chime`] is generated at; the engine converts it to the output rate.
pub const CHIME_RATE: u32 = 48_000;

/// The command that plays the chime once (`Command::PlayCue`): send one for each
/// [`Driver::take_chime`] that returns true.
pub fn chime() -> Command {
    Command::PlayCue {
        samples: chime_samples(CHIME_RATE).into(),
        rate: CHIME_RATE,
    }
}

/// A soft chime: a 880 Hz sine burst of 0.25 s with 15 ms fades, mono, at `rate`
/// (TRAIN-002 AC4). Generated, so there is no audio file.
pub fn chime_samples(rate: u32) -> Vec<f32> {
    let n = (f64::from(rate) * 0.25) as usize;
    let fade = (f64::from(rate) * 0.015).max(1.0);
    (0..n)
        .map(|i| {
            let t = i as f64;
            let env = (t / fade).min((n as f64 - t) / fade).clamp(0.0, 1.0);
            (0.2 * env * (std::f64::consts::TAU * 880.0 * t / f64::from(rate)).sin()) as f32
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use lento_types::Pitch;

    fn view() -> View {
        let mut v = crate::new_view(Default::default(), Speed::NORMAL, Pitch::default());
        v.duration = 60.0;
        v.session.id.fast_id = Some("song".into());
        let c = v.set_region(2.0, 6.0);
        v.note_sent(&c);
        v.save_loop_named("Riff");
        v.aux.pr.trainer = TrainerSettings::new(
            Speed::from_percent(60.0).value,
            Speed::from_percent(70.0).value,
            5.0,
            2,
        );
        v
    }

    /// What the engine reports while the ramp runs at `speed` percent.
    fn run(v: &View, speed: f64) -> Option<(Speed, TrainerSettings)> {
        Some((Speed::from_percent(speed).value, v.aux.pr.trainer))
    }

    fn speeds(c: &[Command]) -> Vec<f64> {
        c.iter()
            .filter_map(|c| {
                if let Command::SetSpeed(r) = c {
                    Some(r * 100.0)
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn options_round_trip_in_the_session() {
        let mut s = Session::default();
        assert_eq!(Opts::load(&s), Opts::default());
        let o = Opts {
            at_target: AtTarget::Again,
            gate: true,
            resume: true,
            chime: false,
        };
        o.store(&mut s);
        assert_eq!(Opts::load(&s), o);
    }

    #[test]
    fn start_sends_the_ramp_and_stores_it_in_the_loop() {
        let (mut v, mut d) = (view(), Driver::default());
        let c = d.start(&mut v);
        assert!(matches!(c[..], [Command::StartTrainer(s)] if s.every == 2));
        let t = v.session.loops[0].trainer.as_ref().unwrap();
        assert_eq!((t.start_speed, t.end_speed, t.repeats), (0.6, 0.7, 2));
        let mut none = crate::new_view(Default::default(), Speed::NORMAL, Pitch::default());
        assert!(d.start(&mut none).is_empty(), "needs a loop");
    }

    #[test]
    fn the_gate_holds_the_speed_until_a_clean_pass_is_confirmed() {
        let (mut v, mut d) = (view(), Driver::default());
        d.opts.gate = true;
        v.aux.pr.trainer.every = 1;
        let c = d.start(&mut v);
        assert_eq!(speeds(&c), [60.0]);
        assert!(d.on_wrap(&mut v).is_empty(), "no confirmation: same speed");
        assert!(d.on_wrap(&mut v).is_empty());
        d.confirm(&mut v);
        assert_eq!(speeds(&d.on_wrap(&mut v)), [65.0]);
        assert!(d.on_wrap(&mut v).is_empty(), "the confirmation was used up");
        d.confirm(&mut v);
        assert_eq!(speeds(&d.on_wrap(&mut v)), [70.0]);
        assert!(d.take_chime(), "the target was reached");
        // `every` 2: two confirmed passes per step.
        v.aux.pr.trainer.every = 2;
        d.start(&mut v);
        d.confirm(&mut v);
        assert!(d.on_wrap(&mut v).is_empty());
        d.confirm(&mut v);
        assert_eq!(speeds(&d.on_wrap(&mut v)), [65.0]);
    }

    #[test]
    fn a_speed_change_by_hand_ends_the_gate() {
        let (mut v, mut d) = (view(), Driver::default());
        d.observe(&mut v); // loads the song's options
        d.opts.gate = true;
        let c = d.start(&mut v);
        for c in &c {
            v.note_sent(c);
        }
        v.aux.pending_params = 0;
        d.observe(&mut v);
        assert!(d.running(&v));
        v.speed = Speed::from_percent(80.0).value;
        d.observe(&mut v);
        assert!(!d.running(&v));
    }

    #[test]
    fn at_the_target_the_action_runs_once_and_the_chime_is_a_setting() {
        for (at, stop, again) in [
            (AtTarget::Keep, false, false),
            (AtTarget::Stop, true, false),
            (AtTarget::Again, false, true),
        ] {
            let (mut v, mut d) = (view(), Driver::default());
            d.opts.at_target = at;
            let r = run(&v, 65.0);
            assert!(d.observe_run(&mut v, r).is_empty() && !d.take_chime());
            let r = run(&v, 70.0);
            let c = d.observe_run(&mut v, r);
            assert_eq!(c.iter().any(|c| matches!(c, Command::StopTrainer)), stop);
            assert_eq!(
                c.iter().any(|c| matches!(c, Command::StartTrainer(_))),
                again
            );
            assert!(d.take_chime() && !d.take_chime(), "one chime");
            // Still at the target (a keep loop): nothing more.
            if !again {
                assert!(d.observe_run(&mut v, r).is_empty() && !d.take_chime());
            }
        }
        let (mut v, mut d) = (view(), Driver::default());
        d.opts.chime = false;
        let r = run(&v, 70.0);
        d.observe_run(&mut v, r);
        assert!(!d.take_chime(), "chime off");
    }

    #[test]
    fn ramp_again_fires_once_until_the_engine_shows_the_restart() {
        let (mut v, mut d) = (view(), Driver::default());
        d.opts.at_target = AtTarget::Again;
        let r = run(&v, 70.0);
        let c = d.observe_run(&mut v, r);
        assert!(c.iter().any(|c| matches!(c, Command::StartTrainer(_))));
        // The engine has not echoed the restart yet: the same frame again.
        assert!(d.observe_run(&mut v, r).is_empty());
        assert!(d.take_chime() && !d.take_chime(), "one chime");
        // The restarted ramp shows up, then reaches the target again: fires again.
        let r = run(&v, 60.0);
        assert!(d.observe_run(&mut v, r).is_empty());
        let r = run(&v, 70.0);
        assert!(!d.observe_run(&mut v, r).is_empty());
    }

    /// SPEC-TRAIN-001 AC8 through the gate with every pass confirmed: passes 1–2 at 60 %,
    /// 3–4 at 65 %, 5 onward at 70 %, target reached at the start of pass 5.
    #[test]
    fn worked_example_through_the_gate() {
        let (mut v, mut d) = (view(), Driver::default());
        d.opts.gate = true;
        assert_eq!(speeds(&d.start(&mut v)), [60.0]);
        let mut heard = vec![d.gate_speed().unwrap()];
        for pass in 1..=6 {
            d.confirm(&mut v);
            d.on_wrap(&mut v);
            heard.push(d.gate_speed().unwrap());
            assert_eq!(
                d.take_chime(),
                pass == 4,
                "target reached once, after pass 4"
            );
        }
        assert_eq!(heard, [60.0, 60.0, 65.0, 65.0, 70.0, 70.0, 70.0]);
    }

    #[test]
    fn best_and_reached_are_stored_and_resume_starts_from_them() {
        let (mut v, mut d) = (view(), Driver::default());
        for sp in [65.0, 70.0] {
            let r = run(&v, sp);
            d.observe_run(&mut v, r);
        }
        assert_eq!(v.session.loops[0].personal_best, Some(0.7));
        // A later, slower run lowers `reached`, not the best.
        let r = run(&v, 62.0);
        d.observe_run(&mut v, r);
        let l = &v.session.loops[0];
        assert_eq!(
            (l.trainer_reached, l.personal_best),
            (Some(0.62), Some(0.7))
        );
        d.opts.resume = true;
        let c = d.start(&mut v);
        assert!(
            matches!(c[..], [Command::StartTrainer(s)] if (s.start.percent() - 62.0).abs() < 0.05)
        );
        // Off: from the start speed.
        d.opts.resume = false;
        let c = d.start(&mut v);
        assert!(
            matches!(c[..], [Command::StartTrainer(s)] if (s.start.percent() - 60.0).abs() < 0.05)
        );
    }

    #[test]
    fn reset_stops_and_returns_to_the_start_speed() {
        let (mut v, mut d) = (view(), Driver::default());
        let c = d.reset(&mut v);
        assert_eq!(speeds(&c), [60.0], "stopped, then the start speed");
    }

    #[test]
    fn the_chime_command_carries_the_sine() {
        let Command::PlayCue { samples, rate } = chime() else {
            panic!("a cue");
        };
        assert_eq!(
            (rate, &samples[..]),
            (CHIME_RATE, &chime_samples(48_000)[..])
        );
    }

    #[test]
    fn the_chime_is_a_short_fading_sine() {
        let c = chime_samples(48_000);
        assert_eq!(c.len(), 12_000);
        assert!(c[0].abs() < 0.01 && c[c.len() - 1].abs() < 0.01);
        let peak = c.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.15 && peak <= 0.2 + 1e-6, "{peak}");
    }
}
