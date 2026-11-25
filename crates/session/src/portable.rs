// SPDX-License-Identifier: GPL-3.0-or-later
//! Reset song (SPEC-SESS-024) and loop-pack export/import (SPEC-LOOP-020 AC7). Pure, no file I/O.

use crate::{ChannelMode, Eq, Loop, Marker, Session};
use serde::de::Error as _;
use serde::{Deserialize, Serialize};

/// Value of `"format"` in a loop-pack file.
pub const LOOPS_FORMAT: &str = "lento-loops";

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Pack {
    format: String,
    version: u32,
    loops: Vec<Loop>,
    markers: Vec<Marker>,
}

fn fresh_id<'a>(prefix: &str, ids: impl Iterator<Item = &'a str>) -> String {
    let n = ids
        .filter_map(|x| x.strip_prefix(prefix)?.parse::<usize>().ok())
        .max()
        .unwrap_or(0);
    format!("{prefix}{}", n + 1)
}

impl Session {
    /// Resets speed, pitch, volume, balance, channel mode and EQ to defaults; loops, markers and
    /// the rest stay (SPEC-SESS-024).
    pub fn reset_song(&mut self) {
        let p = &mut self.playback;
        p.speed = 1.0;
        (p.pitch_semitones, p.cents) = (0, 0);
        p.volume = 1.0;
        p.balance = 0.0;
        p.channel_mode = ChannelMode::Stereo;
        self.eq = Eq::default();
    }

    /// The song's named loops and markers as pretty JSON, for sharing.
    pub fn export_loops_json(&self) -> String {
        let pack = Pack {
            format: LOOPS_FORMAT.into(),
            version: 1,
            loops: self.loops.clone(),
            markers: self.markers.clone(),
        };
        serde_json::to_string_pretty(&pack).expect("loop pack serialises")
    }

    /// Adds the loops and markers of a pack to this session and returns `(loops, markers)` added.
    /// Imported items get fresh ids and no slot (so nothing existing is replaced); markers are
    /// re-sorted. A file with the wrong `format` is an error and changes nothing.
    pub fn import_loops_json(&mut self, json: &str) -> Result<(usize, usize), serde_json::Error> {
        let pack: Pack = serde_json::from_str(json)?;
        // "slowdown-loops": packs written before the rename to Lento (M4-R).
        if pack.format != LOOPS_FORMAT && pack.format != "slowdown-loops" {
            return Err(serde_json::Error::custom("not a loop pack"));
        }
        // Loops with a non-finite or empty A/B are dropped, not imported.
        let loops: Vec<_> = (pack.loops.into_iter())
            .filter(|l| l.a.is_finite() && l.b.is_finite() && l.a >= 0.0 && l.a < l.b)
            .collect();
        let markers: Vec<_> = (pack.markers.into_iter())
            .filter(|m| m.t.is_finite() && m.t >= 0.0)
            .collect();
        let (nl, nm) = (loops.len(), markers.len());
        for mut l in loops {
            l.id = fresh_id("loop", self.loops.iter().map(|x| x.id.as_str()));
            (l.slot, l.enabled) = (None, false);
            self.loops.push(l);
        }
        for mut m in markers {
            m.id = fresh_id("m", self.markers.iter().map(|x| x.id.as_str()));
            self.markers.push(m);
        }
        self.normalize();
        Ok((nl, nm))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // Tests panic on purpose.
mod tests {
    use super::*;

    #[test]
    fn reset_keeps_loops_and_markers() {
        let mut s = Session::default();
        s.save_loop(1.0, 2.0, 100.0, None, None, false);
        s.add_marker(5.0, 100.0, None);
        s.playback.speed = 0.5;
        s.playback.pitch_semitones = 3;
        s.playback.balance = -40.0;
        s.playback.channel_mode = ChannelMode::Mono;
        s.playback.volume = 0.3;
        s.playback.rewind_on_stop_s = 4.0;
        s.eq.preamp_db = 3.0;
        s.reset_song();
        assert_eq!(s.playback.speed, 1.0);
        assert_eq!(s.playback.balance, 0.0);
        assert_eq!(s.playback.channel_mode, ChannelMode::Stereo);
        assert_eq!(s.eq, Eq::default());
        assert_eq!((s.loops.len(), s.markers.len()), (1, 1));
        assert_eq!(s.playback.rewind_on_stop_s, 4.0);
    }

    #[test]
    fn loop_pack_round_trip_and_import_is_additive() {
        let mut a = Session::default();
        a.save_loop(1.0, 2.0, 100.0, Some("solo"), Some(0.7), true);
        a.loops[0].pitch_semitones = Some(-2);
        a.loops[0].personal_best = Some(0.9);
        a.add_marker(5.0, 100.0, Some("verse"));
        let json = a.export_loops_json();
        let mut b = Session::default();
        b.save_loop(9.0, 10.0, 100.0, None, None, false);
        assert_eq!(b.import_loops_json(&json).unwrap(), (1, 1));
        assert_eq!(b.loops.len(), 2);
        assert_eq!(b.loops[1].id, "loop2");
        assert_eq!(b.loops[1].slot, None);
        assert_eq!(b.loops[1].name, "solo");
        assert_eq!(b.loops[1].pitch_semitones, Some(-2));
        assert_eq!(b.markers[0].label, "verse");
        assert!(b.import_loops_json("{\"format\":\"x\"}").is_err());
        assert!(b.import_loops_json("garbage").is_err());
        assert_eq!(b.loops.len(), 2);
    }
}
