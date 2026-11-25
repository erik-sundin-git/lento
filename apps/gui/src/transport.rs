// SPDX-License-Identifier: GPL-3.0-or-later
//! Transport deck, time readout and status line (SPEC-GUI-001 regions 4 and 6).
//!
//! Every command goes through `control::plan` and `View` (optimistic): `dispatch` notes each
//! command with `note_sent`, so the next frame already shows the change.

use lento_control::Quality;
use lento_control::{Action, View, plan};
use lento_engine::{Command, Engine, PlayState};

use crate::theme::{MIN_CONTROL, Tokens};

/// Seek step of the back and forward buttons (SPEC-GUI-020: 2 s).
pub const SEEK_STEP: f64 = 2.0;

/// Runs one action through the planner and sends its commands.
pub fn dispatch(view: &mut View, engine: &Engine, action: Action) {
    let p = plan(view, action);
    send_all(view, engine, p.commands);
}

/// Sends commands, noting each one in the view (`View::note_sent`).
/// A button or value control is the user's change, as a key is (the A/B buttons set the loop).
pub fn send_all(view: &mut View, engine: &Engine, commands: Vec<Command>) {
    if !commands.is_empty() {
        (view.aux.dirty, view.aux.keyed) = (true, true);
    }
    for c in commands {
        view.note_sent(&c);
        engine.send(c);
    }
}

/// `m:ss.fff`.
pub fn fmt_clock(secs: f64) -> String {
    let ms = (secs.max(0.0) * 1000.0).round() as u64;
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// The large readout: `m:ss.fff / duration`.
pub fn time_text(pos: f64, duration: f64) -> String {
    format!("{} / {}", fmt_clock(pos), fmt_clock(duration))
}

/// What the status line knows about the audio output.
#[derive(Debug, Clone, Default)]
pub struct StatusInfo {
    pub device: String,
    pub rate: Option<u32>,
    /// Output latency in ms; the engine does not report it yet.
    pub latency_ms: Option<f64>,
}

/// One quiet line: device, rate, output latency, quality and CPU (`--` as in the terminal).
pub fn status_text(info: &StatusInfo, quality: Quality) -> String {
    let rate = info.rate.map_or("-- Hz".to_string(), |r| format!("{r} Hz"));
    let lat = info
        .latency_ms
        .map_or("--".to_string(), |l| format!("{l:.0} ms"));
    format!(
        "{} | {rate} | latency {lat} | quality {} | CPU --",
        info.device,
        quality.name()
    )
}

fn deck_button(ui: &mut egui::Ui, text: &str, label: &str, on: bool, t: &Tokens) -> egui::Response {
    let color = if on { t.on_accent } else { t.text };
    let mut b = egui::Button::new(egui::RichText::new(text).color(color))
        .min_size(egui::Vec2::splat(MIN_CONTROL));
    if on {
        b = b.fill(t.accent);
    }
    let r = ui.add(b);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.to_string()));
    r
}

/// The transport deck: start, back, play/pause, forward, end, set A, set B, loop, count-in,
/// readout.
pub fn show_deck(ui: &mut egui::Ui, view: &mut View, engine: &Engine, t: &Tokens) {
    let playing = view.state == PlayState::Playing;
    let counting = view.aux.pr.count_in > 0 || view.aux.pr.pre_roll > 0.0;
    let mut acts = Vec::new();
    ui.horizontal_centered(|ui| {
        if deck_button(ui, "|<", "Go to start", false, t).clicked() {
            acts.push(Action::GoStart);
        }
        if deck_button(ui, "<<", "Back 2 s", false, t).clicked() {
            acts.push(Action::Seek(-SEEK_STEP));
        }
        let (text, label) = if playing {
            ("||", "Pause")
        } else {
            (">", "Play")
        };
        if deck_button(ui, text, label, playing, t).clicked() {
            acts.push(Action::TogglePlay);
        }
        if deck_button(ui, ">>", "Forward 2 s", false, t).clicked() {
            acts.push(Action::Seek(SEEK_STEP));
        }
        if deck_button(ui, ">|", "Go to end", false, t).clicked() {
            acts.push(Action::GoEnd);
        }
        ui.add_space(8.0);
        // SPEC-GUI-010 AC7: the same actions as `[` and `]`.
        if deck_button(ui, "A", "Set A", false, t).clicked() {
            acts.push(Action::SetA);
        }
        if deck_button(ui, "B", "Set B", false, t).clicked() {
            acts.push(Action::SetB);
        }
        if deck_button(ui, "Loop", "Loop", view.looping, t).clicked() {
            acts.push(Action::ToggleLoop);
        }
        if deck_button(ui, "Count", "Count-in", counting, t).clicked() {
            acts.push(Action::ToggleCount);
        }
        ui.add_space(16.0);
        // Narrow windows (800 px) get a smaller readout so it is not clipped.
        let size = if ui.available_width() < 330.0 {
            20.0
        } else {
            28.0
        };
        ui.label(
            egui::RichText::new(time_text(view.pos, view.duration))
                .size(size)
                .monospace(),
        );
    });
    for a in acts {
        dispatch(view, engine, a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_format() {
        assert_eq!(fmt_clock(0.0), "0:00.000");
        assert_eq!(fmt_clock(83.4567), "1:23.457");
        assert_eq!(fmt_clock(-1.0), "0:00.000");
        assert_eq!(time_text(61.5, 245.0), "1:01.500 / 4:05.000");
    }

    #[test]
    fn status_line_has_all_parts() {
        let i = StatusInfo {
            device: "default output".into(),
            rate: Some(44100),
            latency_ms: None,
        };
        let s = status_text(&i, Quality::Best);
        assert_eq!(
            s,
            "default output | 44100 Hz | latency -- | quality best | CPU --"
        );
    }
}
