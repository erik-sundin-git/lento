// SPDX-License-Identifier: GPL-3.0-or-later
//! The Export tab's options turned into render settings, an output name and a title preview
//! (M4-18; SPEC-GUI-014 Export, SPEC-EXP-031). `lento_control::ExportOpts` is plain state;
//! this is the render side, kept out of `control` (ADR 0006).

use std::path::{Path, PathBuf};

use lento_control::train::Gap;
use lento_control::{ExportFmt, ExportOpts, ExportScope, Pitch, Speed, View};
use lento_engine::GapLen;
use lento_render::{Effects, Format, LoopExport, NameFields, Settings, Tags, expand_name};
use lento_types::LoopRegion;

/// The render side of `ExportOpts`.
pub trait OptsExt {
    fn format(&self) -> Format;
    /// Render settings from these options and the view (speed, pitch, EQ, channel mode and
    /// balance as set in the window; volume only with `apply_volume`, SPEC-EXP-004).
    fn settings(&self, v: &View) -> Result<Settings, String>;
    /// The output file name for `song` (the template expanded, SPEC-EXP-031 AC1).
    fn file_name(&self, s: &Settings, song: &Path) -> Result<String, String>;
    /// The full output path.
    fn target(&self, s: &Settings, song: &Path) -> Result<PathBuf, String>;
}

impl OptsExt for ExportOpts {
    fn format(&self) -> Format {
        use lento_render::Mp3Mode;
        match self.fmt {
            ExportFmt::Wav16 => Format::Wav16,
            ExportFmt::Wav24 => Format::Wav24,
            ExportFmt::Wav32f => Format::Wav32f,
            ExportFmt::Flac16 => Format::Flac16,
            ExportFmt::Flac24 => Format::Flac24,
            ExportFmt::Ogg => Format::Ogg {
                quality: self.ogg_quality.min(10),
            },
            ExportFmt::Opus => Format::Opus {
                kbps: self.opus_kbps.clamp(32, 256),
            },
            ExportFmt::Mp3 => Format::Mp3(Mp3Mode::Vbr(self.mp3_vbr.min(9))),
        }
    }

    /// Render settings from these options and the view (speed, pitch, EQ, channel mode and
    /// balance as set in the window; volume only with `apply_volume`, SPEC-EXP-004).
    fn settings(&self, v: &View) -> Result<Settings, String> {
        let eq = v.eq();
        let mut s = Settings {
            speed: v.speed,
            pitch: v.pitch,
            bypass: v.session.playback.bypass,
            limiter: v.aux.mix.limiter,
            effects: Effects {
                eq_bands: eq.bands,
                eq_preamp_db: eq.preamp_db,
                eq_bypass: eq.bypass,
                channel_mode: v.channel_mode(),
                balance: v.balance(),
                mono: v.aux.mix.mono,
                formant: v.session.playback.formant,
                gain_db: self.apply_volume.then(|| v.volume_db().max(-120.0)),
                fade_in_secs: self.fade_in.clamp(0.0, lento_render::MAX_FADE_SECS),
                fade_out_secs: self.fade_out.clamp(0.0, lento_render::MAX_FADE_SECS),
                normalize_dbfs: self.normalize.then_some(self.normalize_dbfs.min(0.0)),
                ..Effects::default()
            },
            out_rate: self.rate,
            ..Settings::default()
        };
        match self.scope {
            ExportScope::Song => {}
            ExportScope::Range | ExportScope::Loop => {
                let r = v.region.ok_or_else(|| tr!("export-need-loop"))?;
                if self.scope == ExportScope::Range {
                    s.range = Some((r.a(), Some(r.b())));
                } else {
                    s.loop_export = Some(loop_export(self, v, r));
                }
            }
        }
        Ok(s)
    }

    /// The output file name for `song` (the template expanded, SPEC-EXP-031 AC1).
    fn file_name(&self, s: &Settings, song: &Path) -> Result<String, String> {
        let f = NameFields::for_settings(&stem(song), self.format().extension(), s, 1);
        expand_name(&self.template, &f).map_err(|e| crate::errtext::render_error(&e))
    }

    /// The full output path.
    fn target(&self, s: &Settings, song: &Path) -> Result<PathBuf, String> {
        let name = self.file_name(s, song)?;
        let dir = self
            .dir
            .clone()
            .or_else(|| song.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        Ok(dir.join(name))
    }
}

/// One `Settings` per track for the playlist batch (SPEC-EXP-030 AC4): each track's own
/// session supplies speed, pitch, EQ, channel mode and volume; the panel's options (fades,
/// normalise, rate, apply volume) apply to all. The open song uses `live`, the window's own
/// settings (they may hold changes not saved yet). Without a store every track uses the window's values.
pub fn track_settings(
    o: &ExportOpts,
    live: &Settings,
    tracks: &[PathBuf],
    store: Option<&lento_session::Store>,
    open: Option<&Path>,
) -> Vec<Settings> {
    let o = ExportOpts {
        scope: ExportScope::Song,
        ..o.clone()
    };
    tracks
        .iter()
        .map(|t| {
            let s = match store {
                Some(st) if open != Some(t.as_path()) => {
                    let own = lento_control::track_view(lento_control::track_session(st, t));
                    o.settings(&own)
                }
                _ => Ok(*live),
            };
            s.unwrap_or(*live)
        })
        .collect()
}

fn loop_export(o: &ExportOpts, v: &View, r: LoopRegion) -> LoopExport {
    let pr = &v.aux.pr;
    let mut x = LoopExport::new(r, o.passes.clamp(1, lento_render::MAX_PASSES));
    // The grid's beat wins; beats per loop is the fallback (SPEC-LOOP-012 AC2).
    x.beat_secs = v.aux.grid.map(|g| g.beat_len()).or_else(|| {
        let n = pr.beats_per_loop.filter(|&n| n > 0)?;
        Some(r.len_secs() / f64::from(n))
    });
    x.pre_roll = pr.pre_roll;
    x.count_in = pr.count_in.min(8);
    x.pre_roll_every_pass = pr.every_pass;
    x.count_in_every_pass = pr.every_pass;
    x.gap = match pr.gap {
        Gap::Secs(s) if s > 0.0 => Some(GapLen::Seconds(s)),
        Gap::Beats(b) if b > 0.0 => Some(GapLen::Beats(b)),
        _ => None,
    };
    x
}

fn stem(song: &Path) -> String {
    song.file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// The title the file will carry: `Title (75.0%, -2 st +15 c)` unless neutral (EXP-031).
pub fn title_preview(title: &str, speed: Speed, pitch: Pitch) -> String {
    let tags = Tags {
        title: Some(title.into()),
        artist: None,
        album: None,
        track: None,
    };
    tags.with_suffix(speed, pitch).title.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use lento_control::new_view;
    use lento_session::Session;
    use lento_types::Time;

    fn view() -> View {
        new_view(
            Session::default(),
            Speed::from_percent(75.0).value,
            Pitch::default(),
        )
    }

    #[test]
    fn settings_follow_the_view_and_the_scope() {
        let mut v = view();
        let mut o = ExportOpts::default();
        let s = o.settings(&v).unwrap();
        assert!((s.speed.percent() - 75.0).abs() < 1e-9 && s.range.is_none());
        o.scope = ExportScope::Loop;
        assert!(o.settings(&v).is_err(), "a loop export needs a loop");
        let r = LoopRegion::new(
            Time::from_secs(1.0),
            Time::from_secs(3.0),
            Time::from_secs(10.0),
        );
        v.region = Some(r.value);
        o.passes = 3;
        o.fade_out = 2.0;
        o.normalize = true;
        let s = o.settings(&v).unwrap();
        assert_eq!(s.loop_export.unwrap().passes, 3);
        assert_eq!(
            (s.effects.fade_out_secs, s.effects.normalize_dbfs),
            (2.0, Some(-1.0))
        );
        o.scope = ExportScope::Range;
        assert!(o.settings(&v).unwrap().range.is_some());
    }

    #[test]
    fn volume_and_rate_only_when_asked() {
        let mut v = view();
        v.session.playback.volume = 0.5;
        let mut o = ExportOpts::default();
        let s = o.settings(&v).unwrap();
        assert_eq!((s.effects.gain_db, s.out_rate), (None, None));
        o.apply_volume = true;
        o.rate = Some(48_000);
        let s = o.settings(&v).unwrap();
        assert!((s.effects.gain_db.unwrap() + 6.02).abs() < 0.01);
        assert_eq!(s.out_rate, Some(48_000));
    }

    #[test]
    fn each_track_gets_its_own_session_and_the_open_one_the_window() {
        let d = tempfile::tempdir().unwrap();
        let store = lento_session::Store::new(d.path().join("s"));
        let mk = |n: &str| {
            let p = d.path().join(n);
            std::fs::write(&p, n.repeat(100)).unwrap();
            p
        };
        let (a, b, c) = (mk("a.wav"), mk("b.wav"), mk("c.wav"));
        let mut s = Session::default();
        s.playback.speed = 0.5;
        s.playback.pitch_semitones = -2;
        s.playback.channel_mode = lento_session::ChannelMode::Left;
        let Ok(lento_session::Lookup::Fresh { key }) = store.lookup(&b) else {
            panic!("fresh")
        };
        store.save_for(&b, &key, &s).unwrap();
        let v = view();
        let tracks = [a.clone(), b.clone(), c];
        let o = ExportOpts::default();
        let got = track_settings(
            &o,
            &o.settings(&v).unwrap(),
            &tracks,
            Some(&store),
            Some(&a),
        );
        assert!((got[0].speed.percent() - 75.0).abs() < 1e-9, "open: window");
        assert!((got[1].speed.percent() - 50.0).abs() < 1e-9);
        assert_eq!(got[1].pitch.semitones(), -2);
        assert_eq!(got[1].effects.channel_mode, lento_engine::ChannelMode::Left);
        assert!((got[2].speed.percent() - 100.0).abs() < 1e-9, "no session");
        let none = track_settings(&o, &o.settings(&v).unwrap(), &tracks, None, None);
        assert!(none.iter().all(|s| (s.speed.percent() - 75.0).abs() < 1e-9));
    }

    #[test]
    fn names_come_from_the_template_and_the_title_shows_the_suffix() {
        let v = view();
        let o = ExportOpts {
            fmt: ExportFmt::Flac16,
            ..ExportOpts::default()
        };
        let s = o.settings(&v).unwrap();
        let t = o.target(&s, Path::new("/m/song.mp3")).unwrap();
        assert_eq!(t, Path::new("/m/song-75.flac"));
        let o = ExportOpts {
            dir: Some("/out".into()),
            template: "{stem}_{n}.{ext}".into(),
            ..o
        };
        let t = o.target(&s, Path::new("/m/song.mp3")).unwrap();
        assert_eq!(t, Path::new("/out/song_1.flac"));
        let bad = ExportOpts {
            template: "{bogus}".into(),
            ..o
        };
        assert!(bad.file_name(&s, Path::new("a.wav")).is_err());
        let p = Pitch::from_cents(-185).value;
        let t = title_preview("Riff", Speed::from_percent(75.0).value, p);
        assert!(t.starts_with("Riff (75.0%") && t.contains("st"), "{t}");
        assert_eq!(
            title_preview("Riff", Speed::NORMAL, Pitch::default()),
            "Riff"
        );
    }
}
