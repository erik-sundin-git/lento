// SPDX-License-Identifier: GPL-3.0-or-later
//! `lento play` (SPEC-CLI-012), player core: key input, a minimal frame or a status
//! line, and the session on open and on quit. Key reading and drawing stay on this (the UI)
//! thread; engine events are drained without blocking.

mod keys;
pub use lento_control::fmt_time;
mod screen;
#[cfg(test)]
mod tests;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event as Term, KeyCode, KeyEvent, KeyEventKind};
use lento_config::Config;
use lento_engine::{
    Command, Engine, EngineConfig, EngineError, EngineWarning, Event, Params, PlayState, Receiver,
};
use lento_session::Autosave;
use lento_types::{LoopRegion, Time, TimeRef};

use crate::args::{Global, PlayArgs};
use crate::exit::{CliError, Exit};
use crate::sess::{self, SessionCtx};
use crate::signal::INTERRUPTED;
use keys::{from_key_in, prompt_key};
use lento_control::practice::Ctx;
use lento_control::session::{Init, apply, autosave_tick, restore, save};
use lento_control::{Nav, PlayheadEstimator, View, plan};
use screen::{LineScreen, PeakSource, Screen, TuiScreen};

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
    /// Every terminal event as crossterm reports it (`LENTO_TRACE`).
    trace: Option<std::fs::File>,
}

impl Keys for TermKeys {
    fn next(&mut self, timeout: Duration) -> Result<Option<KeyEvent>, CliError> {
        if !self.interactive {
            std::thread::sleep(timeout);
            return Ok(None);
        }
        let io = |e: std::io::Error| CliError::Other(tr!("cli-err-terminal", "e" => e));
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

/// Handles the events that have arrived, waiting up to `wait` for the first.
/// True when the song finished decoding meanwhile.
fn drain(events: Events, view: &mut View, wait: Duration) -> Result<bool, CliError> {
    let mut t = wait;
    let mut decoded = false;
    while let Some(ev) = events(t) {
        if let Event::Error(e) = ev {
            return Err(CliError::Other(e.to_string()));
        }
        decoded |= matches!(ev, Event::Decoded { .. });
        apply(ev, view);
        t = Duration::ZERO;
    }
    Ok(decoded)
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
#[cfg(test)]
pub fn run_loop(
    engine: &Engine,
    events: Events,
    keys: &mut dyn Keys,
    screen: &mut dyn Screen,
    view: &mut View,
    sctx: Option<&SessionCtx>,
    init: &Init,
) -> Result<Option<String>, CliError> {
    run_loop_with(engine, events, keys, screen, view, sctx, init, None)
}

/// The song analysis of one run: starts once the song is fully decoded, is polled by the loop
/// and dropped (so cancelled) with the run, i.e. when the song changes or closes (M7-07b).
struct Analysing {
    /// The analysis cache; `None` = no analysis in this run (tests, no cache directory).
    cache: Option<PathBuf>,
    id: Option<String>,
    started: bool,
    job: Option<lento_control::analysis::Job>,
}

impl Analysing {
    fn new(cache: Option<PathBuf>, song: &Path) -> Self {
        let id = cache
            .as_ref()
            .and_then(|_| lento_session::fast_id(song).ok());
        Analysing {
            cache,
            id,
            started: false,
            job: None,
        }
    }

    /// The song is fully decoded: take the cached result or start the job.
    fn start(&mut self, engine: &Engine, view: &mut View) -> Option<Command> {
        use lento_control::analysis::{self as an, Opened};
        let (Some(root), Some(id)) = (self.cache.as_deref(), self.id.as_deref()) else {
            return None;
        };
        self.started = true;
        // A cache hit is cheap; otherwise the PCM is analysed in the thread.
        if let Some(a) = an::cached(root, id) {
            return view.apply_analysis(&a);
        }
        let pcm = engine.song_pcm()?;
        match an::open(Some(root), id, pcm) {
            Opened::Cached(a) => view.apply_analysis(&a),
            Opened::Running(job) => {
                self.job = Some(job);
                None
            }
        }
    }

    /// Applies a finished job's result; the command to send, if the grid was filled.
    fn poll(&mut self, view: &mut View) -> Option<Command> {
        if !self.job.as_ref().is_some_and(|j| j.is_finished()) {
            return None;
        }
        let (a, warn) = self.job.take()?.finish().ok()?;
        if let Some(w) = warn {
            tracing::warn!("analysis not cached: {w}");
        }
        let c = view.apply_analysis(&a);
        if c.is_some() {
            view.aux.dirty = true; // the auto grid is saved with the session
        }
        c
    }
}

/// `run_loop` with the song analysis on (`analysis` = the cache directory).
#[allow(clippy::too_many_arguments)]
pub fn run_loop_with(
    engine: &Engine,
    events: Events,
    keys: &mut dyn Keys,
    screen: &mut dyn Screen,
    view: &mut View,
    sctx: Option<&SessionCtx>,
    init: &Init,
    analysis: Option<PathBuf>,
) -> Result<Option<String>, CliError> {
    let mut ana = Analysing::new(analysis, &init.path);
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
    let mut trainer = lento_control::TrainerDriver::default();
    loop {
        view.aux.clock = t0.elapsed().as_secs_f64();
        if drain(events, view, Duration::ZERO)?
            && !ana.started
            && let Some(c) = ana.start(engine, view)
        {
            view.aux.dirty = true;
            engine.send(c);
        }
        if let Some(c) = ana.poll(view) {
            engine.send(c);
        }
        // The trainer's target action and chime, as in the window (SPEC-TRAIN-002 AC4).
        for c in trainer.observe(view) {
            view.note_sent(&c);
            engine.send(c);
        }
        while trainer.take_chime() {
            engine.send(lento_control::trainer_ui::chime());
        }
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
        if view.aux.nav.request.is_some() {
            // Next or previous track, or the song ended with a playlist: the caller loads it.
            return Ok(try_save(view, events, sctx));
        }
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
            view.msg = w.unwrap_or_else(|| tr!("cli-play-session-saved"));
        }
    }
}

/// One key: the help overlay, the open prompt, or an action. Sends the commands and returns
/// the plan (commands already sent) and a short name for the trace.
fn handle_key(engine: &Engine, view: &mut View, key: KeyEvent) -> (lento_control::Plan, String) {
    let mut p = lento_control::Plan::default();
    if view.aux.help {
        let a = &mut view.aux;
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => a.help_scroll = a.help_scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                a.help_scroll = (a.help_scroll + 1).min(a.help_max.get());
            }
            _ => a.help = false, // any other key closes the help
        }
        return (p, tr!("cli-play-help"));
    }
    let what = if view.aux.prompt.is_some() {
        p.commands = prompt_key(view, key);
        "prompt".into()
    } else {
        let Some(action) = from_key_in(view, key) else {
            return (p, tr!("cli-play-unbound"));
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
        lento_control::snap_text(v),
        v.aux.prompt.as_ref().map(|p| p.kind),
        v.msg
    )
}

fn wait_loaded(events: Events) -> Result<(), CliError> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if INTERRUPTED.load(Ordering::Relaxed) {
            return Err(CliError::Other(tr!("cli-err-interrupted")));
        }
        match events(TICK) {
            Some(Event::Loaded { .. }) => return Ok(()),
            Some(Event::Warning(EngineWarning::LoadFailed(e)) | Event::Error(e)) => {
                return Err(CliError::Other(e.to_string()));
            }
            _ => {}
        }
    }
    Err(CliError::Other(tr!("cli-err-load-timeout")))
}

/// The song's cached stems, if it has any (default cache, any known backend).
fn cached_stems(
    input: &Path,
    model: Option<&str>,
) -> Option<(lento_control::stems::SongStems, String)> {
    let cache = lento_control::stems::default_cache()?;
    let id = lento_session::fast_id(input).ok()?;
    lento_control::stems::find_cached(&cache, &id, lento_control::stems::candidates(), model)
}

/// The engine and its event source, kept across the tracks of a playlist.
type Slot = (Engine, Box<dyn FnMut(Duration) -> Option<Event>>);

/// The next playlist track to load: a track that cannot be decoded is marked missing and
/// skipped (with auto-advance on).
fn next_track(nav: &mut Nav) -> Option<PathBuf> {
    loop {
        let p = nav.take_request()?;
        match lento_engine::probe(&p) {
            Ok(_) => return Some(p),
            Err(e) => {
                eprintln!("lento: warning: {}: {e}", p.display());
                if let Some(t) = nav.current.and_then(|c| nav.list.tracks.get_mut(c)) {
                    t.missing = true;
                }
                nav.on_song_ended();
            }
        }
    }
}

/// Entry point of `lento play`: one song, or the tracks of `--playlist FILE` one after the
/// other (SPEC-SESS-025, SPEC-PLAY-010 AC4). Each track has its own session.
pub fn run(g: &Global, a: &PlayArgs, cfg: &Config) -> Result<Exit, CliError> {
    reject_unsupported(a)?;
    let mut nav = match &a.playlist {
        Some(f) => {
            Nav::from_file(f).map_err(|e| CliError::Usage(format!("{}: {e}", f.display())))?
        }
        None => Nav::default(),
    };
    let mut input = match (&a.input, nav.first_playable()) {
        (Some(p), _) => p.clone(),
        (None, Some(i)) => {
            nav.request = Some(i);
            nav.take_request().unwrap_or_default()
        }
        (None, None) => {
            return Err(CliError::Usage(tr!("cli-err-playlist-empty")));
        }
    };
    let (mut slot, mut first) = (None, true);
    let res = loop {
        match play_track(g, a, cfg, &input, first, &mut nav, &mut slot) {
            Ok(w) => w.iter().for_each(|w| eprintln!("lento: warning: {w}")),
            Err(e) => break Err(e),
        }
        match next_track(&mut nav).filter(|_| !INTERRUPTED.load(Ordering::Relaxed)) {
            Some(p) => (input, first) = (p, false),
            None => break Ok(Exit::Success),
        }
    };
    if let Some((engine, _)) = &slot {
        engine.send(Command::Shutdown);
    }
    res
}

/// Plays one song (the first of the run, or a later playlist track) until quit, the end, or
/// a track change. `--start`, `--paused` and the trainer and loop flags apply to the first only.
fn play_track(
    g: &Global,
    a: &PlayArgs,
    cfg: &Config,
    input: &Path,
    first: bool,
    nav: &mut Nav,
    slot: &mut Option<Slot>,
) -> Result<Option<String>, CliError> {
    lento_engine::probe(input)?; // exit 3/4 for a missing or undecodable file
    nav.note_opened(input);
    let sctx = match sess::open(g, cfg, input) {
        Ok(c) => c,
        // A later track whose session cannot be opened is skipped, not the whole playlist.
        Err(e) if !first => {
            if let Some(t) = nav.current.and_then(|c| nav.list.tracks.get_mut(c)) {
                t.missing = true;
            }
            nav.on_song_ended();
            return Ok(Some(format!("{}: {e}", input.display())));
        }
        Err(e) => return Err(e),
    };
    if let Some(c) = &sctx {
        c.warnings
            .iter()
            .for_each(|w| eprintln!("lento: warning: {w}"));
    }
    let eff = cfg.resolve(sctx.as_ref().and_then(sess::layer).as_ref());
    let mut fx_warnings = Vec::new();
    let effects = crate::fx::resolve(&a.processing, cfg, &mut fx_warnings)?;
    if g.quiet == 0 {
        fx_warnings
            .iter()
            .for_each(|w| eprintln!("lento: warning: {w}"));
        if crate::fx::export_only(&a.processing) {
            eprintln!("lento: warning: fades and normalisation apply to render only");
        }
    }
    let params = Params {
        speed: eff.speed.value,
        pitch: eff.pitch.value,
        quality: eff.quality.value,
        ..Params::default()
    };
    // `--device` is in the flag layer, so it beats `LENTO_DEVICE` and the config file.
    let device = eff.device.value.as_deref();
    if slot.is_none() {
        let (engine, events) =
            wrap(Engine::live(EngineConfig::with_params(params), device).map_err(device_error)?);
        *slot = Some((engine, Box::new(events)));
    }
    let Some((engine, events)) = slot.as_mut() else {
        return Err(CliError::Other(tr!("cli-err-no-engine")));
    };
    let (engine, events) = (&*engine, &mut **events);
    for c in crate::fx::commands(&effects, a.processing.loop_count) {
        engine.send(c);
    }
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
        aux: lento_control::Aux {
            trace: lento_control::Aux::open_trace(),
            nav: std::mem::take(nav),
            ..lento_control::Aux::default()
        },
    };
    view.aux.stems_offer = cached_stems(input, view.session.stems.model.as_deref());
    flags_to_view(&mut view, &a.processing, &effects);
    if !first {
        // The engine still has the last track's settings: this track's own come from its
        // session (and the flags), so a track change resets what the last one had.
        engine.send(Command::SetSpeed(params.speed.ratio()));
        engine.send(Command::SetPitch {
            semitones: params.pitch.semitones(),
            cents: params.pitch.cents(),
        });
        engine.send(Command::SetQuality(params.quality));
    }
    // The song's saved EQ, channel mode, balance and volume (with the flags on top, see
    // `flags_to_view`) reach the engine on every track, the first one too.
    view.aux.mix.rewind_default = cfg.playback.rewind_on_stop.unwrap_or(0.0);
    view.mix_commands().into_iter().for_each(|c| engine.send(c));
    let start = a
        .start
        .as_deref()
        .filter(|_| first)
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
            lento_control::train::check_span(v, f).map_err(CliError::Usage)?;
        }
    }
    // `--loop @name` recalls a saved loop; the other `--loop` forms are for `render`.
    let loop_name = p
        .loop_
        .as_deref()
        .and_then(|v| v.strip_prefix('@'))
        .filter(|_| first)
        .map(str::to_owned);
    if let Some(n) = &loop_name
        && !view.session.loops.iter().any(|l| &l.name == n)
    {
        return Err(CliError::Usage(
            tr!("cli-err-no-saved-loop", "n" => format!("{n:?}")),
        ));
    }
    let init = Init {
        path: input.to_path_buf(),
        start,
        paused: a.paused && first,
        offset_ms: cfg.playhead_offset_ms(),
        flags: if first {
            lento_control::train::Flags {
                pre_roll: p.pre_roll.clone(),
                gap: p.gap.clone(),
                count_in: p.count_in,
                beats_per_loop: p.beats_per_loop,
                trainer: a.trainer,
                trainer_start: a.trainer_start,
                trainer_target: a.trainer_target,
                trainer_step: a.trainer_step,
                trainer_every: a.trainer_every,
                rewind_on_stop: a.rewind_on_stop,
                start_delay: a.start_delay,
                loop_count: p.loop_count,
                formant: !p.no_formant,
            }
        } else {
            Default::default()
        },
        loop_name,
    };
    crate::signal::install();
    let interactive = std::io::stdin().is_terminal();
    if a.no_tui && a.paused && !interactive {
        return Err(CliError::Usage(tr!("cli-err-paused-terminal")));
    }
    let mut keys = TermKeys {
        interactive,
        trace: lento_control::Aux::open_trace(),
    };
    let title = input
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let res = if a.no_tui {
        let _guard = interactive
            .then(|| screen::Guard::new(false))
            .transpose()
            .map_err(|e| CliError::Other(e.to_string()))?;
        let mut screen = LineScreen::new(std::io::stderr());
        let r = run_loop_with(
            engine,
            events,
            &mut keys,
            &mut screen,
            &mut view,
            sctx.as_ref(),
            &init,
            lento_control::analysis::default_cache(),
        );
        screen.finish();
        r
    } else {
        let _guard = screen::Guard::new(true).map_err(|e| CliError::Other(e.to_string()))?;
        let mut screen = TuiScreen::stdout(title, PeakSource::new(engine))
            .map_err(|e| CliError::Other(e.to_string()))?;
        run_loop_with(
            engine,
            events,
            &mut keys,
            &mut screen,
            &mut view,
            sctx.as_ref(),
            &init,
            lento_control::analysis::default_cache(),
        )
    };
    *nav = std::mem::take(&mut view.aux.nav);
    res
}

/// Puts `--eq*`, `--preamp`, `--channel`, `--balance` and `--gain` into the view's session, so
/// the keys step from them, the status line shows them and the session saves them. The
/// engine commands for the flags are sent separately (`fx::commands`).
fn flags_to_view(view: &mut View, p: &crate::args::Processing, e: &lento_render::Effects) {
    use lento_control::mix::MixAction as M;
    if p.eq.is_some() || p.eq_preset.is_some() || p.preamp.is_some() {
        for (band, db) in (0u8..).zip(e.eq_bands) {
            view.mix_plan(M::EqBand { band, db });
        }
        view.mix_plan(M::Preamp(e.eq_preamp_db));
    }
    if p.channel.is_some() {
        view.mix_plan(M::SetChannelMode(e.channel_mode));
    }
    if p.balance.is_some() {
        view.mix_plan(M::Balance(e.balance));
    }
    if let Some(db) = e.gain_db {
        view.mix_plan(M::Volume(db));
    }
    view.msg.clear();
}

fn reject_unsupported(a: &PlayArgs) -> Result<(), CliError> {
    let p = &a.processing;
    if p.speed.as_deref().is_some_and(|s| s.contains(',')) {
        return Err(CliError::Usage(tr!("cli-err-play-one-speed")));
    }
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
        return Err(CliError::Usage(tr!("cli-err-play-flags")));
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
        EngineError::Output(m) => CliError::Device(tr!("cli-err-audio-output", "m" => m)),
        e => CliError::Other(e.to_string()),
    }
}
