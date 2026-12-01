// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-track sessions for a playlist batch export (M4-26; SPEC-EXP-030 AC4): each track is
//! exported with its own stored speed, pitch, EQ, channel mode and volume, as `lento batch`
//! does with each file's session. Read-only file I/O: call off the UI thread.

use std::path::Path;

use lento_session::{Session, Store};
use lento_types::{Pitch, Speed};

use crate::session::{Opened, open_song};
use crate::{View, new_view};

/// The stored session of `song`, or the default one when it has none (or the store cannot be
/// read, or the song moved and only a relink candidate exists: the older session is not used).
pub fn track_session(store: &Store, song: &Path) -> Session {
    match open_song(store, song) {
        Ok(Opened::Ready(c)) => c.session,
        Ok(Opened::Relink { no, .. }) => no.session,
        Err(_) => Session::default(),
    }
}

/// A view that holds `session`'s speed and pitch, so the export settings builder reads it as
/// it reads the window's view.
pub fn track_view(session: Session) -> View {
    let p = &session.playback;
    let speed = Speed::from_ratio(p.speed).value;
    let cents = p
        .pitch_semitones
        .saturating_mul(100)
        .saturating_add(p.cents);
    let pitch = Pitch::from_cents(cents).value;
    new_view(session, speed, pitch)
}
