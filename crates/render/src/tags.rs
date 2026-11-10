// SPDX-License-Identifier: GPL-3.0-or-later
//! Tags copied from the source (SPEC-EXP-012).

use slowdown_decode::SongInfo;
use slowdown_types::{Pitch, Speed};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
}

impl Tags {
    /// Title, artist and album from the decoded file (the track number is not read yet).
    pub fn from_song(info: &SongInfo) -> Tags {
        Tags {
            title: info.title.clone(),
            artist: info.artist.clone(),
            album: info.album.clone(),
            track: None,
        }
    }

    /// Title with ` (75.0%, -2 st +15 c)` appended (typographic minus); unchanged when speed and
    /// pitch are neutral.
    pub fn with_suffix(&self, speed: Speed, pitch: Pitch) -> Tags {
        let mut parts = Vec::new();
        if speed != Speed::NORMAL {
            parts.push(format!("{:.1}%", speed.percent()));
        }
        if pitch != Pitch::ZERO {
            let mut p = Vec::new();
            if pitch.semitones() != 0 {
                p.push(format!("{:+} st", pitch.semitones()));
            }
            if pitch.cents() != 0 {
                p.push(format!("{:+} c", pitch.cents()));
            }
            parts.push(p.join(" ").replace('-', "\u{2212}"));
        }
        let mut t = self.clone();
        if let (Some(title), false) = (&self.title, parts.is_empty()) {
            t.title = Some(format!("{title} ({})", parts.join(", ")));
        }
        t
    }

    /// (key, value) pairs for the container writers, upper-case Vorbis names.
    pub(crate) fn pairs(&self) -> Vec<(&'static str, String)> {
        let mut v = Vec::new();
        if let Some(s) = &self.title {
            v.push(("TITLE", s.clone()));
        }
        if let Some(s) = &self.artist {
            v.push(("ARTIST", s.clone()));
        }
        if let Some(s) = &self.album {
            v.push(("ALBUM", s.clone()));
        }
        if let Some(n) = self.track {
            v.push(("TRACKNUMBER", n.to_string()));
        }
        v
    }
}
