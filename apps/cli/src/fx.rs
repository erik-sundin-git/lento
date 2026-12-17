// SPDX-License-Identifier: GPL-3.0-or-later
//! Effect flags shared by `play`, `render` and `batch` (SPEC-CLI-004 `[v1]`): EQ, preamp,
//! channel mode, balance, gain, fades and normalisation.

use lento_config::Config;
use lento_engine::{Command, EQ_BAND_HZ, EQ_BANDS, eq_preset};
use lento_render::{ChannelMode, Effects, MAX_FADE_SECS};

use crate::args::{ChannelArg, Processing};
use crate::exit::CliError;

const BAND_DB: f32 = 12.0;
const PREAMP_DB: (f32, f32) = (-12.0, 6.0);

fn usage(s: impl Into<String>) -> CliError {
    CliError::Usage(s.into())
}

impl From<ChannelArg> for ChannelMode {
    fn from(c: ChannelArg) -> Self {
        match c {
            ChannelArg::Stereo => ChannelMode::Stereo,
            ChannelArg::Left => ChannelMode::Left,
            ChannelArg::Right => ChannelMode::Right,
            ChannelArg::Mono => ChannelMode::Mono,
            ChannelArg::Swap => ChannelMode::Swap,
            ChannelArg::Invert => ChannelMode::Invert,
        }
    }
}

/// `1k`, `60`, `2.5k`, `250hz`: a frequency in Hz.
fn parse_hz(s: &str) -> Result<f64, CliError> {
    let t = s.trim().to_ascii_lowercase();
    let t = t.strip_suffix("hz").unwrap_or(&t);
    let (num, mul) = t.strip_suffix('k').map_or((t, 1.0), |n| (n, 1000.0));
    match num.trim().parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(v * mul),
        _ => Err(usage(tr!("cli-err-bad-eq-freq", "s" => format!("{s:?}")))),
    }
}

fn parse_db(s: &str) -> Result<f32, CliError> {
    let t = s.trim().to_ascii_lowercase();
    let t = t.strip_suffix("db").unwrap_or(&t).trim().to_owned();
    match t.parse::<f32>() {
        Ok(v) if v.is_finite() => Ok(v),
        _ => Err(usage(tr!("cli-err-bad-eq-gain", "s" => format!("{s:?}")))),
    }
}

/// The band nearest to `hz` on a log scale.
fn nearest_band(hz: f64) -> usize {
    let dist = |b: &f64| (hz.ln() - b.ln()).abs();
    (0..EQ_BANDS)
        .min_by(|&a, &b| dist(&EQ_BAND_HZ[a]).total_cmp(&dist(&EQ_BAND_HZ[b])))
        .unwrap_or(0)
}

/// `"60:+3,1k:-2"` applied on top of `bands`.
fn apply_eq(
    spec: &str,
    bands: &mut [f32; EQ_BANDS],
    warn: &mut Vec<String>,
) -> Result<(), CliError> {
    for part in spec.split(',').filter(|p| !p.trim().is_empty()) {
        let (f, g) = part
            .split_once(':')
            .ok_or_else(|| usage(tr!("cli-err-bad-eq-entry", "part" => format!("{part:?}"))))?;
        let db = parse_db(g)?;
        let clamped = db.clamp(-BAND_DB, BAND_DB);
        if clamped != db {
            warn.push(format!("EQ gain {db} dB clamped to {clamped} dB"));
        }
        bands[nearest_band(parse_hz(f)?)] = clamped;
    }
    Ok(())
}

/// A preset: the config's `[eq.presets.NAME]` (`bands = [10 numbers]`, `preamp = dB`) first,
/// then the built-in ones. Returns the bands and the preamp.
fn preset(name: &str, cfg: &Config) -> Result<([f32; EQ_BANDS], f32), CliError> {
    let user = cfg
        .eq_presets
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name));
    if let Some((key, t)) = user {
        let bad = |msg: String| usage(msg);
        let key = format!("{key:?}");
        let list = t
            .get("bands")
            .and_then(|v| v.as_array())
            .ok_or_else(|| bad(tr!("cli-err-preset-bands-missing", "key" => &key)))?;
        if list.len() != EQ_BANDS {
            return Err(bad(tr!("cli-err-preset-bands-count", "key" => &key)));
        }
        let mut bands = [0.0f32; EQ_BANDS];
        for (b, v) in bands.iter_mut().zip(list) {
            let n = v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
            *b = (n.ok_or_else(|| bad(tr!("cli-err-preset-bands-numbers", "key" => &key)))? as f32)
                .clamp(-BAND_DB, BAND_DB);
        }
        let pre = t
            .get("preamp")
            .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
            .unwrap_or(0.0) as f32;
        return Ok((bands, pre.clamp(PREAMP_DB.0, PREAMP_DB.1)));
    }
    eq_preset(name)
        .map(|p| (p.bands, p.preamp_db))
        .ok_or_else(|| {
            let keys: Vec<_> = lento_engine::EQ_PRESETS.iter().map(|p| p.key).collect();
            usage(tr!(
                "cli-err-unknown-eq-preset",
                "name" => format!("{name:?}"),
                "keys" => keys.join(", ")
            ))
        })
}

/// `1.5`, `2s`: seconds, 0 to 30.
fn parse_fade(s: &str, flag: &str) -> Result<f64, CliError> {
    let t = s.trim();
    let t = t.strip_suffix('s').unwrap_or(t);
    match t.parse::<f64>() {
        Ok(v) if v.is_finite() && (0.0..=MAX_FADE_SECS).contains(&v) => Ok(v),
        _ => Err(usage(tr!(
            "cli-err-bad-fade",
            "flag" => flag,
            "s" => format!("{s:?}"),
            "max" => MAX_FADE_SECS
        ))),
    }
}

/// The export effects the flags ask for (neutral without flags).
pub fn resolve(p: &Processing, cfg: &Config, warn: &mut Vec<String>) -> Result<Effects, CliError> {
    let mut e = Effects::default();
    if let Some(name) = &p.eq_preset {
        (e.eq_bands, e.eq_preamp_db) = preset(name, cfg)?;
    }
    if let Some(spec) = &p.eq {
        apply_eq(spec, &mut e.eq_bands, warn)?;
    }
    if let Some(db) = p.preamp {
        let c = db.clamp(PREAMP_DB.0, PREAMP_DB.1);
        if c != db {
            warn.push(format!("preamp {db} dB clamped to {c} dB"));
        }
        e.eq_preamp_db = c;
    }
    if let Some(c) = p.channel {
        e.channel_mode = c.into();
    }
    if let Some(b) = p.balance {
        e.balance = b as f32;
    }
    e.gain_db = p.gain;
    e.formant = !p.no_formant;
    if let Some(v) = &p.fade_in {
        e.fade_in_secs = parse_fade(v, "--fade-in")?;
    }
    if let Some(v) = &p.fade_out {
        e.fade_out_secs = parse_fade(v, "--fade-out")?;
    }
    if let Some(db) = p.normalize {
        if !(-60.0..=0.0).contains(&db) {
            return Err(usage(tr!("cli-err-normalize", "db" => db)));
        }
        e.normalize_dbfs = Some(db);
    }
    if let Some(db) = p.loudness {
        if !(-40.0..=-5.0).contains(&db) {
            return Err(usage(tr!("cli-err-loudness", "db" => db)));
        }
        e.loudness_lufs = Some(db);
        if e.normalize_dbfs.is_some() {
            warn.push("--loudness is ignored with --normalize".into());
        }
    }
    Ok(e)
}

/// Whether any flag asks for a fade or normalisation (export only).
pub fn export_only(p: &Processing) -> bool {
    p.fade_in.is_some() || p.fade_out.is_some() || p.normalize.is_some() || p.loudness.is_some()
}

/// Engine commands for the live effects (`play`); fades and normalisation are export-only.
pub fn commands(e: &Effects, loop_count: Option<u32>) -> Vec<Command> {
    let mut v = Vec::new();
    if e.eq_bands != [0.0; EQ_BANDS] || e.eq_preamp_db != 0.0 {
        v.push(Command::SetEqBands {
            bands: e.eq_bands,
            preamp_db: e.eq_preamp_db,
        });
    }
    if e.channel_mode != ChannelMode::Stereo {
        v.push(Command::SetChannelMode(e.channel_mode));
    }
    if e.balance != 0.0 {
        v.push(Command::SetBalance(e.balance));
    }
    if let Some(db) = e.gain_db {
        v.push(Command::SetVolume(db));
    }
    if let Some(n) = loop_count {
        v.push(Command::SetLoopCount(Some(n)));
    }
    v
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn test_cfg() -> Config {
        let paths = lento_config::Paths {
            config_file: "/nonexistent/lento/config.toml".into(),
            session_dir: "/nonexistent/lento/sessions".into(),
        };
        lento_config::load_with(&lento_config::Overrides::default(), Some(&paths), |_| None)
            .unwrap()
            .config
    }

    fn flags(f: impl FnOnce(&mut Processing)) -> Processing {
        let mut p = Processing::default();
        f(&mut p);
        p
    }

    fn eff(p: &Processing) -> Result<Effects, CliError> {
        resolve(p, &test_cfg(), &mut Vec::new())
    }

    #[test]
    fn spec_cli_004_eq_flag_picks_the_nearest_band() {
        let e = eff(&flags(|p| p.eq = Some("60:+3,1k:-2,20k:1.5".into()))).unwrap();
        assert_eq!(
            (e.eq_bands[1], e.eq_bands[5], e.eq_bands[9]),
            (3.0, -2.0, 1.5)
        );
        assert_eq!(e.eq_bands.iter().filter(|&&b| b != 0.0).count(), 3);
    }

    #[test]
    fn eq_gains_clamp_with_a_warning_and_bad_entries_are_usage_errors() {
        let mut w = Vec::new();
        let p = flags(|p| p.eq = Some("1k:+20".into()));
        let e = resolve(&p, &test_cfg(), &mut w).unwrap();
        assert_eq!(e.eq_bands[5], 12.0);
        assert_eq!(w.len(), 1);
        for bad in ["1k", "x:3", "1k:loud", "0:3"] {
            let p = flags(|p| p.eq = Some(bad.into()));
            assert!(matches!(eff(&p), Err(CliError::Usage(_))), "{bad}");
        }
    }

    #[test]
    fn built_in_preset_then_eq_edits_then_preamp() {
        let p = flags(|p| {
            p.eq_preset = Some("bass-boost".into());
            p.eq = Some("31.5:0".into());
            p.preamp = Some(-3.0);
        });
        let e = eff(&p).unwrap();
        assert_eq!(e.eq_bands[0], 0.0);
        assert_eq!(e.eq_bands[1], 6.0);
        assert_eq!(e.eq_preamp_db, -3.0);
        let bad = flags(|p| p.eq_preset = Some("nope".into()));
        assert!(matches!(eff(&bad), Err(CliError::Usage(_))));
    }

    #[test]
    fn user_presets_come_from_the_config_and_win_over_built_in_ones() {
        let mut cfg = test_cfg();
        let t: toml::Table =
            toml::from_str("bands = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10.5]\npreamp = -2").unwrap();
        cfg.eq_presets.insert("Mine".into(), t);
        let p = flags(|p| p.eq_preset = Some("mine".into()));
        let e = resolve(&p, &cfg, &mut Vec::new()).unwrap();
        assert_eq!(
            (e.eq_bands[0], e.eq_bands[9], e.eq_preamp_db),
            (1.0, 10.5, -2.0)
        );
        let short: toml::Table = toml::from_str("bands = [1, 2]").unwrap();
        cfg.eq_presets.insert("short".into(), short);
        let p = flags(|p| p.eq_preset = Some("short".into()));
        assert!(matches!(
            resolve(&p, &cfg, &mut Vec::new()),
            Err(CliError::Usage(_))
        ));
    }

    #[test]
    fn fades_and_normalize_are_range_checked() {
        let e = eff(&flags(|p| {
            p.fade_in = Some("1.5s".into());
            p.fade_out = Some("2".into());
            p.normalize = Some(-3.0);
        }))
        .unwrap();
        assert_eq!(
            (e.fade_in_secs, e.fade_out_secs, e.normalize_dbfs),
            (1.5, 2.0, Some(-3.0))
        );
        assert!(eff(&flags(|p| p.fade_in = Some("31".into()))).is_err());
        assert!(eff(&flags(|p| p.fade_out = Some("-1".into()))).is_err());
        assert!(eff(&flags(|p| p.normalize = Some(3.0))).is_err());
        assert!(eff(&flags(|p| p.loudness = Some(0.0))).is_err());
        let e = eff(&flags(|p| p.loudness = Some(-16.0))).unwrap();
        assert_eq!(e.loudness_lufs, Some(-16.0));
    }

    #[test]
    fn play_commands_cover_only_what_was_asked_for() {
        assert!(commands(&Effects::default(), None).is_empty());
        let e = eff(&flags(|p| {
            p.channel = Some(ChannelArg::Left);
            p.balance = Some(-20);
            p.gain = Some(3.0);
            p.preamp = Some(-1.0);
        }))
        .unwrap();
        assert_eq!(commands(&e, Some(3)).len(), 5);
    }
}
