// SPDX-License-Identifier: GPL-3.0-or-later
//! What to put back when a song is opened (SPEC-SESS-020): a pure view of a `Session` in
//! `slowdown-types`, clamped to the loaded song. The CLI and the GUI each turn it into
//! their own engine commands, so both restore the same state.

use slowdown_types::{LoopRegion, Pitch, Speed, TempoGrid, Time};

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
    /// One line per value that was out of range and clamped (SPEC-SESS-020 AC4).
    pub warnings: Vec<String>,
}

impl Session {
    /// The state to restore for a song of `duration` seconds. The loop is the temporary loop
    /// if one is stored, else the active named loop. Out-of-range values are clamped with a
    /// warning, never an error.
    pub fn restore(&self, duration: f64) -> Restore {
        let mut warnings = Vec::new();
        let mut note = |w: Option<slowdown_types::RangeWarning>| {
            if let Some(w) = w {
                warnings.push(w.to_string());
            }
        };
        let p = &self.playback;
        let speed = Speed::from_ratio(p.speed);
        note(speed.warning);
        let cents = p
            .pitch_semitones
            .saturating_mul(100)
            .saturating_add(p.cents);
        let pitch = Pitch::from_cents(cents);
        note(pitch.warning);
        let stored = self
            .temp_loop
            .as_ref()
            .filter(|l| l.b > l.a)
            .or_else(|| {
                let id = self.active_loop.as_deref()?;
                self.loops.iter().find(|l| l.id == id && l.b > l.a)
            })
            .map(|l| {
                let r = LoopRegion::new(
                    Time::from_secs(l.a),
                    Time::from_secs(l.b),
                    Time::from_secs(duration),
                );
                note(r.warning);
                RestoredLoop {
                    region: r.value,
                    enabled: l.enabled,
                    beat_timed: l.beat_timed,
                }
            });
        let (grid, snap) = match self.tempo_grid() {
            Some((g, snap)) => {
                note(g.warning);
                (Some(g.value), snap)
            }
            None => (None, false),
        };
        let pos = if self.position_s.is_finite() {
            self.position_s
        } else {
            0.0
        };
        let position_s = pos.clamp(0.0, duration.max(0.0));
        if (position_s - pos).abs() > 1e-9 {
            warnings.push(format!(
                "position {pos:.1} s is outside the song; using {position_s:.1} s"
            ));
        }
        Restore {
            speed: speed.value,
            pitch: pitch.value,
            loop_: stored,
            grid,
            snap,
            position_s,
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
        assert_eq!(r.position_s, 60.0);
        assert!(r.loop_.unwrap().region.b().secs() <= 60.0);
        assert!(r.warnings.len() >= 2, "{:?}", r.warnings);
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
