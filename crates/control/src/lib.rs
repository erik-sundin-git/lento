// SPDX-License-Identifier: GPL-3.0-or-later

//! Toolkit-free control layer shared by `lento-gui` and the terminal player (ADR 0006).
//!
//! Actions, the view state, the planner (`plan`: action -> engine commands), the loop-key
//! rules, the key help, the practice helpers and the waveform source. No UI toolkit here.

/// A message in the current locale (`tr!` with an id and optional `name => value` pairs;
/// see `i18n::set_current`; English when unset). Values are shown with `Display`.
macro_rules! tr {
    ($id:literal) => {
        $crate::i18n::now($id)
    };
    ($id:literal, $($k:literal => $v:expr),+ $(,)?) => {
        $crate::i18n::now_args($id, &[$(($k, ($v).to_string())),+])
    };
}

pub mod actions;
pub mod analysis;
pub mod drawer;
pub mod export;
pub mod export_track;
pub mod gui_keys;
pub mod i18n;
pub mod key;
pub mod loop_edit;
pub mod loopkeys;
pub mod menu;
pub mod mix;
pub mod mixer;
pub mod mouse;
pub mod playhead;
pub mod playlist;
pub mod practice;
pub mod session;
pub mod shell;
pub mod slots;
pub mod stage;
pub mod stems;
pub mod train;
pub mod trainer_ui;
pub mod tui_mix;
pub mod undo;
pub mod viewport;
pub mod wave;

pub use actions::{Action, Aux, HELP, HelpRow, Plan, Prompt, PromptKind, View, plan, snap_text};
pub use drawer::{LoopRow, MarkerRow};
pub use export::{
    Fmt as ExportFmt, Opts as ExportOpts, RATES as EXPORT_RATES, Scope as ExportScope,
};
pub use export_track::{track_session, track_view};
pub use gui_keys::{Binding, Bound, UiAction, gui_bindings, gui_help, gui_map, gui_ui};
pub use key::{Code, Key, Mods, mixer_map, prompt_key, tui_map, tui_map_in};
/// The value types the frontends show and type (`Speed`, `Pitch`, `Quality`).
pub use lento_types::{Pitch, Quality, Speed};
pub use loop_edit::Audition;
pub use loopkeys::Sel;
pub use mix::{MixAction, MixState, UserPreset};
pub use mixer::{Mixer, StemAction};
pub use playhead::PlayheadEstimator;
pub use playlist::Nav;
pub use practice::{Ctx, Grid};
pub use session::{Init, Opened, SessionCtx, Target, new_view, open_song, param_commands};
pub use shell::{NARROW_BELOW, Placement, Shell, Tab, placement};
pub use stage::Stage;
pub use trainer_ui::{AtTarget, Driver as TrainerDriver};
pub use undo::Undo;
pub use viewport::Viewport;
pub use wave::{WaveColumns, WaveSource};

/// `m:ss.t`.
pub fn fmt_time(secs: f64) -> String {
    let t = (secs.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", t / 600, t / 10 % 60, t % 10)
}

#[cfg(test)]
mod key_tests;
#[cfg(test)]
mod wave_tests;
