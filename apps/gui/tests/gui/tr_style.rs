// SPDX-License-Identifier: GPL-3.0-or-later
//! Q5: the `Tr` and `LentoStyle` QML singletons (run in the app, headless) and the Controls
//! style choice (pure function).

use lento_gui::style::{FALLBACK_STYLE, KDE_STYLE, choose_style, kde_style_in};

use crate::harness::run_app;

/// Runs `body` as the root object's `Component.onCompleted`; the script calls `fail(n)` for a
/// failed check (exit code n) and the app exits 0 when it returns normally.
fn run_qml(name: &str, body: &str) {
    let dir = std::env::temp_dir().join(format!("lento-gui-q5-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("test io");
    let file = dir.join(format!("{name}.qml"));
    let qml = format!(
        "import QtQuick\nimport org.lento.app\n\
         QtObject {{\n\
           function fail(n) {{ console.log('check failed:', n); Qt.exit(n) }}\n\
           property string bound: Tr.t('app-no-song')\n\
           Component.onCompleted: {{\n{body}\n Qt.exit(0) }}\n}}\n"
    );
    std::fs::write(&file, qml).expect("test io");
    let out = run_app(&["--qml", &format!("file://{}", file.display())]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{name}: stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn tr_returns_english_and_swedish_and_rebinds_on_switch() {
    run_qml(
        "tr",
        "Tr.setLanguage('en')\n\
         if (Tr.t('app-no-song') !== 'No song') return fail(1)\n\
         if (bound !== 'No song') return fail(2)\n\
         Tr.setLanguage('sv')\n\
         if (Tr.t('app-no-song') !== 'Ingen låt') return fail(3)\n\
         if (bound !== 'Ingen låt') return fail(4)\n\
         if (Tr.language !== 'sv') return fail(5)\n\
         Tr.setLanguage('en')\n\
         if (bound !== 'No song') return fail(6)\n\
         if (Tr.t('app-settings-not-saved', { error: 'disk full' }) !== 'settings not saved: disk full') return fail(7)\n\
         Tr.setLanguage('sv')\n\
         if (Tr.t('app-settings-not-saved', { error: 'x' }) !== 'inställningarna sparades inte: x') return fail(8)",
    );
}

#[test]
fn tr_missing_id_shows_the_id() {
    run_qml(
        "tr-missing",
        "if (Tr.t('no-such-id-xyz') !== 'no-such-id-xyz') return fail(1)\n\
         if (Tr.t('no-such-id-xyz', { a: 1 }) !== 'no-such-id-xyz') return fail(2)",
    );
}

#[test]
fn lento_style_theme_and_scale_switch_values() {
    run_qml(
        "style",
        "LentoStyle.theme = 'dark'\n\
         const darkBg = String(LentoStyle.bg)\n\
         if (!LentoStyle.dark || darkBg !== '#202226') return fail(1)\n\
         LentoStyle.theme = 'light'\n\
         if (LentoStyle.dark || String(LentoStyle.bg) === darkBg) return fail(2)\n\
         LentoStyle.theme = 'high-contrast'\n\
         if (!LentoStyle.highContrast || String(LentoStyle.bg) !== '#000000') return fail(3)\n\
         if (!(LentoStyle.focusRingWidth > 2)) return fail(4)\n\
         LentoStyle.theme = 'system'\n\
         if (LentoStyle.resolved !== 'dark' && LentoStyle.resolved !== 'light') return fail(5)\n\
         LentoStyle.uiScale = 1\n\
         const base = LentoStyle.minControl\n\
         LentoStyle.uiScale = 2\n\
         if (LentoStyle.minControl !== base * 2) return fail(6)\n\
         LentoStyle.uiScale = 9\n\
         if (LentoStyle.scale !== 2) return fail(7)",
    );
}

#[test]
fn style_falls_back_to_fusion_when_kde_style_is_absent() {
    assert_eq!(
        choose_style(None, None, false).as_deref(),
        Some(FALLBACK_STYLE)
    );
    assert_eq!(
        choose_style(None, Some("auto"), false).as_deref(),
        Some("Fusion")
    );
    assert_eq!(choose_style(None, None, true).as_deref(), Some(KDE_STYLE));
    // A config asking for the KDE style without it installed also gives Fusion.
    assert_eq!(
        choose_style(None, Some(KDE_STYLE), false).as_deref(),
        Some("Fusion")
    );
    assert_eq!(
        choose_style(None, Some("Material"), true).as_deref(),
        Some("Material")
    );
}

#[test]
fn style_env_variable_wins() {
    assert_eq!(choose_style(Some("Fusion"), Some("Material"), true), None);
    assert_eq!(choose_style(Some("Basic"), None, true), None);
}

#[test]
fn kde_style_is_found_only_when_its_qmldir_exists() {
    let dir = std::env::temp_dir().join(format!("lento-gui-q5-kde-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!kde_style_in(std::slice::from_ref(&dir)));
    std::fs::create_dir_all(dir.join("org/kde/desktop")).expect("test io");
    std::fs::write(
        dir.join("org/kde/desktop/qmldir"),
        "module org.kde.desktop\n",
    )
    .expect("test io");
    assert!(kde_style_in(&[dir]));
}

#[test]
fn an_empty_platform_theme_counts_as_none() {
    use lento_gui::style::platform_theme_set;
    assert!(platform_theme_set(Some("qt6ct")));
    assert!(!platform_theme_set(None) && !platform_theme_set(Some("")));
}
