// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-song session model, storage and migrations.
//!
//! All times are seconds of the original song. Unknown fields survive a load/save round trip.

mod autosave;
mod identity;
mod migrate;
mod model;
mod ops;
mod playlist;
mod portable;
mod restore;
mod stems;
mod store;

pub use autosave::{Autosave, MAX_WAIT_S, QUIET_S};
pub use identity::{Lookup, RECENT_MAX, Recent, fast_id};
pub use model::*;
pub use ops::{Recalled, format_color, parse_color};
pub use playlist::{Playlist, Track};
pub use portable::LOOPS_FORMAT;
pub use restore::{Restore, RestoredLoop};
pub use stems::{
    GAIN_MAX_DB, GAIN_MIN_DB, RestoredStem, StemMix, StemPreset, StemSetting, apply_preset,
    builtin_presets, delete_preset, save_preset,
};
pub use store::{Opened, SessionError, Status, Store, adopt_legacy_dir, session_dir_from_env};

/// Value of `"format"` in every session file.
pub const FORMAT: &str = "lento-session";
/// The format id written before the rename to Lento (M4-R); still read.
pub const LEGACY_FORMAT: &str = "slowdown-session";
/// Schema version written by this build.
pub const CURRENT_VERSION: u32 = 1;
