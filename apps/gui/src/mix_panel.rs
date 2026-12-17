// SPDX-License-Identifier: GPL-3.0-or-later
//! The EQ & Mix panel in the drawer (M4-15; SPEC-GUI-014, SPEC-DSP-010..012, SPEC-PLAY-050..052,
//! SPEC-DSP-030 AC4). Every control is a `MixAction` through the planner, so the keys, the
//! terminal and this panel share one path. Preamp, balance and volume use the shared value
//! control (`value::field`: steps, typed entry, double-click reset).

use lento_control::mix::{MODES, MixAction};
use lento_control::{Action, View};
use lento_engine::{CLIP_INDICATOR_DB, ChannelMode, EQ_BAND_HZ, EQ_BANDS, EQ_PRESETS, Engine};

use crate::theme::{MIN_CONTROL, Tokens};
use crate::transport::dispatch;
use crate::value::{Field, Gesture, field};

/// Height of a band slider in points.
const BAND_HEIGHT: f32 = 96.0;
/// Bands per row (two rows of five fit the 340 px drawer).
const PER_ROW: usize = 5;
/// The gain-reduction meter's full scale in dB.
const METER_MAX_DB: f32 = 12.0;

/// `31.5 Hz`, `1 kHz`, `16 kHz`.
pub fn band_label(hz: f64) -> String {
    if hz >= 1000.0 {
        format!("{} kHz", hz / 1000.0)
    } else {
        format!("{hz} Hz")
    }
}

/// `+3.5` / `0` / `-6`.
fn db_text(db: f32) -> String {
    if db == 0.0 {
        "0".into()
    } else {
        format!("{db:+.1}")
    }
}

/// The panel with the engine's current gain reduction.
pub fn show(ui: &mut egui::Ui, view: &mut View, engine: &Engine, t: &Tokens) {
    let gr = engine.snapshot().limiter_gr_db;
    show_with(ui, view, engine, t, gr);
}

/// The panel with an explicit gain reduction (dB, >= 0), for tests.
pub fn show_with(ui: &mut egui::Ui, view: &mut View, engine: &Engine, t: &Tokens, gr_db: f32) {
    let mut acts: Vec<MixAction> = Vec::new();
    top_row(ui, view, t, &mut acts);
    bands(ui, view, &mut acts);
    values(ui, view, t, &mut acts);
    channels(ui, view, t, &mut acts);
    limiter(ui, view, t, gr_db, &mut acts);
    for a in acts {
        dispatch(view, engine, Action::Mix(a));
    }
}

/// The built-in preset's name in the current language; unknown names stay as they are.
fn preset_name(name: &str) -> String {
    match name {
        "Flat" => tr!("mix-preset-flat"),
        "Bass boost" => tr!("mix-preset-bass-boost"),
        "Bass cut" => tr!("mix-preset-bass-cut"),
        "Guitar presence" => tr!("mix-preset-guitar-presence"),
        "Vocal cut" => tr!("mix-preset-vocal-cut"),
        "Bass focus" => tr!("mix-preset-bass-focus"),
        other => other.to_owned(),
    }
}

fn mode_label(m: ChannelMode) -> String {
    match m {
        ChannelMode::Stereo => tr!("mix-mode-stereo"),
        ChannelMode::Left => tr!("mix-mode-left"),
        ChannelMode::Right => tr!("mix-mode-right"),
        ChannelMode::Mono => tr!("mix-mode-mono"),
        ChannelMode::Swap => tr!("mix-mode-swap"),
        ChannelMode::Invert => tr!("mix-mode-invert"),
    }
}

fn toggle(ui: &mut egui::Ui, on: bool, label: &str, t: &Tokens) -> bool {
    let mut b =
        egui::Button::new(egui::RichText::new(label).color(if on { t.on_accent } else { t.text }))
            .min_size(egui::Vec2::splat(MIN_CONTROL));
    if on {
        b = b.fill(t.accent);
    }
    let r = ui.add(b);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    r.clicked()
}

fn top_row(ui: &mut egui::Ui, view: &View, t: &Tokens, acts: &mut Vec<MixAction>) {
    ui.horizontal_wrapped(|ui| {
        if toggle(ui, !view.eq().bypass, &tr!("mix-eq-on"), t) {
            acts.push(MixAction::ToggleEq);
        }
        if toggle(ui, view.session.playback.bypass, &tr!("mix-bypass-all"), t) {
            acts.push(MixAction::ToggleBypass);
        }
        if toggle(ui, view.session.playback.formant, &tr!("mix-formant"), t) {
            acts.push(MixAction::ToggleFormant);
        }
        let menu =
            ui.add(egui::Button::new(tr!("mix-presets")).min_size(egui::Vec2::splat(MIN_CONTROL)));
        egui::Popup::menu(&menu).show(|ui| {
            for (i, p) in EQ_PRESETS.iter().enumerate() {
                if ui.button(preset_name(p.name)).clicked() {
                    acts.push(MixAction::Preset(i as u8));
                    ui.close();
                }
            }
            ui.separator();
            for n in 1..=lento_control::mix::USER_SLOTS as u8 {
                let slot = &view.aux.mix.presets[usize::from(n) - 1];
                ui.horizontal(|ui| {
                    let name = slot
                        .as_ref()
                        .map_or_else(|| tr!("mix-slot-empty"), |p| p.name.clone());
                    let r = ui.add_enabled(
                        slot.is_some(),
                        egui::Button::new(tr!("mix-slot-recall", "n" => n, "name" => name)),
                    );
                    if r.clicked() {
                        acts.push(MixAction::RecallPreset(n));
                        ui.close();
                    }
                    if ui.button(tr!("mix-slot-store", "n" => n)).clicked() {
                        acts.push(MixAction::StorePreset(n));
                        ui.close();
                    }
                });
            }
        });
        if ui
            .add(egui::Button::new(tr!("mix-auto-preamp")).min_size(egui::Vec2::splat(MIN_CONTROL)))
            .clicked()
        {
            acts.push(MixAction::AutoPreamp);
        }
    });
}

fn bands(ui: &mut egui::Ui, view: &View, acts: &mut Vec<MixAction>) {
    let eq = view.eq();
    for row in 0..EQ_BANDS / PER_ROW {
        ui.horizontal(|ui| {
            #[allow(clippy::needless_range_loop)] // `i` also indexes the view's bands
            for i in row * PER_ROW..(row + 1) * PER_ROW {
                ui.vertical(|ui| {
                    ui.set_width(58.0);
                    ui.spacing_mut().slider_width = BAND_HEIGHT;
                    let name = band_label(EQ_BAND_HZ[i]);
                    let label = ui.label(egui::RichText::new(&name).small());
                    let mut db = eq.bands[i];
                    let r = ui
                        .add(
                            egui::Slider::new(&mut db, -12.0..=12.0)
                                .vertical()
                                .step_by(0.5)
                                .show_value(false)
                                .trailing_fill(false),
                        )
                        .labelled_by(label.id);
                    let reading = ui.label(egui::RichText::new(db_text(eq.bands[i])).monospace());
                    reading.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Label,
                            true,
                            tr!("mix-band-gain", "name" => name, "value" => db_text(eq.bands[i])),
                        )
                    });
                    if r.double_clicked() {
                        acts.push(MixAction::EqBand {
                            band: i as u8,
                            db: 0.0,
                        });
                    } else if r.changed() {
                        acts.push(MixAction::EqBand { band: i as u8, db });
                    }
                });
            }
        });
    }
}

/// One value row: preamp, balance or volume through the shared control.
#[allow(clippy::too_many_arguments)]
fn value_row(
    ui: &mut egui::Ui,
    name: &str,
    text: String,
    is_default: bool,
    t: &Tokens,
    step: impl Fn(i32, bool) -> MixAction,
    typed: impl Fn(f32) -> MixAction,
    reset: MixAction,
    view: &mut View,
    acts: &mut Vec<MixAction>,
) {
    ui.horizontal(|ui| {
        ui.label(name);
        let f = Field {
            name,
            text,
            is_default,
            badge: String::new(),
            dial: None,
        };
        for g in field(ui, &f, t) {
            match g {
                Gesture::Step { dir, fine } => acts.push(step(dir, fine)),
                Gesture::Reset => acts.push(reset),
                Gesture::Typed(s) => match parse_number(&s) {
                    Some(x) => acts.push(typed(x)),
                    None => view.msg = tr!("mix-not-a-number", "text" => s),
                },
                Gesture::Drag(_) => {}
            }
        }
    });
}

/// `3`, `-1.5`, `+2 dB`, `-inf` (mute).
pub fn parse_number(s: &str) -> Option<f32> {
    let s = s
        .trim()
        .trim_end_matches("dB")
        .trim_end_matches("db")
        .trim();
    if s.eq_ignore_ascii_case("-inf") || s.eq_ignore_ascii_case("mute") {
        return Some(f32::NEG_INFINITY);
    }
    s.parse::<f32>().ok().filter(|x| x.is_finite())
}

fn values(ui: &mut egui::Ui, view: &mut View, t: &Tokens, acts: &mut Vec<MixAction>) {
    let eq = view.eq();
    value_row(
        ui,
        &tr!("mix-preamp"),
        format!("{:+.1} dB", eq.preamp_db),
        eq.preamp_db == 0.0,
        t,
        |d, _| MixAction::PreampStep(0.5 * d as f32),
        MixAction::Preamp,
        MixAction::Preamp(0.0),
        view,
        acts,
    );
    let bal = view.balance();
    value_row(
        ui,
        &tr!("mix-balance"),
        match bal as i32 {
            0 => tr!("mix-centre"),
            b if b < 0 => tr!("mix-left", "n" => -b),
            b => tr!("mix-right", "n" => b),
        },
        bal == 0.0,
        t,
        |d, fine| MixAction::BalanceStep(d as f32 * if fine { 1.0 } else { 10.0 }),
        MixAction::Balance,
        MixAction::Balance(0.0),
        view,
        acts,
    );
    let vol = view.volume_db();
    value_row(
        ui,
        &tr!("mix-volume"),
        if vol.is_finite() {
            format!("{vol:+.1} dB")
        } else {
            tr!("mix-mute")
        },
        vol == 0.0,
        t,
        |d, fine| MixAction::VolumeStep(d as f32 * if fine { 0.5 } else { 1.0 }),
        MixAction::Volume,
        MixAction::Volume(0.0),
        view,
        acts,
    );
}

fn channels(ui: &mut egui::Ui, view: &View, t: &Tokens, acts: &mut Vec<MixAction>) {
    ui.label(tr!("mix-channels"));
    ui.horizontal_wrapped(|ui| {
        for m in MODES {
            if toggle(ui, view.channel_mode() == m, &mode_label(m), t) {
                acts.push(MixAction::SetChannelMode(m));
            }
        }
    });
    if toggle(ui, view.aux.mix.mono, &tr!("mix-mono-processing"), t) {
        acts.push(MixAction::ToggleMono);
    }
}

fn limiter(ui: &mut egui::Ui, view: &View, t: &Tokens, gr_db: f32, acts: &mut Vec<MixAction>) {
    ui.horizontal(|ui| {
        if toggle(ui, view.aux.mix.limiter, &tr!("mix-limiter"), t) {
            acts.push(MixAction::ToggleLimiter);
        }
        let gr = gr_db.max(0.0);
        let (rect, r) = ui.allocate_exact_size(egui::vec2(120.0, 16.0), egui::Sense::hover());
        let text = tr!("mix-gain-reduction", "value" => format!("{gr:.1}"));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, &text));
        let p = ui.painter();
        p.rect_stroke(
            rect,
            3.0,
            egui::Stroke::new(1.0, t.border),
            egui::StrokeKind::Inside,
        );
        let w = rect.width() * (gr / METER_MAX_DB).clamp(0.0, 1.0);
        p.rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(w, rect.height())),
            3.0,
            t.accent,
        );
        ui.weak(format!("{gr:.1} dB"));
        let clip = gr > CLIP_INDICATOR_DB;
        let (rect, r) = ui.allocate_exact_size(egui::Vec2::splat(16.0), egui::Sense::hover());
        let label = if clip {
            tr!("mix-clip-on")
        } else {
            tr!("mix-clip-off")
        };
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
        let color = if clip {
            egui::Color32::from_rgb(0xe0, 0x30, 0x30)
        } else {
            t.border
        };
        ui.painter().circle_filled(rect.center(), 7.0, color);
    });
}
