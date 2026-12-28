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

/// Whether the user chose a Qt platform theme (`QT_QPA_PLATFORMTHEME`: qt6ct, kde, ...), whose
/// palette the `system` theme then follows (`LentoStyle.followsDesktop`).
pub fn platform_theme_set(env: Option<&str>) -> bool {
    env.is_some_and(|e| !e.trim().is_empty())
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
        #[qproperty(bool, platform_theme, cxx_name = "platformTheme")]
        #[qproperty(f64, sidebar_width, cxx_name = "sidebarWidth")]
        #[qproperty(f64, drawer_width, cxx_name = "drawerWidth")]
        type StyleConfig = super::StyleConfigRust;

        /// Saves `[gui] sidebar_width` and `drawer_width` (logical px, clamped to the
        /// panels' ranges) on a short-lived thread; the file keeps its other keys.
        #[qinvokable]
        #[cxx_name = "saveWidths"]
        fn save_widths(self: &StyleConfig, sidebar: f64, drawer: f64);
    }
}

use cxx_qt_lib::QString;

/// Rust state behind `StyleConfig`.
#[derive(Debug)]
pub struct StyleConfigRust {
    theme: QString,
    scale: f64,
    platform_theme: bool,
    sidebar_width: f64,
    drawer_width: f64,
}

/// Sidebar width range and default (logical px; the egui GUI's).
pub const SIDEBAR_RANGE: (f64, f64) = (160.0, 480.0);
pub const SIDEBAR_DEFAULT: f64 = 220.0;
/// Drawer width range and default.
pub const DRAWER_RANGE: (f64, f64) = (340.0, 600.0);
pub const DRAWER_DEFAULT: f64 = 340.0;

/// The config file to write: `LENTO_CONFIG`, else the platform path.
pub fn config_path() -> Option<PathBuf> {
    std::env::var_os("LENTO_CONFIG")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| lento_config::Paths::system().map(|p| p.config_file))
}

/// Writes the two panel widths (clamped) into `path`.
pub fn write_widths(
    path: &Path,
    sidebar: f64,
    drawer: f64,
) -> Result<(), lento_config::ConfigError> {
    let s = sidebar.clamp(SIDEBAR_RANGE.0, SIDEBAR_RANGE.1);
    let d = drawer.clamp(DRAWER_RANGE.0, DRAWER_RANGE.1);
    lento_config::write_edits(
        path,
        &[
            lento_config::Edit::new("gui", "sidebar_width", lento_config::EditValue::Float(s)),
            lento_config::Edit::new("gui", "drawer_width", lento_config::EditValue::Float(d)),
        ],
    )
}

impl qobject::StyleConfig {
    fn save_widths(&self, sidebar: f64, drawer: f64) {
        let Some(path) = config_path() else { return };
        // A failed save is not fatal; the widths stay for this run.
        let _ = std::thread::Builder::new()
            .name("settings-writer".into())
            .spawn(move || {
                let _ = write_widths(&path, sidebar, drawer);
            });
    }
}

impl Default for StyleConfigRust {
    fn default() -> Self {
        let gui = gui_config();
        Self {
            theme: QString::from(gui.theme.as_deref().unwrap_or("system")),
            scale: gui.ui_scale.unwrap_or(1.0),
            platform_theme: platform_theme_set(
                std::env::var("QT_QPA_PLATFORMTHEME").ok().as_deref(),
            ),
            sidebar_width: gui
                .sidebar_width
                .unwrap_or(SIDEBAR_DEFAULT)
                .clamp(SIDEBAR_RANGE.0, SIDEBAR_RANGE.1),
            drawer_width: gui
                .drawer_width
                .unwrap_or(DRAWER_DEFAULT)
                .clamp(DRAWER_RANGE.0, DRAWER_RANGE.1),
        }
    }
}
