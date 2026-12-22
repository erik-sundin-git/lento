// SPDX-License-Identifier: GPL-3.0-or-later
//! Q11: the export page's presenter, the settings values and their config edits, the error
//! texts. (The export running on the worker is in `player.rs`.)

use std::time::{Duration, Instant};

use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;
use lento_control::i18n::{I18n, with_scoped};
use lento_control::{ExportFmt, ExportOpts, ExportScope, new_view};
use lento_gui_qt::errtext;
use lento_gui_qt::export::{self, OptsExt, Report};
use lento_gui_qt::settings::{self, Values};
use lento_render::background::Update;
use lento_session::Session;
use lento_types::{LoopRegion, Pitch, Speed, Time};

fn view() -> lento_control::View {
    new_view(
        Session::default(),
        Speed::from_percent(75.0).value,
        Pitch::from_cents(-215).value,
    )
}

#[test]
fn export_settings_follow_the_view_and_the_scope() {
    let mut v = view();
    let s = ExportOpts::default().settings(&v).expect("whole song");
    assert!((s.speed.percent() - 75.0).abs() < 1e-9);
    assert_eq!(s.pitch.total_cents(), -215);
    assert!(s.range.is_none() && s.loop_export.is_none());

    let o = export::opts(0, 2, 3);
    assert_eq!((o.scope, o.passes), (ExportScope::Loop, 3));
    assert!(o.settings(&v).is_err(), "a loop export needs a loop");
    let r = LoopRegion::new(
        Time::from_secs(1.0),
        Time::from_secs(3.0),
        Time::from_secs(10.0),
    );
    v.region = Some(r.value);
    assert_eq!(
        o.settings(&v).expect("loop").loop_export.map(|l| l.passes),
        Some(3)
    );
    let range = export::opts(0, 1, 1).settings(&v).expect("range").range;
    assert_eq!(
        range.map(|(a, b)| (a.secs(), b.map(Time::secs))),
        Some((1.0, Some(3.0)))
    );
}

#[test]
fn page_choices_become_options_and_out_of_range_indices_fall_back() {
    assert_eq!(export::opts(5, 0, 1).fmt, ExportFmt::Ogg);
    assert_eq!(export::opts(99, 99, 1).fmt, ExportFmt::Wav16);
    assert_eq!(export::opts(99, 99, 1).scope, ExportScope::Song);
    assert!(!export::FORMATS.contains(&ExportFmt::Mp3));
}

#[test]
fn a_request_needs_a_song_and_names_the_file_next_to_it() {
    let v = view();
    let o = ExportOpts::default();
    assert!(export::request(&o, &v, None).is_err());
    let r = export::request(&o, &v, Some(std::path::Path::new("/music/Song.flac"))).expect("req");
    assert_eq!(r.out.parent(), Some(std::path::Path::new("/music")));
    assert_eq!(r.out.extension().and_then(|e| e.to_str()), Some("wav"));
    assert!(!r.overwrite);
}

#[test]
fn the_report_follows_the_export_updates() {
    let mut r = Report {
        running: true,
        ..Default::default()
    };
    r.apply(Update::Decoding(None));
    assert!(r.decoding && r.running && r.progress == 0.0);
    r.apply(Update::Progress(0.5));
    assert!(!r.decoding && (r.progress - 0.5).abs() < 1e-9);
    r.apply(Update::Done("/tmp/x.wav".into()));
    assert!(
        !r.running && r.finished == 1 && r.message.contains("/tmp/x.wav"),
        "{r:?}"
    );
    r.apply(Update::Cancelled);
    assert_eq!(r.finished, 2);
    r.apply(Update::Failed("the export thread stopped".into()));
    assert!(r.message.contains("export thread stopped"), "{}", r.message);
}

#[test]
fn export_model_lists_the_formats_and_ignores_a_missing_player() {
    let mut m = export::qobject::new_export_model();
    assert_eq!(m.format_names().len(), export::FORMATS.len() as isize);
    assert_eq!(m.passes(), &1);
    // SAFETY: a null player is allowed by the contract.
    unsafe {
        m.pin_mut().sync(std::ptr::null_mut());
        m.pin_mut().start(std::ptr::null_mut(), false);
        m.pin_mut().cancel(std::ptr::null_mut());
    }
    assert!(!m.running());
    m.pin_mut().set_scope(2);
    assert_eq!(m.scope(), &2);
}

#[test]
fn settings_values_are_clamped_and_become_config_edits() {
    let v = Values {
        theme: "neon".into(),
        scale: 9.0,
        language: "xx".into(),
        style: "  ".into(),
        device: " hw:1 ".into(),
    }
    .normalised();
    assert_eq!(
        (
            v.theme.as_str(),
            v.scale,
            v.language.as_str(),
            v.style.as_str(),
            v.device.as_str()
        ),
        ("system", 2.0, "auto", "auto", "hw:1")
    );
    let low = Values {
        scale: 0.1,
        ..v.clone()
    }
    .normalised();
    assert_eq!(low.scale, 0.75);

    let dir = std::env::temp_dir().join(format!("lento-gui-qt-q11-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("test io");
    let path = dir.join("config.toml");
    std::fs::write(&path, "# mine\n[gui]\nsidebar_width = 250\n").expect("test io");
    let done = Values {
        theme: "dark".into(),
        language: "sv".into(),
        device: String::new(),
        ..v
    };
    lento_config::write_edits(&path, &done.edits()).expect("write");
    let text = std::fs::read_to_string(&path).expect("read");
    assert!(
        text.contains("# mine") && text.contains("sidebar_width = 250"),
        "{text}"
    );
    assert!(
        text.contains("theme = \"dark\"") && text.contains("language = \"sv\""),
        "{text}"
    );
    assert!(!text.contains("device"), "{text}");
}

#[test]
fn settings_save_on_a_thread_and_the_hint_is_dismissed_for_good() {
    let dir = std::env::temp_dir().join(format!("lento-gui-qt-q11b-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("test io");
    let path = dir.join("config.toml");
    settings::write_async(path.clone(), vec![settings::dismiss_edit()], |e| {
        panic!("{e}")
    });
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if text.contains("first_run_hint = false") {
            break;
        }
        assert!(Instant::now() < end, "not written: {text}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn settings_model_normalises_on_save_without_a_config_path() {
    let mut m = settings::qobject::new_settings_model();
    m.pin_mut().set_theme(QString::from("light"));
    m.pin_mut().set_scale(5.0);
    m.pin_mut().save();
    assert_eq!(m.scale(), &2.0);
    assert_eq!(m.theme().to_string(), "light");
    let _ = m.rust();
}

#[test]
fn error_texts_are_readable_and_follow_the_language() {
    let e = Speed::parse("abc").expect_err("bad speed");
    with_scoped(std::sync::Arc::new(I18n::new("en")), || {
        assert_eq!(errtext::parse_error(&e), e.to_string());
        assert_eq!(errtext::export_failure("disk full"), "disk full");
    });
    with_scoped(std::sync::Arc::new(I18n::new("sv")), || {
        let t = errtext::parse_error(&e);
        assert_ne!(t, e.to_string(), "not translated: {t}");
        assert!(t.contains("abc"), "{t}");
        assert_ne!(
            errtext::export_failure("the export thread stopped"),
            "the export thread stopped"
        );
    });
    let w = Speed::parse("9999")
        .expect("clamped")
        .warning
        .expect("warning");
    with_scoped(std::sync::Arc::new(I18n::new("en")), || {
        assert_eq!(errtext::range_warning(&w), w.to_string());
    });
}

#[test]
fn two_quick_saves_leave_the_newer_values_on_disk() {
    let dir = std::env::temp_dir().join(format!("lento-gui-qt-q11c-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("test io");
    let path = dir.join("config.toml");
    for round in 0..20 {
        let _ = std::fs::remove_file(&path);
        let old = Values {
            theme: "light".into(),
            scale: 1.0,
            language: "en".into(),
            style: "auto".into(),
            device: String::new(),
        };
        let new = Values {
            theme: "dark".into(),
            scale: 1.5,
            language: "sv".into(),
            ..old.clone()
        };
        settings::write_async(path.clone(), old.edits(), |e| panic!("{e}"));
        settings::write_async(path.clone(), new.edits(), |e| panic!("{e}"));
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let t = std::fs::read_to_string(&path).unwrap_or_default();
            if t.contains("theme = \"dark\"") && t.contains("ui_scale = 1.5") {
                break;
            }
            assert!(
                Instant::now() < end,
                "round {round}: newer values missing: {t}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // Give a wrongly ordered older write time to land, then check it did not.
        std::thread::sleep(Duration::from_millis(30));
        let t = std::fs::read_to_string(&path).expect("read");
        assert!(
            t.contains("language = \"sv\"") && !t.contains("\"light\""),
            "round {round}: {t}"
        );
    }
}
