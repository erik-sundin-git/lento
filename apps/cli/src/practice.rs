// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop, tempo-grid and practice flags resolved against the session
//! (SPEC-CLI-004 AC1, SPEC-LOOP-030). The grid math lives in `slowdown_types`.

use slowdown_session::Session;
use slowdown_types::{Clamped, LoopRegion, SnapUnit, TempoGrid, Time, TimeContext, TimeRef};

use crate::args::{Processing, SnapArg};
use crate::exit::CliError;

/// Tempo grid plus the snap unit (`None` = snapping off).
#[derive(Debug, Clone, Copy)]
pub struct Grid {
    pub grid: TempoGrid,
    pub snap: Option<SnapUnit>,
}

#[derive(Debug, Clone)]
pub struct LoopSel {
    pub region: LoopRegion,
    pub beat_timed: bool,
    /// Name of the recalled saved loop, if any.
    pub name: Option<String>,
    /// Speed ratio stored with the recalled loop, if any.
    pub speed: Option<f64>,
    /// `--beats-per-loop` given with an A-B loop: its beat is (B - A) / N.
    pub beats: Option<u32>,
}

/// Effective loop, grid and practice values: flag, else session, else default.
#[derive(Debug, Clone, Default)]
pub struct Practice {
    pub grid: Option<Grid>,
    pub loop_: Option<LoopSel>,
    pub pre_roll_s: f64,
    pub gap_s: f64,
    /// The gap in beats when it was given or stored in beats (then `gap_s` is that many beats long).
    pub gap_beats: Option<f64>,
    pub count_in: u32,
    /// The session's "every pass": pre-roll and count-in before every pass, not only the first.
    pub every_pass: bool,
}

impl Practice {
    /// Beat length in song seconds: (B - A) / `--beats-per-loop` for an A-B loop, else the
    /// grid's. `None` without either (gaps in beats and the count-in then do nothing).
    pub fn beat_secs(&self) -> Option<f64> {
        // SPEC-LOOP-012 AC2: the grid wins; beats per loop is the fallback without one.
        let by_loop = || {
            self.loop_.as_ref().and_then(|l| {
                let n = l.beats.filter(|&n| n > 0)?;
                Some(l.region.len_secs() / f64::from(n))
            })
        };
        self.grid.map(|g| g.grid.beat_len()).or_else(by_loop)
    }
}

/// Resolves `@name` and `@3` against the session's markers.
pub struct Ctx<'a> {
    pub duration: Time,
    pub session: Option<&'a Session>,
}

impl TimeContext for Ctx<'_> {
    fn duration(&self) -> Time {
        self.duration
    }
    fn named(&self, name: &str) -> Option<Time> {
        let m = self.session?.markers.iter().find(|m| m.label == name)?;
        Some(Time::from_secs(m.t))
    }
    fn marker(&self, number: usize) -> Option<Time> {
        self.session?.marker_number(number).map(Time::from_secs)
    }
}

fn usage(s: impl Into<String>) -> CliError {
    CliError::Usage(s.into())
}

fn time(v: &str, ctx: &Ctx, warnings: &mut Vec<String>) -> Result<Time, CliError> {
    let c = TimeRef::parse(v)
        .map_err(|e| usage(e.to_string()))?
        .resolve(ctx)
        .map_err(|e| usage(e.to_string()))?;
    warnings.extend(c.warning.map(|w| w.to_string()));
    Ok(c.value)
}

pub fn resolve(
    p: &Processing,
    session: Option<&Session>,
    duration: Time,
    warnings: &mut Vec<String>,
) -> Result<Practice, CliError> {
    let default = Session::default();
    let s = session.unwrap_or(&default);
    let ctx = Ctx { duration, session };
    let grid = resolve_grid(p, s, &ctx, warnings)?;
    let span = |v: &Option<String>, flag: &str, stored: f64| {
        v.as_deref()
            .map_or(Ok(stored), |v| parse_span(v, flag, grid.as_ref()))
    };
    let pre_roll_s = span(&p.pre_roll, "--pre-roll", s.practice.pre_roll_s)?;
    let gap_s = span(&p.gap, "--gap", s.practice.gap_s)?;
    let flag_beats = p.gap.as_deref().map(|v| {
        let v = v.trim();
        v.ends_with('b') || v.ends_with("bar")
    });
    let loop_ = match &p.loop_ {
        Some(v) => Some(resolve_loop(v, p, s, &ctx, grid.as_ref(), warnings)?),
        None if p.beats_per_loop.is_some() => {
            return Err(usage("--beats-per-loop needs --loop A (the loop start)"));
        }
        None => None,
    };
    let mut pr = Practice {
        grid,
        loop_,
        pre_roll_s,
        gap_s,
        gap_beats: None,
        count_in: p.count_in.unwrap_or(s.practice.count_in_beats),
        every_pass: s.practice.every_pass,
    };
    // A gap in beats (flag `Nb`/`Nbar`, else the session's unit) is kept as a beat count.
    // Without a beat to convert with, a stored beat gap keeps its unit (and plays as the stored
    // seconds), so saving again doesn't silently turn it into seconds.
    match (flag_beats, s.practice.gap_in_beats(), pr.beat_secs()) {
        (Some(true), _, Some(beat)) => pr.gap_beats = Some(gap_s / beat),
        (None, Some(b), Some(beat)) => (pr.gap_s, pr.gap_beats) = (b * beat, Some(b)),
        (None, Some(b), None) => pr.gap_beats = Some(b),
        _ => {}
    }
    Ok(pr)
}

/// `SECONDS`, `Nb` (beats) or `Nbar`; beats and bars need a tempo grid.
pub fn parse_span(v: &str, flag: &str, grid: Option<&Grid>) -> Result<f64, CliError> {
    let v = v.trim();
    let (num, unit) = match v.strip_suffix("bar") {
        Some(n) => (n, Some(SnapUnit::Bar)),
        None => match v.strip_suffix('b') {
            Some(n) => (n, Some(SnapUnit::Beat)),
            None => (v, None),
        },
    };
    let n: f64 = num
        .trim()
        .parse()
        .ok()
        .filter(|n: &f64| n.is_finite() && *n >= 0.0)
        .ok_or_else(|| usage(format!("bad {flag} {v:?}: use SECONDS, Nb or Nbar")))?;
    let Some(unit) = unit else { return Ok(n) };
    let g = grid.ok_or_else(|| {
        usage(format!(
            "{flag} {v:?} needs a tempo (--bpm or a stored grid)"
        ))
    })?;
    let beats = match unit {
        SnapUnit::Beat => n,
        SnapUnit::Bar => n * f64::from(g.grid.beats_per_bar()),
    };
    Ok(beats * g.grid.beat_len())
}

fn stored_unit(s: &Session) -> SnapUnit {
    match s.tempo.as_ref().and_then(|t| t.snap_unit.as_deref()) {
        Some("bar") => SnapUnit::Bar,
        _ => SnapUnit::Beat,
    }
}

pub fn unit_name(u: SnapUnit) -> &'static str {
    match u {
        SnapUnit::Beat => "beat",
        SnapUnit::Bar => "bar",
    }
}

fn resolve_grid(
    p: &Processing,
    s: &Session,
    ctx: &Ctx,
    warnings: &mut Vec<String>,
) -> Result<Option<Grid>, CliError> {
    let stored = s.tempo_grid();
    let Some(bpm) = p.bpm.or(stored.as_ref().map(|(g, _)| g.value.bpm())) else {
        if p.downbeat.is_some()
            || p.beats_per_bar.is_some()
            || p.snap.is_some_and(|s| s != SnapArg::Off)
        {
            return Err(usage(
                "--downbeat, --beats-per-bar and --snap need a tempo: give --bpm",
            ));
        }
        return Ok(None);
    };
    let downbeat = match &p.downbeat {
        Some(v) => time(v, ctx, warnings)?,
        None => stored
            .as_ref()
            .map_or(Time::ZERO, |(g, _)| g.value.downbeat),
    };
    let bars = p
        .beats_per_bar
        .or(stored.as_ref().map(|(g, _)| g.value.beats_per_bar()))
        .unwrap_or(4);
    let c = TempoGrid::new(bpm, downbeat, bars);
    warnings.extend(c.warning.map(|w| w.to_string()));
    let snap = match p.snap {
        Some(SnapArg::Off) => None,
        Some(SnapArg::Beat) => Some(SnapUnit::Beat),
        Some(SnapArg::Bar) => Some(SnapUnit::Bar),
        None => stored
            .as_ref()
            .filter(|(_, on)| *on)
            .map(|_| stored_unit(s)),
    };
    Ok(Some(Grid {
        grid: c.value,
        snap,
    }))
}

fn resolve_loop(
    v: &str,
    p: &Processing,
    s: &Session,
    ctx: &Ctx,
    grid: Option<&Grid>,
    warnings: &mut Vec<String>,
) -> Result<LoopSel, CliError> {
    let dur = ctx.duration;
    if let Some(name) = v.strip_prefix('@').filter(|n| !n.contains("..")) {
        if let Some(l) = s.loops.iter().find(|l| l.name == name) {
            let r = s.clone().recall_loop(&l.id, dur.secs());
            let r = r.ok_or_else(|| usage(format!("cannot recall the loop {name:?}")))?;
            warnings.extend(r.region.warning.map(|w| w.to_string()));
            return Ok(LoopSel {
                region: r.region.value,
                beat_timed: r.beat_timed,
                name: Some(name.to_string()),
                speed: r.speed,
                beats: None,
            });
        }
    }
    let sel = |c: Clamped<LoopRegion>, beat_timed, warnings: &mut Vec<String>| {
        warnings.extend(c.warning.map(|w| w.to_string()));
        LoopSel {
            region: c.value,
            beat_timed,
            name: None,
            speed: None,
            beats: None,
        }
    };
    match crate::render::split_range(v) {
        Ok((a, b)) => {
            let (a, b) = (time(a, ctx, warnings)?, time(b, ctx, warnings)?);
            let mut loop_sel = match grid.and_then(|g| g.snap.map(|u| (g, u))) {
                Some((g, unit)) => sel(g.grid.snap_loop(a, b, unit, dur), true, warnings),
                None => sel(LoopRegion::new(a, b, dur), false, warnings),
            };
            // The beat of gaps and the count-in is (B - A) / N (see `Practice::beat_secs`).
            loop_sel.beats = p.beats_per_loop;
            Ok(loop_sel)
        }
        Err(e) => {
            let Some(n) = p.beats_per_loop else {
                return Err(usage(format!(
                    "bad --loop {v:?}: {e}; for a single start time add --beats-per-loop N"
                )));
            };
            let g = grid.ok_or_else(|| usage("--beats-per-loop needs a tempo: give --bpm"))?;
            let a = time(v, ctx, warnings)?;
            Ok(sel(
                g.grid.loop_from(a, n, SnapUnit::Beat, dur),
                true,
                warnings,
            ))
        }
    }
}

/// The label of the last marker at or before `t` (for the `{marker}` name field).
pub fn marker_before(s: &Session, t: f64) -> Option<String> {
    s.markers
        .iter()
        .filter(|m| m.t <= t)
        .max_by(|a, b| a.t.total_cmp(&b.t))
        .map(|m| m.label.clone())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::exit::Exit;

    fn run(p: &Processing, s: Option<&Session>) -> Result<Practice, CliError> {
        resolve(p, s, Time::from_secs(100.0), &mut Vec::new())
    }
    fn flags(f: impl FnOnce(&mut Processing)) -> Processing {
        let mut p = Processing::default();
        f(&mut p);
        p
    }

    #[test]
    fn spans_in_seconds_beats_and_bars() {
        let g = Grid {
            grid: TempoGrid::new(120.0, Time::ZERO, 4).value,
            snap: None,
        };
        assert_eq!(parse_span("1.5", "--gap", None).unwrap(), 1.5);
        assert_eq!(parse_span("2b", "--gap", Some(&g)).unwrap(), 1.0);
        assert_eq!(parse_span("1bar", "--gap", Some(&g)).unwrap(), 2.0);
        for bad in ["x", "-1", "2b", "nanb"] {
            let e = parse_span(bad, "--gap", None).unwrap_err();
            assert_eq!(e.exit(), Exit::Usage, "{bad}");
        }
    }

    #[test]
    fn spec_loop_012_ac2_the_grid_wins_over_beats_per_loop() {
        let mut pr = run(
            &flags(|p| {
                p.loop_ = Some("10-20".into());
                p.beats_per_loop = Some(4);
            }),
            None,
        )
        .unwrap();
        assert_eq!(pr.beat_secs(), Some(2.5));
        pr.grid = Some(Grid {
            grid: TempoGrid::new(120.0, Time::ZERO, 4).value,
            snap: None,
        });
        assert_eq!(pr.beat_secs(), Some(0.5));
    }

    #[test]
    fn loop_forms_and_grid_errors() {
        let l = run(&flags(|p| p.loop_ = Some("10-20".into())), None).unwrap();
        let r = l.loop_.unwrap().region;
        assert_eq!((r.a().secs(), r.b().secs()), (10.0, 20.0));
        // A single start needs --beats-per-loop and a tempo.
        assert!(run(&flags(|p| p.loop_ = Some("10".into())), None).is_err());
        let bpl = |p: &mut Processing| {
            p.loop_ = Some("10".into());
            p.beats_per_loop = Some(4);
        };
        assert!(run(&flags(bpl), None).is_err());
        let l = run(
            &flags(|p| {
                bpl(p);
                p.bpm = Some(120.0);
            }),
            None,
        )
        .unwrap();
        let sel = l.loop_.unwrap();
        assert!(sel.beat_timed);
        assert_eq!(sel.region.len_secs(), 2.0);
        assert!(run(&flags(|p| p.beats_per_loop = Some(4)), None).is_err());
        assert!(run(&flags(|p| p.snap = Some(SnapArg::Bar)), None).is_err());
        let off = run(&flags(|p| p.snap = Some(SnapArg::Off)), None).unwrap();
        assert!(off.grid.is_none());
    }

    #[test]
    fn snap_flag_snaps_the_loop_and_flags_override_the_session() {
        let mut s = Session::default();
        s.set_tempo_grid(&TempoGrid::new(60.0, Time::ZERO, 4).value, false);
        s.practice.gap_s = 3.0;
        s.practice.count_in_beats = 2;
        let p = flags(|p| {
            p.loop_ = Some("10.3-14.8".into());
            p.snap = Some(SnapArg::Beat);
        });
        let pr = run(&p, Some(&s)).unwrap();
        let r = pr.loop_.unwrap().region;
        assert_eq!((r.a().secs(), r.b().secs()), (10.0, 15.0));
        assert_eq!((pr.gap_s, pr.count_in), (3.0, 2), "session values");
        let pr = run(
            &flags(|p| {
                p.gap = Some("1bar".into());
                p.count_in = Some(0);
                p.bpm = Some(120.0);
            }),
            Some(&s),
        )
        .unwrap();
        assert_eq!((pr.gap_s, pr.count_in), (2.0, 0), "flags win");
    }

    #[test]
    fn saved_loops_and_markers_resolve_by_name() {
        let mut s = Session::default();
        s.add_marker(30.0, 100.0, Some("verse"));
        s.save_loop(5.0, 9.0, 100.0, Some("lick"), None, false);
        let l = run(&flags(|p| p.loop_ = Some("@lick".into())), Some(&s)).unwrap();
        assert_eq!(l.loop_.as_ref().unwrap().name.as_deref(), Some("lick"));
        let range = Some("@verse..@verse+2".into());
        let l = run(&flags(|p| p.loop_ = range), Some(&s)).unwrap();
        assert_eq!(l.loop_.unwrap().region.a().secs(), 30.0);
        assert!(run(&flags(|p| p.loop_ = Some("@nope..@nope".into())), Some(&s)).is_err());
        assert_eq!(marker_before(&s, 31.0).as_deref(), Some("verse"));
        assert_eq!(marker_before(&s, 29.0), None);
    }
}
