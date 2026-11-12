// SPDX-License-Identifier: GPL-3.0-or-later
//! `slowdown play` (SPEC-CLI-012), player core: key input, a minimal frame or a status
//! line, and the session on open and on quit. Key reading and drawing stay on this (the UI)
//! thread; engine events are drained without blocking.

/// Wraps an engine event receiver as a `FnMut(Duration) -> Poll` (the receiver type is not
/// re-exported by the engine, so it cannot be named here).
macro_rules! poll {
    ($rx:expr) => {
        |t: std::time::Duration| match $rx.recv_timeout(t) {
            Ok(e) => $crate::play::Poll::Event(e),
            Err(e) if e.is_timeout() => $crate::play::Poll::Empty,
            Err(_) => $crate::play::Poll::Closed,
        }
    };
}

pub mod actions;
mod screen;
#[cfg(test)]
mod tests;

use std::io::IsTerminal;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event as Term, KeyEvent, KeyEventKind};
use slowdown_config::Config;
use slowdown_engine::{Command, Engine, EngineConfig, EngineWarning, Event, Params, PlayState};
use slowdown_session::Session;
use slowdown_types::{LoopRegion, Time, TimeRef};

use crate::args::{Global, PlayArgs};
use crate::exit::{CliError, Exit};
use crate::practice::Ctx;
use crate::sess::SessionCtx;
use crate::signal::INTERRUPTED;
use actions::{View, from_key, plan};
use screen::{LineScreen, Screen, TuiScreen};

/// Poll interval for keys (30-50 ms keeps drawing smooth without a busy loop).
const TICK: Duration = Duration::from_millis(40);

/// One poll of the engine's event stream (the receiver type is not re-exported, so the
/// caller wraps `recv_timeout` in a closure).
pub enum Poll {
    Event(Event),
    Empty,
    Closed,
}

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
        Ok(match event::read().map_err(io)? {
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
}

/// Loads the song, restores the loop, then runs keys and drawing until quit.
/// Returns the final view (what was saved on quit).
pub fn run_loop(
    engine: &Engine,
    mut events: impl FnMut(Duration) -> Poll,
    keys: &mut dyn Keys,
    screen: &mut dyn Screen,
    view: &mut View,
    sctx: Option<&SessionCtx>,
    init: &Init,
) -> Result<(), CliError> {
    engine.send(Command::Load {
        path: init.path.clone(),
    });
    wait_loaded(&mut events)?;
    view.duration = engine.snapshot().duration.map_or(0.0, |d| d.secs());
    restore(engine, view, init);
    loop {
        while let Poll::Event(ev) = events(Duration::ZERO) {
            match ev {
                Event::Warning(EngineWarning::Rejected { .. }) => {}
                Event::Warning(w) => view.msg = format!("{w:?}"),
                Event::Error(e) => return Err(CliError::Other(e.to_string())),
                Event::DeviceLost => view.msg = "audio device lost".into(),
                _ => {}
            }
        }
        let snap = engine.snapshot();
        (view.state, view.pos) = (snap.state, snap.position.secs());
        screen.draw(view)?;
        let ended = !keys.interactive()
            && snap.state == PlayState::Paused
            && view.pos >= view.duration - 0.05;
        if ended || INTERRUPTED.load(Ordering::Relaxed) {
            return save(view, sctx);
        }
        let Some(key) = keys.next(TICK)? else {
            continue;
        };
        let Some(action) = from_key(key) else {
            continue;
        };
        view.msg.clear();
        let p = plan(view, action);
        for c in p.commands {
            engine.send(c);
        }
        if p.save {
            save(view, sctx)?;
            view.msg = "session saved".into();
        }
        if p.quit {
            return Ok(());
        }
    }
}

fn wait_loaded(events: &mut impl FnMut(Duration) -> Poll) -> Result<(), CliError> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match events(left) {
            Poll::Event(Event::Loaded { .. }) => return Ok(()),
            Poll::Event(Event::Warning(EngineWarning::LoadFailed(e)) | Event::Error(e)) => {
                return Err(CliError::Other(e.to_string()));
            }
            Poll::Event(_) => {}
            Poll::Empty if left.is_zero() => return Err(CliError::Other("load timed out".into())),
            Poll::Empty => {}
            Poll::Closed => return Err(CliError::Other("engine stopped".into())),
        }
    }
}

/// Restores the stored temporary loop, markers (they live in the session) and the start.
fn restore(engine: &Engine, view: &mut View, init: &Init) {
    let t = view.session.temp_loop.clone().filter(|l| l.b > l.a);
    if let Some(l) = t {
        let cmd = view.set_region(l.a, l.b);
        view.looping = l.enabled;
        engine.send(cmd);
        engine.send(Command::SetLooping(l.enabled));
    }
    let start = init.start.unwrap_or(0.0);
    if start > 0.0 {
        engine.send(Command::Seek {
            pos: Time::from_secs(start),
        });
    }
    if !init.paused {
        engine.send(Command::Play);
    }
}

/// Writes speed, pitch, position and the loop into the session and saves it (no store with
/// `--no-session`).
fn save(view: &mut View, sctx: Option<&SessionCtx>) -> Result<(), CliError> {
    let Some(ctx) = sctx else { return Ok(()) };
    let s: &mut Session = &mut view.session;
    s.playback.speed = view.speed.ratio();
    s.playback.pitch_semitones = view.pitch.semitones();
    s.playback.cents = view.pitch.cents();
    s.position_s = view.pos;
    s.temp_loop = view.region.map(|r| {
        let mut t = s.temp_loop.take().unwrap_or_default();
        (t.a, t.b, t.enabled) = (r.a().secs(), r.b().secs(), view.looping);
        if t.id.is_empty() {
            t.id = "temp".into();
        }
        t
    });
    ctx.save(&view.session)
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
    if a.device.is_some() {
        eprintln!("slowdown: warning: --device is not used yet (no audio output from the CLI)");
    }
    let params = Params {
        speed: eff.speed.value,
        pitch: eff.pitch.value,
        quality: eff.quality.value,
        ..Params::default()
    };
    let (engine, events) = Engine::new(EngineConfig::with_params(params))
        .map_err(|e| CliError::Other(e.to_string()))?;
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
    let init = Init {
        path: a.input.clone(),
        start,
        paused: a.paused,
    };
    crate::signal::install();
    let interactive = std::io::stdin().is_terminal();
    let mut keys = TermKeys { interactive };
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
            poll!(events),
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
        let mut screen = TuiScreen::stdout(title).map_err(|e| CliError::Other(e.to_string()))?;
        run_loop(
            &engine,
            poll!(events),
            &mut keys,
            &mut screen,
            &mut view,
            sctx.as_ref(),
            &init,
        )
    };
    engine.send(Command::Shutdown);
    res.map(|()| Exit::Success)
}

fn reject_unsupported(a: &PlayArgs) -> Result<(), CliError> {
    let p = &a.processing;
    let set = p.range.is_some()
        || p.from.is_some()
        || p.to.is_some()
        || p.loop_.is_some()
        || p.pre_roll.is_some()
        || p.gap.is_some()
        || p.count_in.is_some()
        || p.beats_per_loop.is_some()
        || p.bpm.is_some()
        || p.downbeat.is_some()
        || p.beats_per_bar.is_some()
        || p.snap.is_some();
    if set {
        return Err(CliError::Usage(
            "play takes only --speed, --pitch and --bypass for now; set loops with the keys".into(),
        ));
    }
    Ok(())
}

/// Used by tests and the line screen: `m:ss.t`.
pub fn fmt_time(secs: f64) -> String {
    let t = (secs.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", t / 600, t / 10 % 60, t % 10)
}
