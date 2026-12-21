// SPDX-License-Identifier: GPL-3.0-or-later
//! Style plumbing (Q5): the `[gui]` config read once, the Controls style choice, and the
//! `StyleConfig` QObject that hands `theme` and `ui_scale` to the `LentoStyle` QML singleton.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The Controls style used when nothing better is available.
pub const FALLBACK_STYLE: &str = "Fusion";
/// The KDE desktop style (Kirigami's Controls style), preferred when it is installed.
pub const KDE_STYLE: &str = "org.kde.desktop";

/// The `[gui]` section of the user's config, loaded once. A broken or missing file gives the
/// defaults (the egui GUI shows the warnings; the Qt GUI starts regardless).
pub fn gui_config() -> &'static lento_config::Gui {
    static GUI: OnceLock<lento_config::Gui> = OnceLock::new();
    GUI.get_or_init(|| {
        lento_config::load(&lento_config::Overrides::default())
            .map(|l| l.config.gui)
            .unwrap_or_default()
    })
}

/// The style to set before the application object exists, or `None` to leave it to Qt.
/// - `env` (`QT_QUICK_CONTROLS_STYLE`) set: `None`, Qt reads it itself and it always wins.
/// - `configured` (`[gui] style`) other than `auto`: that style; `org.kde.desktop` falls back
///   to Fusion when it is not installed.
/// - otherwise `org.kde.desktop` when `kde_available`, else Fusion.
pub fn choose_style(
    env: Option<&str>,
    configured: Option<&str>,
    kde_available: bool,
) -> Option<String> {
    if env.is_some_and(|e| !e.is_empty()) {
        return None;
    }
    let configured = configured
        .map(str::trim)
        .filter(|c| !c.is_empty() && !c.eq_ignore_ascii_case("auto"));
    let name = match configured {
        Some(c) if c == KDE_STYLE && !kde_available => FALLBACK_STYLE,
        Some(c) => c,
        None if kde_available => KDE_STYLE,
        None => FALLBACK_STYLE,
    };
    Some(name.to_owned())
}

/// Whether `org.kde.desktop` can be loaded: its `qmldir` lies in one of `dirs`.
pub fn kde_style_in(dirs: &[PathBuf]) -> bool {
    dirs.iter()
        .any(|d| d.join("org/kde/desktop/qmldir").is_file())
}

/// The QML import directories to probe: the Qt environment variables, the directory next to
/// the executable, and the usual distribution locations.
pub fn qml_import_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = ["QML2_IMPORT_PATH", "QML_IMPORT_PATH"]
        .iter()
        .filter_map(std::env::var_os)
        .flat_map(|v| std::env::split_paths(&v).collect::<Vec<_>>())
        .collect();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        dirs.push(dir.join("../qml"));
    }
    dirs.extend(
        [
            "/usr/lib/qt6/qml",
            "/usr/lib64/qt6/qml",
            "/usr/lib/x86_64-linux-gnu/qt6/qml",
            "/usr/lib/aarch64-linux-gnu/qt6/qml",
            "/usr/lib/qt/qml",
        ]
        .map(PathBuf::from),
    );
    dirs
}

/// [`choose_style`] for this process: the environment, the config and the installed styles.
pub fn startup_style() -> Option<String> {
    let env = std::env::var("QT_QUICK_CONTROLS_STYLE").ok();
    choose_style(
        env.as_deref(),
        gui_config().style.as_deref(),
        kde_style_in(&qml_import_dirs()),
    )
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        /// `[gui] theme` and `[gui] ui_scale` as QML sees them; `LentoStyle` reads this.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, theme)]
        #[qproperty(f64, scale, cxx_name = "uiScale")]
        type StyleConfig = super::StyleConfigRust;
    }
}

use cxx_qt_lib::QString;

/// Rust state behind `StyleConfig`.
#[derive(Debug)]
pub struct StyleConfigRust {
    theme: QString,
    scale: f64,
}

impl Default for StyleConfigRust {
    fn default() -> Self {
        let gui = gui_config();
        Self {
            theme: QString::from(gui.theme.as_deref().unwrap_or("system")),
            scale: gui.ui_scale.unwrap_or(1.0),
        }
    }
}
