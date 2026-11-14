// SPDX-License-Identifier: GPL-3.0-or-later
//! `slowdown play` (SPEC-CLI-012), player core: key input, a minimal frame or a status
//! line, and the session on open and on quit. Key reading and drawing stay on this (the UI)
//! thread; engine events are drained without blocking.

mod keys;
pub use slowdown_control::fmt_time;
mod screen;
#[cfg(test)]
mod tests;

use std::io::{IsTerminal, Write};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event as Term, KeyCode, KeyEvent, KeyEventKind};
use slowdown_config::Config;
use slowdown_engine::{
    Command, Engine, EngineConfig, EngineError, EngineWarning, Event, Params, PlayState, Receiver,
};
use slowdown_session::{Autosave, Session};
use slowdown_types::{LoopRegion, Time, TimeRef};

use crate::args::{Global, PlayArgs};
use crate::exit::{CliError, Exit};
use crate::sess::SessionCtx;
use crate::signal::INTERRUPTED;
use keys::{from_key, prompt_key};
use screen::{LineScreen, PeakSource, Screen, TuiScreen};
use slowdown_control::practice::Ctx;
use slowdown_control::{PlayheadEstimator, View, plan};

/// Poll interval for keys (30-50 ms keeps drawing smooth without a busy loop).
const TICK: Duration = Duration::from_millis(40);

/// Reads the engine's event stream: waits up to the timeout for one event.
pub type Events<'a> = &'a mut dyn FnMut(Duration) -> Option<Event>;

/// A source of key presses.
pub trait Keys {
    /// Waits up to `timeout` for a key press.
    fn next(&mut self, timeout: Duration) -> Result<Option<KeyEvent>, CliError>;
    /// False when no key can arrive (stdin is not a terminal): the player then ends with the song.
    fn interactive(&self) -> bool {
        true
    }
}

struct TermKeys {
    interactive: bool,
    /// Every terminal event as crossterm reports it (`SLOWDOWN_TRACE`).
    trace: Option<std::fs::File>,
}

impl Keys for TermKeys {
    fn next(&mut self, timeout: Duration) -> Result<Option<KeyEvent>, CliError> {
        if !self.interactive {
            std::thread::sleep(timeout);
            return Ok(None);
        }
        let io = |e: std::io::Error| CliError::Other(format!("terminal: {e}"));
        if !event::poll(timeout).map_err(io)? {
            return Ok(None);
        }
        let ev = event::read().map_err(io)?;
        if let Some(f) = &mut self.trace {
            let _ = writeln!(f, "event {ev:?}");
        }
        Ok(match ev {
            Term::Key(k) if k.kind == KeyEventKind::Press => Some(k),
            _ => None,
        })
    }
    fn interactive(&self) -> bool {
        self.interactive
    }
}

/// How the run starts (after the song is loaded).
pub struct Init {
    pub path: std::path::PathBuf,
    pub start: Option<f64>,
    pub paused: bool,
    pub flags: slowdown_control::train::Flags,
    /// `--loop @name`: the saved loop to recall on open.
    pub loop_name: Option<String>,
    /// `[gui] playhead_offset_ms`: the manual output offset (`SPEC-PLAY-012` AC2).
    pub offset_ms: i32,
}

/// Applies the engine's own view of speed, pitch and loop, so what is saved is what the engine
/// has even after a clamp or a rejected command.
fn apply(ev: Event, view: &mut View) {
    match ev {
        // Every speed or pitch command is echoed once; only the echo of the last one is
        // current, an earlier one would undo a key press that is still in flight.
        Event::ParamsChanged(p) => {
            view.aux.pending_params = view.aux.pending_params.saturating_sub(1);
            view.aux.dirty = true;
            if view.aux.pending_params == 0 {
                (view.speed, view.pitch) = (p.speed, p.pitch);
            }
        }
        Event::LoopChanged(l) if !view.loop_echo_is_current(l.region, l.enabled) => {}
        Event::LoopChanged(l) => {
            view.aux.dirty = true;
            // Echoes arrive in command order (a grid echo carries no region yet), so A and B
            // follow the last one. A lone A or B (no loop yet) lives only here: an echo
            // without a region keeps it.
            match l.region {
                Some(r) => (view.a, view.b) = (Some(r.a().secs()), Some(r.b().secs())),
                None if view.region.is_some() => (view.a, view.b) = (None, None),
                None => {}
            }
            (view.region, view.looping) = (l.region, l.enabled);
        }
        Event::Trainer(p) => {
            view.aux.dirty = true;
            view.aux.pr.progress = Some(p);
        }
        Event::Warning(EngineWarning::Rejected { .. }) => {}
        Event::Warning(w) => view.msg = format!("{w:?}"),
        Event::DeviceLost => view.msg = "audio device lost".into(),
        _ => {}
    }
}

/// Handles the events that have arrived, waiting up to `wait` for the first.
fn drain(events: Events, view: &mut View, wait: Duration) -> Result<(), CliError> {
    let mut t = wait;
    while let Some(ev) = events(t) {
        if let Event::Error(e) = ev {
            return Err(CliError::Other(e.to_string()));
        }
        apply(ev, view);
        t = Duration::ZERO;
    }
    Ok(())
}

/// Saves the session; a failure (a read-only newer-version file, a full disk) is a message,
/// never the end of the player.
fn try_save(view: &mut View, events: Events, sctx: Option<&SessionCtx>) -> Option<String> {
    let _ = drain(events, view, Duration::from_millis(50)); // pick up the last loop change
    save(view, sctx)
        .err()
        .map(|e| format!("session not saved: {e}"))
}

/// Loads the song, restores the loop, then runs keys and drawing until quit. Returns a
/// warning when the final save failed.
pub fn run_loop(
    engine: &Engine,
    events: Events,
    keys: &mut dyn Keys,
    screen: &mut dyn Screen,
    view: &mut View,
    sctx: Option<&SessionCtx>,
    init: &Init,
) -> Result<Option<String>, CliError> {
    engine.send(Command::Load {
        path: init.path.clone(),
    });
    wait_loaded(events)?;
    view.duration = engine.snapshot().duration.map_or(0.0, |d| d.secs());
    restore(engine, view, init);
    let t0 = Instant::now();
    let mut head = PlayheadEstimator::new(t0);
    head.set_offset_ms(init.offset_ms);
    let mut auto = Autosave::new();
    loop {
        view.aux.clock = t0.elapsed().as_secs_f64();
        drain(events, view, Duration::ZERO)?;
        let snap = engine.snapshot();
        view.state = snap.state;
        let region = view
            .region
            .filter(|_| view.looping)
            .map(|r| (r.a().secs(), r.b().secs()));
        let now = Instant::now();
        head.feed(
            snap.position.secs(),
            snap.state,
            snap.params.speed.ratio(),
            region,
            now,
        );
        view.take_pos(head.at(now));
        autosave_tick(view, &mut auto, sctx);
        screen.draw(view)?;
        let ended = !keys.interactive()
            && snap.state == PlayState::Paused
            && view.pos >= view.duration - 0.05;
        if ended || INTERRUPTED.load(Ordering::Relaxed) {
            return Ok(try_save(view, events, sctx));
        }
        let Some(key) = keys.next(TICK)? else {
            continue;
        };
        view.aux.clock = t0.elapsed().as_secs_f64(); // taps are timed when the key arrives
        (view.aux.dirty, view.aux.keyed) = (true, true);
        let before = view.aux.trace.is_some().then(|| trace_state(view));
        let (p, what) = handle_key(engine, view, key);
        if let Some(before) = before {
            let line = format!(
                "{:.3} key {:?} {:?} -> {what} {:?}\n  before {before}\n  after  {} engine_pos={:.3}",
                view.aux.clock,
                key.code,
                key.modifiers,
                p.commands,
                trace_state(view),
                engine.snapshot().position.secs()
            );
            if let Some(f) = &mut view.aux.trace {
                let _ = writeln!(f, "{line}");
            }
        }
        if p.save {
            let w = try_save(view, events, sctx);
            if p.quit {
                return Ok(w);
            }
            view.msg = w.unwrap_or_else(|| "session saved".into());
        }
    }
}

/// One key: the help overlay, the open prompt, or an action. Sends the commands and returns
/// the plan (commands already sent) and a short name for the trace.
fn handle_key(engine: &Engine, view: &mut View, key: KeyEvent) -> (slowdown_control::Plan, String) {
    let mut p = slowdown_control::Plan::default();
    if view.aux.help {
        let a = &mut view.aux;
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => a.help_scroll = a.help_scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                a.help_scroll = (a.help_scroll + 1).min(a.help_max.get());
            }
            _ => a.help = false, // any other key closes the help
        }
        return (p, "help".into());
    }
    let what = if view.aux.prompt.is_some() {
        p.commands = prompt_key(view, key);
        "prompt".into()
    } else {
        let Some(action) = from_key(key) else {
            return (p, "unbound".into());
        };
        view.msg.clear();
        p = plan(view, action);
        format!("{action:?}")
    };
    for c in &p.commands {
        view.note_sent(c);
        engine.send(c.clone());
    }
    if let Some(c) = view.sync_grid() {
        engine.send(c);
    }
    (p, what)
}

/// The view as one trace line: the loop points, the playhead and the UI modes.
fn trace_state(v: &View) -> String {
    let r = v
        .region
        .map(|r| format!("{:.3}-{:.3}", r.a().secs(), r.b().secs()));
    format!(
        "a={:?} b={:?} region={r:?} looping={} pos={:.3} state={:?} sel={:?} snap={} prompt={:?} msg={:?}",
        v.a,
        v.b,
        v.looping,
        v.pos,
        v.state,
        v.aux.sel,
        slowdown_control::snap_text(v),
        v.aux.prompt.as_ref().map(|p| p.kind),
        v.msg
    )
}

fn wait_loaded(events: Events) -> Result<(), CliError> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if INTERRUPTED.load(Ordering::Relaxed) {
            return Err(CliError::Other("interrupted".into()));
        }
        match events(TICK) {
            Some(Event::Loaded { .. }) => return Ok(()),
            Some(Event::Warning(EngineWarning::LoadFailed(e)) | Event::Error(e)) => {
                return Err(CliError::Other(e.to_string()));
            }
            _ => {}
        }
    }
    Err(CliError::Other("load timed out".into()))
}

/// Restores the loop, the grid and the playhead from the session (SPEC-SESS-020), through
/// `Session::restore` so the GUI restores the same state. `--start` wins over the stored
/// position.
fn restore(engine: &Engine, view: &mut View, init: &Init) {
    let r = view.session.restore(view.duration);
    if !r.warnings.is_empty() {
        view.msg = format!("session: {}", r.warnings.join("; "));
    }
    if let Some(c) = view.load_grid() {
        engine.send(c);
    }
    if let Some(l) = r.loop_ {
        let cmd = view.set_region(l.region.a().secs(), l.region.b().secs());
        view.looping = l.enabled;
        engine.send(cmd);
        engine.send(Command::SetLooping(l.enabled));
    }
    view.aux.loop_base = Some((view.region, view.looping));
    // Practice settings: the session's, then the flags of this run (SPEC-SESS-020 AC1).
    view.aux.pr = slowdown_control::train::Pr {
        sent_grid: view.aux.pr.sent_grid,
        ..slowdown_control::train::Pr::from_session(&view.session)
    };
    if let Err(e) = view.apply_flags(&init.flags) {
        view.msg = e;
    }
    if let Some(c) = view.sync_grid() {
        engine.send(c);
    }
    view.practice_commands()
        .into_iter()
        .for_each(|c| engine.send(c));
    if let Some(name) = &init.loop_name {
        view.recall_named(name)
            .into_iter()
            .for_each(|c| engine.send(c));
    }
    if init.flags.trainer {
        if view.region.is_some() {
            view.looping = true;
            engine.send(Command::StartTrainer(view.aux.pr.trainer));
        } else {
            view.msg = "--trainer needs a loop: set A and B first".into();
        }
    }
    let start = init.start.unwrap_or(r.position_s);
    if start > 0.0 {
        engine.send(Command::Seek {
            pos: Time::from_secs(start),
        });
    }
    if !init.paused {
        engine.send(Command::Play);
    }
}

/// Copies what the player owns into the session, except the position. The loop is written
/// only when a key changed it, so a restored loop or a stored temporary loop survives
/// a session in which the player did not touch the loop.
fn sync(view: &mut View) {
    let cur = (view.region, view.looping);
    let beat = view.beat_secs();
    let loop_changed = std::mem::take(&mut view.aux.keyed) && view.aux.loop_base != Some(cur);
    let s: &mut Session = &mut view.session;
    s.playback.speed = view.speed.ratio();
    s.playback.pitch_semitones = view.pitch.semitones();
    s.playback.cents = view.pitch.cents();
    view.aux.pr.store(s, beat);
    if loop_changed {
        view.aux.loop_base = Some(cur);
        s.temp_loop = view.region.map(|r| {
            let mut t = s.temp_loop.take().unwrap_or_default();
            (t.a, t.b, t.enabled) = (r.a().secs(), r.b().secs(), view.looping);
            if t.id.is_empty() {
                t.id = "temp".into();
            }
            t
        });
    }
}

/// Syncs, stores the position and saves (no store with `--no-session`).
fn save(view: &mut View, sctx: Option<&SessionCtx>) -> Result<(), CliError> {
    let Some(ctx) = sctx else { return Ok(()) };
    sync(view);
    view.session.position_s = view.pos;
    ctx.save(&view.session)
}

/// The automatic save (SPEC-SESS-021 AC1): a change (`view.aux.dirty`, set where keys and
/// engine echoes are applied) starts the debounce, and the save runs once it is due. A failed
/// save is a message and is retried after `MAX_WAIT_S`.
fn autosave_tick(view: &mut View, auto: &mut Autosave, sctx: Option<&SessionCtx>) {
    if sctx.is_none() {
        return;
    }
    if std::mem::take(&mut view.aux.dirty) {
        auto.changed(view.aux.clock);
    }
    if auto.due(view.aux.clock) {
        match save(view, sctx) {
            Ok(()) => auto.saved(),
            Err(e) => {
                auto.failed(view.aux.clock);
                view.msg = format!("session not saved: {e}");
            }
        }
    }
}

/// Entry point of `slowdown play`.
pub fn run(g: &Global, a: &PlayArgs, cfg: &Config) -> Result<Exit, CliError> {
    reject_unsupported(a)?;
    slowdown_engine::probe(&a.input)?; // exit 3/4 for a missing or undecodable file
    let sctx = SessionCtx::open(g, cfg, &a.input)?;
    if let Some(c) = &sctx {
        c.warnings
            .iter()
            .for_each(|w| eprintln!("slowdown: warning: {w}"));
    }
    let eff = cfg.resolve(sctx.as_ref().and_then(SessionCtx::layer).as_ref());
    let params = Params {
        speed: eff.speed.value,
        pitch: eff.pitch.value,
        quality: eff.quality.value,
        ..Params::default()
    };
    // `--device` is in the flag layer, so it beats `SLOWDOWN_DEVICE` and the config file.
    let device = eff.device.value.as_deref();
    let (engine, mut events) =
        wrap(Engine::live(EngineConfig::with_params(params), device).map_err(device_error)?);
    let session = sctx.as_ref().map(|c| c.session.clone()).unwrap_or_default();
    let mut view = View {
        state: PlayState::Empty,
        pos: 0.0,
        duration: 0.0,
        speed: params.speed,
        pitch: params.pitch,
        a: None,
        b: None,
        region: None::<LoopRegion>,
        looping: false,
        session,
        msg: String::new(),
        aux: slowdown_control::Aux {
            trace: slowdown_control::Aux::open_trace(),
            ..slowdown_control::Aux::default()
        },
    };
    let start = a
        .start
        .as_deref()
        .map(|v| {
            // The duration is only known after loading; clamping to it is the engine's job.
            let ctx = Ctx {
                duration: Time::from_secs(f64::MAX),
                session: Some(&view.session),
            };
            TimeRef::parse(v)
                .map_err(|e| CliError::Usage(e.to_string()))?
                .resolve(&ctx)
                .map(|c| c.value.secs())
                .map_err(|e| CliError::Usage(e.to_string()))
        })
        .transpose()?;
    let p = &a.processing;
    for (v, f) in [(&p.pre_roll, "--pre-roll"), (&p.gap, "--gap")] {
        if let Some(v) = v {
            slowdown_control::train::check_span(v, f).map_err(CliError::Usage)?;
        }
    }
    // `--loop @name` recalls a saved loop; the other `--loop` forms are for `render`.
    let loop_name = p
        .loop_
        .as_deref()
        .and_then(|v| v.strip_prefix('@'))
        .map(str::to_owned);
    if let Some(n) = &loop_name
        && !view.session.loops.iter().any(|l| &l.name == n)
    {
        return Err(CliError::Usage(format!("no saved loop named {n:?}")));
    }
    let init = Init {
        path: a.input.clone(),
        start,
        paused: a.paused,
        offset_ms: cfg.playhead_offset_ms(),
        flags: slowdown_control::train::Flags {
            pre_roll: p.pre_roll.clone(),
            gap: p.gap.clone(),
            count_in: p.count_in,
            beats_per_loop: p.beats_per_loop,
            trainer: a.trainer,
            trainer_start: a.trainer_start,
            trainer_target: a.trainer_target,
            trainer_step: a.trainer_step,
            trainer_every: a.trainer_every,
        },
        loop_name,
    };
    crate::signal::install();
    let interactive = std::io::stdin().is_terminal();
    if a.no_tui && a.paused && !interactive {
        return Err(CliError::Usage(
            "--paused needs a terminal to resume from".into(),
        ));
    }
    let mut keys = TermKeys {
        interactive,
        trace: slowdown_control::Aux::open_trace(),
    };
    let title = a
        .input
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let res = if a.no_tui {
        let _guard = interactive
            .then(|| screen::Guard::new(false))
            .transpose()
            .map_err(|e| CliError::Other(e.to_string()))?;
        let mut screen = LineScreen::new(std::io::stderr());
        let r = run_loop(
            &engine,
            &mut events,
            &mut keys,
            &mut screen,
            &mut view,
            sctx.as_ref(),
            &init,
        );
        screen.finish();
        r
    } else {
        let _guard = screen::Guard::new(true).map_err(|e| CliError::Other(e.to_string()))?;
        let mut screen = TuiScreen::stdout(title, PeakSource::open(&a.input))
            .map_err(|e| CliError::Other(e.to_string()))?;
        run_loop(
            &engine,
            &mut events,
            &mut keys,
            &mut screen,
            &mut view,
            sctx.as_ref(),
            &init,
        )
    };
    engine.send(Command::Shutdown);
    if let Some(w) = res? {
        eprintln!("slowdown: warning: {w}");
    }
    Ok(Exit::Success)
}

fn reject_unsupported(a: &PlayArgs) -> Result<(), CliError> {
    let p = &a.processing;
    let set = [
        p.range.is_some(),
        p.from.is_some(),
        p.to.is_some(),
        p.loop_.as_deref().is_some_and(|v| !v.starts_with('@')),
        p.bpm.is_some(),
        p.downbeat.is_some(),
        p.beats_per_bar.is_some(),
        p.snap.is_some(),
    ];
    if set.contains(&true) {
        return Err(CliError::Usage(
            "play takes --speed, --pitch, --bypass, --pre-roll, --gap, --count-in, --beats-per-loop, --loop @NAME and the --trainer flags; set other loops with the keys".into(),
        ));
    }
    Ok(())
}

/// Starts a silent engine ([`Engine::new`], for tests) with its events wrapped as by [`wrap`].
#[cfg(test)]
pub fn start(params: Params) -> Result<(Engine, impl FnMut(Duration) -> Option<Event>), CliError> {
    let (engine, rx) = Engine::new(EngineConfig::with_params(params))
        .map_err(|e| CliError::Other(e.to_string()))?;
    Ok(wrap((engine, rx)))
}

/// The event receiver as the `run_loop` event source: waits at most the given time.
fn wrap(
    (engine, rx): (Engine, Receiver<Event>),
) -> (Engine, impl FnMut(Duration) -> Option<Event>) {
    (engine, move |t| rx.recv_timeout(t).ok())
}

/// A failed live start: a missing or failing output device is exit 6.
pub fn device_error(e: EngineError) -> CliError {
    match e {
        EngineError::Output(m) => CliError::Device(format!("audio output: {m}")),
        e => CliError::Other(e.to_string()),
    }
}
