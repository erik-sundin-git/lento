// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage mode drawing (M4-19, SPEC-GUI-003): big readouts on top, the detail waveform in the
//! middle and a transport row of 88 px targets below. State and sizes: `control::stage`.
//! Every button runs the same `Action` as in the normal deck; the waveform is the same widget,
//! so click-to-seek and `[` / `]` behave as usual.

use lento_control::stage::{LABEL, MIN_TARGET, NUMERAL, loop_name, pitch_text, speed_text};
use lento_control::{Action, View};
use lento_engine::{Engine, PlayState};

use crate::theme::Tokens;
use crate::transport::{SEEK_STEP, dispatch, fmt_clock};
use crate::waveform::WaveView;

/// One accent-coloured or dim text of `size` px in tabular (monospace) numerals.
fn numerals(ui: &mut egui::Ui, text: String, size: f32, color: egui::Color32) {
    ui.label(
        egui::RichText::new(text)
            .size(size)
            .monospace()
            .color(color),
    );
}

fn button(ui: &mut egui::Ui, text: &str, label: &str, on: bool, t: &Tokens) -> bool {
    let color = if on { t.on_accent } else { t.text };
    let mut b = egui::Button::new(egui::RichText::new(text).size(LABEL).color(color))
        .min_size(egui::Vec2::splat(MIN_TARGET));
    if on {
        b = b.fill(t.accent);
    }
    let r = ui.add(b);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.to_string()));
    r.clicked()
}

/// The stage layout, in place of the normal regions.
pub fn show(
    ui: &mut egui::Ui,
    view: &mut View,
    engine: &Engine,
    wave: &mut WaveView,
    status: &str,
    t: &Tokens,
) {
    egui::Panel::top("stage_readouts").show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            numerals(ui, speed_text(view.speed), NUMERAL, t.accent);
            numerals(ui, pitch_text(view.pitch), NUMERAL, t.accent);
            let time = format!("{} / {}", fmt_clock(view.pos), fmt_clock(view.duration));
            numerals(ui, time, NUMERAL * 0.75, t.text);
            if let Some(name) = loop_name(&view.session) {
                ui.label(egui::RichText::new(name).size(LABEL).color(t.text_dim));
            }
        });
        // Errors and warnings (device lost, open failed) stay visible on stage.
        if !status.is_empty() {
            ui.label(egui::RichText::new(status).color(t.text_dim));
        }
    });
    let playing = view.state == PlayState::Playing;
    let mut acts = Vec::new();
    egui::Panel::bottom("stage_transport")
        .exact_size(MIN_TARGET + 16.0)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                if button(ui, "|<", &tr!("transport-go-to-start"), false, t) {
                    acts.push(Action::GoStart);
                }
                if button(ui, "<<", &tr!("transport-back-2s"), false, t) {
                    acts.push(Action::Seek(-SEEK_STEP));
                }
                let (text, label) = if playing {
                    ("||", tr!("transport-pause"))
                } else {
                    (">", tr!("transport-play"))
                };
                if button(ui, text, &label, playing, t) {
                    acts.push(Action::TogglePlay);
                }
                if button(ui, ">>", &tr!("transport-forward-2s"), false, t) {
                    acts.push(Action::Seek(SEEK_STEP));
                }
                if button(ui, ">|", &tr!("transport-go-to-end"), false, t) {
                    acts.push(Action::GoEnd);
                }
                if button(ui, "Loop", &tr!("transport-loop"), view.looping, t) {
                    acts.push(Action::ToggleLoop);
                }
            });
        });
    for a in acts {
        dispatch(view, engine, a);
    }
    egui::CentralPanel::default().show(ui, |ui| {
        let rect = ui.available_rect_before_wrap();
        wave.show_detail(ui, rect, t);
    });
}
