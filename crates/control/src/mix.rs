// SPDX-License-Identifier: GPL-3.0-or-later
//! EQ, mix, bypass and reset actions (M4-12; SPEC-DSP-010..012, SPEC-PLAY-050..052,
//! SPEC-PLAY-020 AC6, SPEC-PLAY-030 AC5, SPEC-SESS-024). `Action::Mix(MixAction)` goes through
//! `plan` like every other action. The values live in `View::session` (so they are saved and
//! restored per song); limiter, mono processing and the user presets are in `Aux::mix`.
//! The view is optimistic: it changes at once and the commands follow it.

use lento_engine::{ChannelMode, Command, EQ_BANDS, EQ_PRESETS, EqSettings, MAX_VOLUME_DB};
use lento_session::{ChannelMode as SessMode, Eq, EqBand, Session};
use lento_types::{Pitch, Speed};

use crate::actions::View;

/// The EQ band range in dB (SPEC-DSP-010).
pub const EQ_RANGE_DB: f32 = 12.0;
/// The preamp range in dB.
pub const PREAMP_MIN_DB: f32 = -12.0;
/// The preamp range in dB.
pub const PREAMP_MAX_DB: f32 = 6.0;
/// Below this the volume is muted (SPEC-PLAY-050 AC1).
pub const VOLUME_FLOOR_DB: f32 = -60.0;
/// Number of numbered user preset slots (SPEC-DSP-012 AC2).
pub const USER_SLOTS: usize = 10;

/// What the EQ & Mix keys and panel ask for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MixAction {
    /// One band to an absolute gain (dB).
    EqBand {
        band: u8,
        db: f32,
    },
    /// One band by a step (dB).
    EqStep {
        band: u8,
        db: f32,
    },
    /// The preamp, absolute (dB).
    Preamp(f32),
    /// The preamp by a step (dB).
    PreampStep(f32),
    /// Preamp = -0.5 x the largest positive band (SPEC-DSP-012 AC3).
    AutoPreamp,
    /// EQ bypass (`E`).
    ToggleEq,
    /// Process bypass (`B`).
    ToggleBypass,
    /// A built-in preset by index into `EQ_PRESETS`.
    Preset(u8),
    /// Recall user preset slot 1..=10.
    RecallPreset(u8),
    /// Store the current EQ in user preset slot 1..=10.
    StorePreset(u8),
    SetChannelMode(ChannelMode),
    CycleChannelMode,
    /// Balance, -100..=100.
    Balance(f32),
    BalanceStep(f32),
    /// Mono processing (one-channel stretch, SPEC-PLAY-052 AC3).
    ToggleMono,
    ToggleLimiter,
    /// Formant preservation (`SPEC-PLAY-030` AC6), stored per song.
    ToggleFormant,
    /// Volume in dB (`-inf` is mute).
    Volume(f32),
    VolumeStep(f32),
    /// Speed, pitch, volume, balance, channel mode and EQ back to defaults; loops and markers stay.
    ResetSong,
    /// Toggle between this speed (percent) and 100 % (SPEC-PLAY-020 AC6).
    SpeedPreset(f64),
    /// Toggle between 0 and the last non-zero pitch (SPEC-PLAY-030 AC5).
    PitchToggle,
}

/// A user EQ preset (SPEC-DSP-012 AC2).
#[derive(Debug, Clone, PartialEq)]
pub struct UserPreset {
    pub name: String,
    pub bands: [f32; EQ_BANDS],
    pub preamp_db: f32,
}

/// Mix state that is not in the session.
#[derive(Debug, Clone, PartialEq)]
pub struct MixState {
    /// The limiter (on by default).
    pub limiter: bool,
    /// Mono processing.
    pub mono: bool,
    /// Numbered user preset slots 1..=10 (index 0 is slot 1). The frontend loads them from
    /// the config at startup and saves the slots `take_stored` names (`[eq.presets.N]`).
    pub presets: [Option<UserPreset>; USER_SLOTS],
    /// Slots (1..=10) stored since the last `take_stored`, for the frontend to save.
    stored: Vec<u8>,
    /// The last non-zero pitch in cents (for the toggle).
    pub last_pitch: i32,
    /// Rewind on stop from the config, seconds; a song's own non-zero value wins.
    pub rewind_default: f64,
}

impl MixState {
    /// The slots stored since the last call, each with its preset, to save in the config.
    pub fn take_stored(&mut self) -> Vec<(u8, UserPreset)> {
        let slots = std::mem::take(&mut self.stored);
        let mut out = Vec::new();
        for n in slots {
            if let Some(Some(p)) = self.presets.get(usize::from(n) - 1) {
                out.push((n, p.clone()));
            }
        }
        out
    }
}

impl Default for MixState {
    fn default() -> Self {
        Self {
            limiter: true,
            mono: false,
            presets: Default::default(),
            stored: Vec::new(),
            last_pitch: 0,
            rewind_default: 0.0,
        }
    }
}

fn snap_half(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else {
        (x * 2.0).round() / 2.0
    }
}

fn engine_mode(m: SessMode) -> ChannelMode {
    match m {
        SessMode::Stereo => ChannelMode::Stereo,
        SessMode::Left => ChannelMode::Left,
        SessMode::Right => ChannelMode::Right,
        SessMode::Mono => ChannelMode::Mono,
        SessMode::Swap => ChannelMode::Swap,
        SessMode::Invert => ChannelMode::Invert,
    }
}

fn session_mode(m: ChannelMode) -> SessMode {
    match m {
        ChannelMode::Stereo => SessMode::Stereo,
        ChannelMode::Left => SessMode::Left,
        ChannelMode::Right => SessMode::Right,
        ChannelMode::Mono => SessMode::Mono,
        ChannelMode::Swap => SessMode::Swap,
        ChannelMode::Invert => SessMode::Invert,
    }
}

/// The channel modes in cycling order.
pub const MODES: [ChannelMode; 6] = [
    ChannelMode::Stereo,
    ChannelMode::Left,
    ChannelMode::Right,
    ChannelMode::Mono,
    ChannelMode::Swap,
    ChannelMode::Invert,
];

/// The name shown for a mode.
/// "on" or "off" in the current language.
pub(crate) fn onoff(on: bool) -> String {
    if on { tr!("msg-on") } else { tr!("msg-off") }
}

/// `mode_name` in the current language.
pub fn mode_label(m: ChannelMode) -> String {
    match m {
        ChannelMode::Stereo => tr!("mode-stereo"),
        ChannelMode::Left => tr!("mode-left"),
        ChannelMode::Right => tr!("mode-right"),
        ChannelMode::Mono => tr!("mode-mono"),
        ChannelMode::Swap => tr!("mode-swap"),
        ChannelMode::Invert => tr!("mode-invert"),
    }
}

pub fn mode_name(m: ChannelMode) -> &'static str {
    match m {
        ChannelMode::Stereo => "stereo",
        ChannelMode::Left => "left",
        ChannelMode::Right => "right",
        ChannelMode::Mono => "mono",
        ChannelMode::Swap => "swap",
        ChannelMode::Invert => "invert",
    }
}

/// The session's EQ as engine settings (missing bands are 0 dB).
pub fn eq_of(s: &Session) -> EqSettings {
    let mut e = EqSettings::default();
    for (i, b) in s.eq.bands.iter().take(EQ_BANDS).enumerate() {
        e.bands[i] = snap_half((b.gain_db as f32).clamp(-EQ_RANGE_DB, EQ_RANGE_DB));
    }
    e.preamp_db = snap_half((s.eq.preamp_db as f32).clamp(PREAMP_MIN_DB, PREAMP_MAX_DB));
    e.bypass = s.eq.bypass;
    e
}

fn store_eq(s: &mut Session, e: &EqSettings) {
    let last = EQ_BANDS - 1;
    s.eq = Eq {
        bypass: e.bypass,
        preamp_db: f64::from(e.preamp_db),
        bands: (0..EQ_BANDS)
            .map(|i| EqBand {
                r#type: match i {
                    0 => "lowshelf",
                    i if i == last => "highshelf",
                    _ => "peaking",
                }
                .into(),
                freq: lento_engine::EQ_BAND_HZ[i],
                gain_db: f64::from(e.bands[i]),
                q: 1.41,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
}

impl View {
    /// The EQ as shown (bands, preamp, bypass).
    pub fn eq(&self) -> EqSettings {
        eq_of(&self.session)
    }

    /// The channel mode as shown.
    pub fn channel_mode(&self) -> ChannelMode {
        engine_mode(self.session.playback.channel_mode)
    }

    /// Balance, -100..=100.
    pub fn balance(&self) -> f32 {
        self.session.playback.balance as f32
    }

    /// Volume in dB (`-inf` when muted).
    pub fn volume_db(&self) -> f32 {
        let v = self.session.playback.volume;
        if v <= 0.0 {
            f32::NEG_INFINITY
        } else {
            (20.0 * v.log10()) as f32
        }
    }

    /// The commands that put the session's EQ, balance, channel mode, volume and bypass (and
    /// `Aux::mix` mono and limiter) on the engine: a song just opened.
    pub fn mix_commands(&self) -> Vec<Command> {
        let e = self.eq();
        vec![
            Command::SetEqBands {
                bands: e.bands,
                preamp_db: e.preamp_db,
            },
            Command::SetEqBypass(e.bypass),
            Command::SetChannelMode(self.channel_mode()),
            Command::SetBalance(self.balance()),
            Command::SetVolume(snap_half(self.volume_db())),
            Command::SetBypass(self.session.playback.bypass),
            Command::SetMonoProcessing(self.aux.mix.mono),
            Command::SetLimiter(self.aux.mix.limiter),
            Command::SetFormant(self.session.playback.formant),
            self.rewind_command(),
        ]
    }

    /// Rewind on stop: the song's own value when set, else the config's (`SPEC-PLAY-010` AC3).
    pub fn rewind_command(&self) -> Command {
        let own = self.session.playback.rewind_on_stop_s;
        Command::SetRewindOnStop(if own > 0.0 {
            own
        } else {
            self.aux.mix.rewind_default
        })
    }

    fn put_eq(&mut self, e: &EqSettings) {
        store_eq(&mut self.session, e);
        self.aux.dirty = true;
    }

    fn put_volume(&mut self, db: f32) -> Vec<Command> {
        let db = if db.is_nan() {
            0.0
        } else {
            db.min(MAX_VOLUME_DB)
        };
        let db = if db < VOLUME_FLOOR_DB {
            f32::NEG_INFINITY
        } else {
            snap_half(db)
        };
        self.session.playback.volume = if db.is_finite() {
            10f64.powf(f64::from(db) / 20.0)
        } else {
            0.0
        };
        self.aux.dirty = true;
        self.msg = if db.is_finite() {
            tr!("msg-volume", "db" => format!("{db:+.1}"))
        } else {
            tr!("msg-volume-muted")
        };
        vec![Command::SetVolume(db)]
    }

    fn put_bands(&mut self, bands: [f32; EQ_BANDS], pre: f32) -> Vec<Command> {
        let mut e = self.eq();
        e.bands = bands.map(|b| snap_half(b.clamp(-EQ_RANGE_DB, EQ_RANGE_DB)));
        e.preamp_db = snap_half(pre.clamp(PREAMP_MIN_DB, PREAMP_MAX_DB));
        self.put_eq(&e);
        vec![Command::SetEqBands {
            bands: e.bands,
            preamp_db: e.preamp_db,
        }]
    }

    fn put_balance(&mut self, b: f32) -> Vec<Command> {
        let b = if b.is_nan() {
            0.0
        } else {
            b.clamp(-100.0, 100.0).round()
        };
        self.session.playback.balance = f64::from(b);
        self.aux.dirty = true;
        self.msg = tr!("msg-balance", "b" => format!("{b:+.0}"));
        vec![Command::SetBalance(b)]
    }

    fn put_mode(&mut self, m: ChannelMode) -> Vec<Command> {
        self.session.playback.channel_mode = session_mode(m);
        self.aux.dirty = true;
        self.msg = tr!("msg-channels", "mode" => mode_label(m));
        vec![Command::SetChannelMode(m)]
    }

    fn slot(&mut self, n: u8) -> Option<usize> {
        let i = usize::from(n).checked_sub(1).filter(|i| *i < USER_SLOTS);
        if i.is_none() {
            self.msg = tr!("msg-no-preset-slot", "n" => n);
        }
        i
    }

    fn eq_band(&mut self, band: u8, db: f32, relative: bool) -> Vec<Command> {
        let mut e = self.eq();
        let Some(cur) = e.bands.get_mut(usize::from(band)) else {
            self.msg = tr!("msg-no-eq-band", "n" => band);
            return vec![];
        };
        let db =
            snap_half((if relative { *cur + db } else { db }).clamp(-EQ_RANGE_DB, EQ_RANGE_DB));
        *cur = db;
        self.put_eq(&e);
        vec![Command::SetEq {
            band: usize::from(band),
            db,
        }]
    }

    /// Turns a mix action into engine commands (called by `plan`).
    pub fn mix_plan(&mut self, a: MixAction) -> Vec<Command> {
        use MixAction as M;
        let e = self.eq();
        match a {
            M::EqBand { band, db } => self.eq_band(band, db, false),
            M::EqStep { band, db } => self.eq_band(band, db, true),
            M::Preamp(db) => self.put_bands(e.bands, db),
            M::PreampStep(d) => self.put_bands(e.bands, e.preamp_db + d),
            M::AutoPreamp => {
                let top = e.bands.iter().copied().fold(0.0_f32, f32::max);
                self.put_bands(e.bands, -0.5 * top)
            }
            M::ToggleEq => {
                let mut e = e;
                e.bypass = !e.bypass;
                self.put_eq(&e);
                self.msg = tr!("msg-eq-state", "s" => onoff(!e.bypass));
                vec![Command::SetEqBypass(e.bypass)]
            }
            M::ToggleBypass => {
                let b = !self.session.playback.bypass;
                self.session.playback.bypass = b;
                self.aux.dirty = true;
                self.msg = tr!("msg-bypass-state", "s" => onoff(b));
                vec![Command::SetBypass(b)]
            }
            M::Preset(i) => match EQ_PRESETS.get(usize::from(i)) {
                Some(p) => {
                    self.msg = tr!("msg-eq-preset", "name" => p.name);
                    self.put_bands(p.bands, p.preamp_db)
                }
                None => vec![],
            },
            M::RecallPreset(n) => {
                match self.slot(n).and_then(|i| self.aux.mix.presets[i].clone()) {
                    Some(p) => {
                        self.msg = tr!("msg-eq-preset-n", "n" => n, "name" => p.name);
                        self.put_bands(p.bands, p.preamp_db)
                    }
                    None => {
                        if usize::from(n) <= USER_SLOTS {
                            self.msg = tr!("msg-eq-preset-empty", "n" => n);
                        }
                        vec![]
                    }
                }
            }
            M::StorePreset(n) => {
                if let Some(i) = self.slot(n) {
                    self.aux.mix.presets[i] = Some(UserPreset {
                        name: format!("Preset {n}"),
                        bands: e.bands,
                        preamp_db: e.preamp_db,
                    });
                    self.aux.mix.stored.push(n);
                    self.msg = tr!("msg-eq-stored", "n" => n);
                }
                vec![]
            }
            M::SetChannelMode(m) => self.put_mode(m),
            M::CycleChannelMode => {
                let i = MODES
                    .iter()
                    .position(|m| *m == self.channel_mode())
                    .unwrap_or(0);
                self.put_mode(MODES[(i + 1) % MODES.len()])
            }
            M::Balance(b) => self.put_balance(b),
            M::BalanceStep(d) => self.put_balance(self.balance() + d),
            M::ToggleMono => {
                self.aux.mix.mono = !self.aux.mix.mono;
                let on = self.aux.mix.mono;
                self.msg = tr!("msg-mono-state", "s" => onoff(on));
                vec![Command::SetMonoProcessing(on)]
            }
            M::ToggleFormant => {
                let on = !self.session.playback.formant;
                self.session.playback.formant = on;
                self.aux.dirty = true;
                self.msg = tr!("msg-formant-state", "s" => onoff(on));
                vec![Command::SetFormant(on)]
            }
            M::ToggleLimiter => {
                self.aux.mix.limiter = !self.aux.mix.limiter;
                let on = self.aux.mix.limiter;
                self.msg = tr!("msg-limiter-state", "s" => onoff(on));
                vec![Command::SetLimiter(on)]
            }
            M::Volume(db) => self.put_volume(db),
            M::VolumeStep(d) => {
                let cur = self.volume_db();
                let base = if cur.is_finite() {
                    cur
                } else {
                    VOLUME_FLOOR_DB
                };
                self.put_volume(base + d)
            }
            M::ResetSong => {
                // Bypass, mono and the limiter are not session fields (SESS-024): kept.
                self.session.reset_song();
                self.aux.dirty = true;
                (self.speed, self.pitch) = (Speed::NORMAL, Pitch::ZERO);
                self.aux.pending_params += 2;
                self.msg = tr!("msg-song-settings-reset");
                let mut v = vec![
                    Command::SetSpeed(1.0),
                    Command::SetPitch {
                        semitones: 0,
                        cents: 0,
                    },
                ];
                v.extend(self.mix_commands().into_iter().take(5));
                v
            }
            M::SpeedPreset(pct) => {
                let target = if (self.speed.percent() - pct).abs() < 0.05 {
                    100.0
                } else {
                    pct
                };
                self.speed = Speed::from_percent(target).value;
                self.aux.pending_params += 1;
                self.msg = tr!("msg-speed", "pct" => format!("{:.0}", self.speed.percent()));
                vec![Command::SetSpeed(self.speed.ratio())]
            }
            M::PitchToggle => {
                let cents = self.pitch.total_cents();
                let to = if cents != 0 {
                    self.aux.mix.last_pitch = cents;
                    0
                } else if self.aux.mix.last_pitch != 0 {
                    self.aux.mix.last_pitch
                } else {
                    self.msg = tr!("msg-no-earlier-pitch-to-go-back");
                    return vec![];
                };
                self.pitch = Pitch::from_cents(to).value;
                self.aux.pending_params += 1;
                vec![Command::SetPitch {
                    semitones: self.pitch.semitones(),
                    cents: self.pitch.cents(),
                }]
            }
        }
    }

    /// Remembers a non-zero pitch before a reset (for the pitch toggle).
    pub(crate) fn remember_pitch(&mut self) {
        let c = self.pitch.total_cents();
        if c != 0 {
            self.aux.mix.last_pitch = c;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{Action, Code, Key, Mods, gui_map, plan, tui_map};
    use lento_engine::{Engine, EngineConfig};

    fn view() -> View {
        crate::new_view(Session::default(), Speed::NORMAL, Pitch::ZERO)
    }

    fn run(v: &mut View, a: Action) -> Vec<Command> {
        let p = plan(v, a);
        for c in &p.commands {
            v.note_sent(c);
        }
        p.commands
    }

    fn mix(v: &mut View, a: MixAction) -> Vec<Command> {
        run(v, Action::Mix(a))
    }

    const NONE: Mods = Mods::NONE;
    const ALT: Mods = Mods {
        shift: false,
        ctrl: false,
        alt: true,
    };
    const CTRL_ALT: Mods = Mods {
        shift: false,
        ctrl: true,
        alt: true,
    };
    const CTRL_SHIFT: Mods = Mods {
        shift: true,
        ctrl: true,
        alt: false,
    };

    fn ch(c: char, m: Mods) -> Key {
        Key::new(Code::Char(c), m)
    }

    #[test]
    fn every_gui_binding_plans_its_commands() {
        use MixAction as M;
        let table: Vec<(Key, MixAction, Vec<Command>)> = vec![
            (ch('e', NONE), M::ToggleEq, vec![Command::SetEqBypass(true)]),
            (
                ch('b', NONE),
                M::ToggleBypass,
                vec![Command::SetBypass(true)],
            ),
            (
                ch('k', NONE),
                M::CycleChannelMode,
                vec![Command::SetChannelMode(ChannelMode::Left)],
            ),
            (
                Key::new(Code::Up, ALT),
                M::VolumeStep(1.0),
                vec![Command::SetVolume(1.0)],
            ),
            (
                Key::new(Code::Down, ALT),
                M::VolumeStep(-1.0),
                vec![Command::SetVolume(-1.0)],
            ),
            (
                Key::new(Code::Left, ALT),
                M::BalanceStep(-10.0),
                vec![Command::SetBalance(-10.0)],
            ),
            (
                Key::new(Code::Right, ALT),
                M::BalanceStep(10.0),
                vec![Command::SetBalance(10.0)],
            ),
            (
                ch('u', NONE),
                M::SpeedPreset(50.0),
                vec![Command::SetSpeed(0.5)],
            ),
            (
                ch('i', NONE),
                M::SpeedPreset(75.0),
                vec![Command::SetSpeed(0.75)],
            ),
            (ch('y', NONE), M::PitchToggle, vec![]),
            (ch('1', ALT), M::RecallPreset(1), vec![]),
            (ch('9', ALT), M::RecallPreset(9), vec![]),
            (ch('0', ALT), M::RecallPreset(10), vec![]),
            (ch('3', CTRL_ALT), M::StorePreset(3), vec![]),
            (ch('0', CTRL_ALT), M::StorePreset(10), vec![]),
            (
                ch('r', CTRL_SHIFT),
                M::ResetSong,
                vec![Command::SetSpeed(1.0)],
            ),
        ];
        for (k, want, cmds) in table {
            assert_eq!(gui_map(k), Some(Action::Mix(want)), "{k:?}");
            let mut v = view();
            let got = run(&mut v, Action::Mix(want));
            if !cmds.is_empty() {
                assert_eq!(got[..cmds.len()], cmds[..], "{k:?}");
            }
        }
    }

    #[test]
    fn terminal_has_bypass_and_eq_keys() {
        assert_eq!(
            tui_map(ch('e', NONE)),
            Some(Action::Mix(MixAction::ToggleEq))
        );
        assert_eq!(
            tui_map(ch('b', NONE)),
            Some(Action::Mix(MixAction::ToggleBypass))
        );
    }

    #[test]
    fn help_lists_the_new_keys() {
        let all: Vec<&str> = crate::HELP
            .iter()
            .flat_map(|(_, rows)| rows.iter().map(|r| r.1))
            .collect();
        assert!(all.iter().any(|t| t.contains("eq-")));
        assert!(all.iter().any(|t| t.contains("bypass")));
        let gui: Vec<_> = crate::gui_help()
            .into_iter()
            .flat_map(|(_, r)| r.into_iter().map(|x| x.1))
            .collect();
        assert!(gui.iter().any(|t| t.contains("keys-eq-preset")));
    }

    #[test]
    fn eq_band_steps_snap_clamp_and_stay_optimistic() {
        let mut v = view();
        let c = mix(&mut v, MixAction::EqStep { band: 3, db: 0.5 });
        assert_eq!(c, vec![Command::SetEq { band: 3, db: 0.5 }]);
        mix(&mut v, MixAction::EqBand { band: 3, db: 99.0 });
        assert_eq!(v.eq().bands[3], 12.0);
        mix(&mut v, MixAction::EqBand { band: 3, db: 1.26 });
        assert_eq!(v.eq().bands[3], 1.5);
        assert!(v.aux.dirty);
        assert!(mix(&mut v, MixAction::EqBand { band: 10, db: 1.0 }).is_empty());
    }

    #[test]
    fn bypass_keeps_band_values_and_toggles_back() {
        let mut v = view();
        mix(&mut v, MixAction::EqBand { band: 0, db: 4.0 });
        assert_eq!(
            mix(&mut v, MixAction::ToggleEq),
            vec![Command::SetEqBypass(true)]
        );
        assert_eq!(v.eq().bands[0], 4.0);
        assert!(v.eq().bypass);
        assert_eq!(
            mix(&mut v, MixAction::ToggleEq),
            vec![Command::SetEqBypass(false)]
        );
    }

    #[test]
    fn builtin_presets_apply_and_auto_preamp_follows_ac3() {
        let mut v = view();
        for (i, p) in EQ_PRESETS.iter().enumerate() {
            let c = mix(&mut v, MixAction::Preset(i as u8));
            assert_eq!(
                c,
                vec![Command::SetEqBands {
                    bands: p.bands,
                    preamp_db: p.preamp_db
                }]
            );
        }
        mix(&mut v, MixAction::Preset(1)); // +6 at most
        mix(&mut v, MixAction::AutoPreamp);
        assert_eq!(v.eq().preamp_db, -3.0);
    }

    #[test]
    fn user_slots_store_and_recall() {
        let mut v = view();
        assert!(mix(&mut v, MixAction::RecallPreset(2)).is_empty());
        assert!(v.msg.contains("empty"));
        mix(&mut v, MixAction::EqBand { band: 5, db: 3.0 });
        mix(&mut v, MixAction::Preamp(-2.0));
        mix(&mut v, MixAction::StorePreset(2));
        let stored = v.aux.mix.take_stored();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].0, 2);
        assert!(v.aux.mix.take_stored().is_empty());
        mix(&mut v, MixAction::Preset(0));
        assert_eq!(v.eq().bands[5], 0.0);
        let c = mix(&mut v, MixAction::RecallPreset(2));
        assert!(matches!(c[0], Command::SetEqBands { preamp_db, .. } if preamp_db == -2.0));
        assert_eq!(v.eq().bands[5], 3.0);
        assert!(mix(&mut v, MixAction::RecallPreset(11)).is_empty());
    }

    #[test]
    fn volume_goes_to_plus_12_and_mutes_below_the_floor() {
        let mut v = view();
        assert_eq!(
            mix(&mut v, MixAction::Volume(30.0)),
            vec![Command::SetVolume(12.0)]
        );
        assert!((v.volume_db() - 12.0).abs() < 0.01);
        mix(&mut v, MixAction::Volume(-61.0));
        assert_eq!(v.session.playback.volume, 0.0);
        let c = mix(&mut v, MixAction::VolumeStep(1.0));
        assert_eq!(c, vec![Command::SetVolume(-59.0)]);
    }

    #[test]
    fn balance_and_channel_mode() {
        let mut v = view();
        assert_eq!(
            mix(&mut v, MixAction::Balance(-250.0)),
            vec![Command::SetBalance(-100.0)]
        );
        for _ in 0..6 {
            mix(&mut v, MixAction::CycleChannelMode);
        }
        assert_eq!(
            v.channel_mode(),
            ChannelMode::Stereo,
            "six steps come round"
        );
        mix(&mut v, MixAction::SetChannelMode(ChannelMode::Swap));
        assert_eq!(v.session.playback.channel_mode, SessMode::Swap);
        assert_eq!(
            mix(&mut v, MixAction::ToggleMono),
            vec![Command::SetMonoProcessing(true)]
        );
        assert_eq!(
            mix(&mut v, MixAction::ToggleLimiter),
            vec![Command::SetLimiter(false)]
        );
    }

    #[test]
    fn speed_and_pitch_toggles() {
        let mut v = view();
        mix(&mut v, MixAction::SpeedPreset(50.0));
        assert_eq!(v.speed.percent(), 50.0);
        assert_eq!(
            mix(&mut v, MixAction::SpeedPreset(50.0)),
            vec![Command::SetSpeed(1.0)]
        );
        mix(&mut v, MixAction::SpeedPreset(75.0));
        assert_eq!(v.speed.percent(), 75.0);
        assert!(mix(&mut v, MixAction::PitchToggle).is_empty());
        run(&mut v, Action::PitchStep(200));
        let c = mix(&mut v, MixAction::PitchToggle);
        assert_eq!(
            c,
            vec![Command::SetPitch {
                semitones: 0,
                cents: 0
            }]
        );
        let c = mix(&mut v, MixAction::PitchToggle);
        assert_eq!(
            c,
            vec![Command::SetPitch {
                semitones: 2,
                cents: 0
            }]
        );
        run(&mut v, Action::PitchReset);
        mix(&mut v, MixAction::PitchToggle);
        assert_eq!(v.pitch.total_cents(), 200, "reset also remembers the pitch");
    }

    #[test]
    fn reset_song_keeps_loops_and_markers() {
        let mut v = view();
        v.duration = 100.0;
        v.pos = 5.0;
        run(&mut v, Action::AddMarker);
        mix(&mut v, MixAction::Volume(-6.0));
        mix(&mut v, MixAction::Balance(40.0));
        mix(&mut v, MixAction::SetChannelMode(ChannelMode::Mono));
        mix(&mut v, MixAction::Preset(1));
        run(&mut v, Action::SpeedStep(-20.0));
        let c = mix(&mut v, MixAction::ResetSong);
        assert_eq!(c[0], Command::SetSpeed(1.0));
        assert!(c.contains(&Command::SetBalance(0.0)));
        assert!(c.contains(&Command::SetChannelMode(ChannelMode::Stereo)));
        assert!(c.contains(&Command::SetVolume(0.0)));
        assert_eq!(v.eq().bands, [0.0; EQ_BANDS]);
        assert_eq!(v.speed, Speed::NORMAL);
        assert_eq!(v.session.markers.len(), 1);
    }

    #[test]
    fn open_song_commands_restore_the_session() {
        let mut v = view();
        mix(&mut v, MixAction::Preset(2));
        mix(&mut v, MixAction::Balance(25.0));
        let c = v.mix_commands();
        assert!(c.contains(&Command::SetBalance(25.0)));
        assert!(
            c.iter()
                .any(|c| matches!(c, Command::SetEqBands { bands, .. } if bands[0] == -12.0))
        );
    }

    #[test]
    fn commands_reach_a_null_engine() {
        let (engine, _rx) = Engine::new(EngineConfig::default()).unwrap();
        let mut v = view();
        for a in [
            MixAction::Volume(6.0),
            MixAction::Balance(30.0),
            MixAction::SetChannelMode(ChannelMode::Right),
            MixAction::ToggleLimiter,
            MixAction::ToggleEq,
        ] {
            for c in mix(&mut v, a) {
                engine.send(c);
            }
        }
        let t = std::time::Instant::now();
        loop {
            let p = engine.snapshot().params;
            if p.volume_db == 6.0
                && p.balance == 30.0
                && p.channel_mode == ChannelMode::Right
                && !p.limiter
                && p.eq.bypass
            {
                break;
            }
            assert!(
                t.elapsed().as_secs() < 5,
                "engine did not take the commands"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
