// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
//! Saved-loop slots in the header (M3-15a; SPEC-LOOP-020, SPEC-GUI-001 AC1).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use slowdown_engine::{Engine, EngineConfig};
use slowdown_gui::App;
use slowdown_session::{Session, Store};

fn wav(dir: &Path, name: &str, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join(name);
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    for i in 0..8000 * secs {
        w.write_sample(((i % 80) as i16 - 40) * 100).unwrap();
    }
    w.finalize().unwrap();
    p
}

fn until(h: &mut Harness<'static, App>, what: &str, f: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(h.state()) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A 20 s song whose session holds the temporary loop 2-6 s.
fn scene() -> (tempfile::TempDir, Harness<'static, App>, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), "a.wav", 20);
    let key = slowdown_session::fast_id(&song).unwrap();
    let mut s = Session::default();
    s.temp_loop = Some(slowdown_session::Loop {
        id: "temp".into(),
        a: 2.0,
        b: 6.0,
        enabled: true,
        ..Default::default()
    });
    Store::new(sessions.clone())
        .save_for(&song, &key, &s)
        .unwrap();
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, engine, rx, None, None);
    app.set_session_dir(Some(sessions));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.state().open_file(song.clone());
    until(&mut h, "the restore", |a| a.view().region.is_some());
    (d, h, song)
}

fn save_default(h: &mut Harness<'static, App>) {
    h.get_by_label("Save loop").click();
    for _ in 0..4 {
        h.step();
    }
    h.get_by_label("OK").click();
    h.step();
    h.step();
}

#[test]
fn save_shows_the_name_in_a_slot_and_recall_sets_the_loop() {
    let (_d, mut h, _) = scene();
    save_default(&mut h);
    let _ = h.get_by_label("1 Loop 1");
    assert_eq!(h.state().view().session.loops.len(), 1);
    // Move the loop away, then recall it from the slot.
    let c = h.state_mut().view_mut().set_region(10.0, 12.0);
    h.state_mut().view_mut().note_sent(&c);
    h.get_by_label("1 Loop 1").click();
    h.step();
    let r = h.state().view().region.unwrap();
    assert_eq!((r.a().secs(), r.b().secs()), (2.0, 6.0));
    assert!(h.state().view().aux.dirty || h.state().view().session.active_loop.is_some());
}

#[test]
fn empty_slot_recall_is_a_message_only() {
    let (_d, mut h, _) = scene();
    h.get_by_label("3").click();
    h.step();
    assert_eq!(h.state().view().msg, "no loop in slot 3");
    assert_eq!(h.state().view().session.loops.len(), 0);
}

#[test]
fn save_is_off_without_a_loop() {
    let d = tempfile::tempdir().unwrap();
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let app = App::new(&egui::Context::default(), engine, rx, None, None);
    let h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    drop(d);
    assert!(h.get_by_label("Save loop").accesskit_node().is_disabled());
}

#[test]
fn rename_through_the_context_menu() {
    let (_d, mut h, _) = scene();
    save_default(&mut h);
    h.get_by_label("1 Loop 1").click_secondary();
    h.step();
    h.step();
    h.get_by_label("Rename").click();
    for _ in 0..4 {
        h.step();
    }
    let edit = h.get_by_role(egui::accesskit::Role::TextInput);
    edit.focus();
    h.step();
    // Replace the text: select all, then type.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.step();
    h.get_by_role(egui::accesskit::Role::TextInput)
        .type_text("Solo");
    h.step();
    h.get_by_label("OK").click();
    h.step();
    h.step();
    let _ = h.get_by_label("1 Solo");
    assert_eq!(h.state().view().session.loops[0].name, "Solo");
}

#[test]
fn delete_through_the_context_menu_keeps_the_temporary_loop() {
    let (_d, mut h, _) = scene();
    save_default(&mut h);
    h.get_by_label("1 Loop 1").click_secondary();
    h.step();
    h.step();
    h.get_by_label("Delete").click();
    h.step();
    h.step();
    assert!(h.state().view().session.loops.is_empty());
    assert!(h.query_by_label("1 Loop 1").is_none());
    assert!(h.state().view().region.is_some());
}

#[test]
fn overwrite_replaces_the_loop_with_the_current_one() {
    let (_d, mut h, _) = scene();
    save_default(&mut h);
    let c = h.state_mut().view_mut().set_region(10.0, 12.0);
    h.state_mut().view_mut().note_sent(&c);
    h.get_by_label("1 Loop 1").click_secondary();
    h.step();
    h.step();
    h.get_by_label("Overwrite").click();
    h.step();
    let l = &h.state().view().session.loops[0];
    assert_eq!((l.a, l.b), (10.0, 12.0));
}

#[test]
fn saved_loops_come_back_after_reopening() {
    let (d, mut h, song) = scene();
    save_default(&mut h);
    drop(h);
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_session_dir(Some(d.path().join("s")));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.state().open_file(song);
    until(&mut h, "the restore", |a| {
        !a.view().session.loops.is_empty()
    });
    h.step();
    let _ = h.get_by_label("1 Loop 1");
}

#[test]
fn overview_click_on_a_named_loop_recalls_it() {
    use egui::{Event, Modifiers, PointerButton, pos2};
    let (_d, mut h, _) = scene();
    save_default(&mut h);
    // Move the loop away; the saved one is 2-6 s of the 20 s song.
    let c = h.state_mut().view_mut().set_region(10.0, 12.0);
    h.state_mut().view_mut().note_sent(&c);
    h.step();
    let r = h.state_mut().wave_mut().overview_rect;
    let p = pos2(r.left() + r.width() * (4.0 / 20.0), r.center().y);
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.step();
    let r = h.state().view().region.unwrap();
    assert_eq!((r.a().secs(), r.b().secs()), (2.0, 6.0));
}
