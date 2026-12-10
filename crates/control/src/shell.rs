// SPDX-License-Identifier: GPL-3.0-or-later
//! Window shell state (M4-14, SPEC-GUI-001 `[v1]`, GUI-014): the library sidebar, the tabbed
//! drawer and where the drawer sits. Toolkit-free, so the frontends and tests share it.

/// Below this window width (logical px) the drawer is a bottom sheet (GUI-001 AC2).
pub const NARROW_BELOW: f32 = 900.0;

/// The drawer's tabs, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Loops,
    Eq,
    Trainer,
    Export,
    Stems,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Loops, Tab::Eq, Tab::Trainer, Tab::Export, Tab::Stems];

    /// The text on the tab.
    pub fn label(self) -> &'static str {
        match self {
            Tab::Loops => "Loops & Markers",
            Tab::Eq => "EQ & Mix",
            Tab::Trainer => "Trainer",
            Tab::Export => "Export",
            Tab::Stems => "Stems",
        }
    }

    /// The config value (`[gui] drawer_tab`).
    pub fn name(self) -> &'static str {
        match self {
            Tab::Loops => "loops",
            Tab::Eq => "eq",
            Tab::Trainer => "trainer",
            Tab::Export => "export",
            Tab::Stems => "stems",
        }
    }

    pub fn from_name(s: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.name() == s)
    }
}

/// Where the drawer is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// A panel on the right.
    Side,
    /// A sheet over the bottom of the window.
    BottomSheet,
}

/// The drawer's place for a window `width` in logical px.
pub fn placement(width: f32) -> Placement {
    if width < NARROW_BELOW {
        Placement::BottomSheet
    } else {
        Placement::Side
    }
}

/// Which panels are open. Both start closed; the window restores them from the config.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shell {
    pub sidebar: bool,
    pub drawer: bool,
    pub tab: Tab,
    /// The trainer strip under the waveform (`Ctrl+T`, M4-30). Shown by default.
    pub trainer_strip: bool,
}

impl Default for Shell {
    fn default() -> Self {
        Shell {
            sidebar: false,
            drawer: false,
            tab: Tab::default(),
            trainer_strip: true,
        }
    }
}

impl Shell {
    pub fn toggle_sidebar(&mut self) {
        self.sidebar = !self.sidebar;
    }

    pub fn toggle_drawer(&mut self) {
        self.drawer = !self.drawer;
    }

    pub fn toggle_trainer_strip(&mut self) {
        self.trainer_strip = !self.trainer_strip;
    }

    /// Opens the drawer on `tab` (or closes it when it already shows that tab).
    pub fn show_tab(&mut self, tab: Tab) {
        if self.drawer && self.tab == tab {
            self.drawer = false;
        } else {
            (self.drawer, self.tab) = (true, tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_windows_get_a_bottom_sheet() {
        assert_eq!(placement(1280.0), Placement::Side);
        assert_eq!(placement(900.0), Placement::Side);
        assert_eq!(placement(899.0), Placement::BottomSheet);
        assert_eq!(placement(800.0), Placement::BottomSheet);
    }

    #[test]
    fn the_trainer_strip_is_shown_by_default_and_toggles() {
        let mut s = Shell::default();
        assert!(s.trainer_strip);
        s.toggle_trainer_strip();
        assert!(!s.trainer_strip);
    }

    #[test]
    fn tab_names_round_trip() {
        for t in Tab::ALL {
            assert_eq!(Tab::from_name(t.name()), Some(t));
        }
        assert_eq!(Tab::from_name("nope"), None);
    }

    #[test]
    fn show_tab_opens_switches_and_closes() {
        let mut s = Shell::default();
        s.show_tab(Tab::Eq);
        assert_eq!((s.drawer, s.tab), (true, Tab::Eq));
        s.show_tab(Tab::Export);
        assert_eq!((s.drawer, s.tab), (true, Tab::Export));
        s.show_tab(Tab::Export);
        assert!(!s.drawer);
    }
}
