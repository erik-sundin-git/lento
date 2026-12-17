// SPDX-License-Identifier: GPL-3.0-or-later
//! Playback extras in the Loops & Markers tab (M4-25): the gap between passes (seconds or
//! "= loop length", SPEC-LOOP-011 AC1), the start delay and the loop count (SPEC-LOOP-013),
//! and the rewind-on-stop setting (SPEC-PLAY-010 AC3).

use lento_control::View;
use lento_control::train::Gap;
use lento_engine::Engine;

use crate::theme::MIN_CONTROL;
use crate::transport::send_all;

/// Puts the config's rewind-on-stop on the engine (the song's own value still wins).
pub fn rewind(view: &mut View, engine: &Engine, secs: f64) {
    view.aux.mix.rewind_default = secs;
    engine.send(view.rewind_command());
}

/// The gap, start delay and loop count controls. Every change is a `View::set_practice` call,
/// so the session and the autosave see it, and the engine gets the practice commands.
pub fn row(ui: &mut egui::Ui, view: &mut View, engine: &Engine) {
    let pr = &view.aux.pr;
    let mut gap_loop = pr.gap_loop;
    let mut gap = if let Gap::Secs(s) = pr.gap { s } else { 0.0 };
    let (mut delay, mut passes) = (pr.start_delay, pr.loop_count.unwrap_or(0));
    let mut edits: Vec<(&str, String)> = Vec::new();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = MIN_CONTROL;
        let label = ui.label(tr!("loops-gap"));
        let dv = egui::DragValue::new(&mut gap).range(0.0..=60.0).speed(0.1);
        if ui
            .add_enabled(!gap_loop, dv)
            .labelled_by(label.id)
            .changed()
        {
            edits.push(("gap", gap.to_string()));
        }
        if ui
            .checkbox(&mut gap_loop, tr!("loops-gap-is-loop-length"))
            .changed()
        {
            let v = if gap_loop {
                "loop".into()
            } else {
                gap.to_string()
            };
            edits.push(("gap", v));
        }
        let label = ui.label(tr!("loops-start-delay"));
        let dv = egui::DragValue::new(&mut delay)
            .range(0.0..=30.0)
            .speed(0.1);
        if ui.add(dv).labelled_by(label.id).changed() {
            edits.push(("delay", delay.to_string()));
        }
        let label = ui.label(tr!("loops-loop-count"));
        let dv = egui::DragValue::new(&mut passes).range(0..=999);
        if ui.add(dv).labelled_by(label.id).changed() {
            edits.push(("passes", passes.to_string()));
        }
    });
    if edits.is_empty() {
        return;
    }
    for (k, v) in edits {
        if let Err(e) = view.set_practice(k, &v) {
            view.msg = e;
        }
    }
    let mut cmds = view.practice_commands();
    cmds.extend(view.sync_gap());
    send_all(view, engine, cmds);
}
