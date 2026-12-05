// SPDX-License-Identifier: GPL-3.0-or-later
//! What to put back when a song is opened (SPEC-SESS-020): a pure view of a `Session` in
//! `lento-types`, clamped to the loaded song. The CLI and the GUI each turn it into
//! their own engine commands, so both restore the same state.

use lento_types::{LoopRegion, Pitch, Speed, TempoGrid, Time};

use crate::model::Session;

/// The loop to restore.
#[derive(Debug, Clone, PartialEq)]
pub struct RestoredLoop {
    pub region: LoopRegion,
    /// Looping was on when saved.
    pub enabled: bool,
    pub beat_timed: bool,
}

/// A session, validated against the loaded song's duration.
#[derive(Debug, Clone, PartialEq)]
pub struct Restore {
    pub speed: Speed,
    pub pitch: Pitch,
    pub loop_: Option<RestoredLoop>,
    pub grid: Option<TempoGrid>,
    /// Snap to the grid was on.
    pub snap: bool,
    /// Where the playhead goes, seconds of the song.
    pub position_s: f64,
    /// Stored stem mix, gains clamped to [-60, +6] dB. Names are as stored: a stem (or solo
    /// flag) not in the current model is kept but must be ignored by the engine.
    pub stems: Vec<crate::RestoredStem>,
    /// One line per value that was out of range and clamped (SPEC-SESS-020 AC4).
    pub warnings: Vec<String>,
}

fn note(warnings: &mut Vec<String>, w: Option<lento_types::RangeWarning>) {
    if let Some(w) = w {
        warnings.push(w.to_string());
    }
}

/// A stored position this close to the end (or beyond) restores as 0.
const END_WINDOW_S: f64 = 0.5;

impl Session {
    /// The state to restore for a song of `duration` seconds. The loop is the temporary loop
    /// if one is stored, else the active named loop. Out-of-range values are clamped with a
    /// warning, never an error.
    pub fn restore(&self, duration: f64) -> Restore {
        let mut warnings = Vec::new();
        let p = &self.playback;
        let speed = Speed::from_ratio(p.speed);
        note(&mut warnings, speed.warning);
        let cents = p
            .pitch_semitones
            .saturating_mul(100)
            .saturating_add(p.cents);
        let pitch = Pitch::from_cents(cents);
        note(&mut warnings, pitch.warning);
        // An unknown duration (not loaded yet) clamps nothing; non-finite values never pass.
        let known = duration.is_finite() && duration > 0.0;
        let dur = if known { duration } else { f64::MAX };
        let stored = self
            .temp_loop
            .as_ref()
            .filter(|l| l.b > l.a)
            .or_else(|| {
                let id = self.active_loop.as_deref()?;
                self.loops.iter().find(|l| l.id == id && l.b > l.a)
            })
            .and_then(|l| {
                if !(l.a.is_finite() && l.b.is_finite()) {
                    warnings.push("the stored loop is not valid; ignored".into());
                    return None;
                }
                let r = LoopRegion::new(
                    Time::from_secs(l.a),
                    Time::from_secs(l.b),
                    Time::from_secs(dur),
                );
                note(&mut warnings, r.warning);
                Some(RestoredLoop {
                    region: r.value,
                    enabled: l.enabled,
                    beat_timed: l.beat_timed,
                })
            });
        let (grid, snap) = match (self.tempo_grid(), self.tempo.as_ref()) {
            (Some((g, snap)), Some(t)) => {
                note(&mut warnings, g.warning);
                let d = t.downbeat_s;
                if d.is_finite() {
                    let mut g = g.value;
                    let used = d.clamp(0.0, dur);
                    if used != d {
                        warnings.push(format!(
                            "grid downbeat {d:.1} s is outside the song; using {used:.1} s"
                        ));
                        g.downbeat = Time::from_secs(used);
                    }
                    (Some(g), snap)
                } else {
                    warnings.push("the stored tempo grid is not valid; ignored".into());
                    (None, false)
                }
            }
            _ => (None, false),
        };
        let pos = if self.position_s.is_finite() {
            self.position_s.max(0.0)
        } else {
            0.0
        };
        // A song left at its very end starts over.
        let position_s = if known && pos > duration - END_WINDOW_S {
            if pos > duration {
                warnings.push(format!(
                    "position {pos:.1} s is outside the song; starting over"
                ));
            }
            0.0
        } else {
            pos
        };
        let stems = self.stems.restored(&mut warnings);
        Restore {
            speed: speed.value,
            pitch: pitch.value,
            loop_: stored,
            grid,
            snap,
            position_s,
            stems,
            warnings,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    fn spec_sess_020_ac1_restores_stored_state() {
        let mut s = Session::default();
        s.playback.speed = 0.7;
        s.playback.pitch_semitones = -2;
        s.playback.cents = -30;
        s.position_s = 12.5;
        s.temp_loop = Some(crate::Loop {
            a: 10.0,
            b: 20.0,
            enabled: true,
            ..Default::default()
        });
        s.set_tempo_grid(&TempoGrid::new(120.0, Time::from_secs(0.5), 3).value, true);
        let r = s.restore(100.0);
        assert!((r.speed.ratio() - 0.7).abs() < 1e-9);
        assert_eq!((r.pitch.semitones(), r.pitch.cents()), (-2, -30));
        let l = r.loop_.unwrap();
        assert_eq!(
            (l.region.a().secs(), l.region.b().secs(), l.enabled),
            (10.0, 20.0, true)
        );
        assert_eq!(r.grid.unwrap().beats_per_bar(), 3);
        assert!(r.snap);
        assert_eq!(r.position_s, 12.5);
        assert!(r.warnings.is_empty());
    }

    #[test]
    fn spec_sess_020_ac2_defaults_without_a_session() {
        let r = Session::default().restore(100.0);
        assert_eq!(
            (r.speed.ratio(), r.pitch.semitones(), r.pitch.cents()),
            (1.0, 0, 0)
        );
        assert!(r.loop_.is_none() && r.grid.is_none());
        assert_eq!(r.position_s, 0.0);
    }

    #[test]
    fn spec_sess_020_ac4_out_of_range_is_clamped_with_warnings() {
        let mut s = Session::default();
        s.position_s = 500.0;
        s.temp_loop = Some(crate::Loop {
            a: 40.0,
            b: 90.0,
            enabled: true,
            ..Default::default()
        });
        let r = s.restore(60.0);
        assert_eq!(r.position_s, 0.0);
        assert!(r.loop_.unwrap().region.b().secs() <= 60.0);
        assert!(r.warnings.len() >= 2, "{:?}", r.warnings);
    }

    #[test]
    fn unknown_duration_keeps_the_stored_loop_and_position() {
        let mut s = Session::default();
        s.position_s = 40.0;
        s.temp_loop = Some(crate::Loop {
            a: 10.0,
            b: 20.0,
            enabled: true,
            ..Default::default()
        });
        for d in [0.0, f64::NAN] {
            let r = s.restore(d);
            let l = r.loop_.unwrap();
            assert_eq!((l.region.a().secs(), l.region.b().secs()), (10.0, 20.0));
            assert_eq!(r.position_s, 40.0);
            assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        }
    }

    #[test]
    fn a_bad_downbeat_is_clamped_or_the_grid_dropped() {
        let mut s = Session::default();
        s.set_tempo_grid(&TempoGrid::new(120.0, Time::from_secs(0.0), 4).value, true);
        s.tempo.as_mut().unwrap().downbeat_s = 900.0;
        let r = s.restore(60.0);
        assert_eq!(r.grid.unwrap().downbeat.secs(), 60.0);
        assert!(r.warnings.iter().any(|w| w.contains("downbeat")));
        s.tempo.as_mut().unwrap().downbeat_s = f64::NAN;
        let r = s.restore(60.0);
        assert!(r.grid.is_none() && !r.snap && !r.warnings.is_empty());
        s.tempo.as_mut().unwrap().downbeat_s = f64::INFINITY;
        assert!(s.restore(0.0).grid.is_none());
    }

    #[test]
    fn a_position_at_the_end_starts_over_and_nan_loops_are_ignored() {
        let mut s = Session::default();
        s.position_s = 59.8;
        assert_eq!(s.restore(60.0).position_s, 0.0);
        s.position_s = 59.0;
        assert_eq!(s.restore(60.0).position_s, 59.0);
        s.temp_loop = Some(crate::Loop {
            a: 1.0,
            b: f64::INFINITY,
            ..Default::default()
        });
        let r = s.restore(0.0);
        assert!(r.loop_.is_none() && !r.warnings.is_empty());
    }

    #[test]
    fn an_active_named_loop_is_restored_when_there_is_no_temp_loop() {
        let mut s = Session::default();
        let id = s.save_loop(5.0, 8.0, 60.0, Some("solo"), None, false);
        s.recall_loop(&id, 60.0);
        let l = s.restore(60.0).loop_.unwrap();
        assert_eq!((l.region.a().secs(), l.region.b().secs()), (5.0, 8.0));
    }
}
