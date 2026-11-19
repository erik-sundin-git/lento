// SPDX-License-Identifier: GPL-3.0-or-later
//! Theme tokens (SPEC-GUI-030). Colours come from named tokens; one accent colour.

use egui::{Color32, Theme as SystemTheme};

/// Primary controls are at least this many points square (SPEC-GUI-030 AC3).
pub const MIN_CONTROL: f32 = 44.0;
/// UI scale limits as a factor (75 to 200 %).
pub const SCALE_RANGE: std::ops::RangeInclusive<f32> = 0.75..=2.0;

/// What the user picked. `System` follows the desktop colour scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
    HighContrast,
}

/// A concrete look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Dark,
    Light,
    HighContrast,
}

/// Named colour tokens of one theme.
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub bg: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
}

impl ThemeChoice {
    /// The config spelling (`[gui] theme`).
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
            Self::HighContrast => "high-contrast",
        }
    }

    /// The inverse of [`ThemeChoice::name`].
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::System, Self::Dark, Self::Light, Self::HighContrast]
            .into_iter()
            .find(|t| t.name() == name)
    }

    /// The concrete theme; `system` is what the desktop reports (dark when unknown).
    pub fn resolve(self, system: Option<SystemTheme>) -> Theme {
        match self {
            Self::Dark => Theme::Dark,
            Self::Light => Theme::Light,
            Self::HighContrast => Theme::HighContrast,
            Self::System => match system {
                Some(SystemTheme::Light) => Theme::Light,
                _ => Theme::Dark,
            },
        }
    }
}

impl Theme {
    pub fn tokens(self) -> Tokens {
        let c = Color32::from_rgb;
        match self {
            // Deep grey, not black.
            Self::Dark => Tokens {
                bg: c(0x20, 0x22, 0x26),
                panel: c(0x2a, 0x2d, 0x32),
                surface: c(0x36, 0x3a, 0x40),
                text: c(0xe8, 0xea, 0xed),
                text_dim: c(0xa0, 0xa6, 0xae),
                border: c(0x4a, 0x4f, 0x57),
                accent: c(0x4d, 0xa3, 0xff),
                on_accent: c(0x0b, 0x14, 0x20),
            },
            Self::Light => Tokens {
                bg: c(0xf4, 0xf5, 0xf7),
                panel: c(0xe9, 0xeb, 0xee),
                surface: c(0xff, 0xff, 0xff),
                text: c(0x1b, 0x1e, 0x23),
                text_dim: c(0x58, 0x5f, 0x69),
                border: c(0xb4, 0xba, 0xc3),
                accent: c(0x00, 0x66, 0xcc),
                on_accent: c(0xff, 0xff, 0xff),
            },
            Self::HighContrast => Tokens {
                bg: c(0x00, 0x00, 0x00),
                panel: c(0x10, 0x10, 0x10),
                surface: c(0x1c, 0x1c, 0x1c),
                text: c(0xff, 0xff, 0xff),
                text_dim: c(0xe0, 0xe0, 0xe0),
                border: c(0xff, 0xff, 0xff),
                accent: c(0xff, 0xd7, 0x00),
                on_accent: c(0x00, 0x00, 0x00),
            },
        }
    }

    fn base(self) -> SystemTheme {
        match self {
            Self::Light => SystemTheme::Light,
            _ => SystemTheme::Dark,
        }
    }

    /// Installs the theme's visuals and the 44 px control size on `ctx`.
    pub fn apply(self, ctx: &egui::Context) {
        let t = self.tokens();
        let mut v = match self {
            Self::Light => egui::Visuals::light(),
            _ => egui::Visuals::dark(),
        };
        v.panel_fill = t.panel;
        v.window_fill = t.surface;
        v.extreme_bg_color = t.bg;
        v.faint_bg_color = t.surface;
        v.override_text_color = Some(t.text);
        v.hyperlink_color = t.accent;
        v.selection.bg_fill = t.accent;
        v.selection.stroke.color = t.on_accent;
        let stroke_w = if self == Self::HighContrast { 2.0 } else { 1.0 };
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
        ] {
            w.bg_stroke = egui::Stroke::new(stroke_w, t.border);
        }
        v.widgets.inactive.weak_bg_fill = t.surface;
        v.widgets.inactive.bg_fill = t.surface;
        v.widgets.hovered.weak_bg_fill = t.border;
        v.widgets.active.weak_bg_fill = t.accent;
        ctx.set_visuals_of(self.base(), v);
        ctx.style_mut_of(self.base(), |s| {
            s.spacing.interact_size = egui::vec2(MIN_CONTROL, MIN_CONTROL);
            // SPEC-GUI-030 AC4: no hover or fade animations (only the playhead and the trainer
            // progress move, and those are drawn per frame, not animated by egui).
            s.animation_time = 0.0;
        });
        ctx.set_theme(self.base());
    }
}

/// Clamps a UI scale to 75 to 200 %.
pub fn clamp_scale(scale: f32) -> f32 {
    scale.clamp(*SCALE_RANGE.start(), *SCALE_RANGE.end())
}

/// A primary button that is never smaller than [`MIN_CONTROL`].
pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(text).min_size(egui::Vec2::splat(MIN_CONTROL)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_choice_follows_desktop() {
        assert_eq!(
            ThemeChoice::System.resolve(Some(SystemTheme::Light)),
            Theme::Light
        );
        assert_eq!(
            ThemeChoice::System.resolve(Some(SystemTheme::Dark)),
            Theme::Dark
        );
        assert_eq!(ThemeChoice::System.resolve(None), Theme::Dark);
        assert_eq!(
            ThemeChoice::HighContrast.resolve(Some(SystemTheme::Light)),
            Theme::HighContrast
        );
    }

    #[test]
    fn dark_is_deep_grey_not_black() {
        let bg = Theme::Dark.tokens().bg;
        assert!(bg.r() > 0x10 && bg.r() < 0x40);
    }

    #[test]
    fn no_widget_animations() {
        let ctx = egui::Context::default();
        for t in [Theme::Light, Theme::Dark, Theme::HighContrast] {
            t.apply(&ctx);
            assert_eq!(ctx.style_of(t.base()).animation_time, 0.0, "{t:?}");
        }
    }

    #[test]
    fn scale_is_clamped() {
        assert_eq!(clamp_scale(0.1), 0.75);
        assert_eq!(clamp_scale(5.0), 2.0);
        assert_eq!(clamp_scale(1.25), 1.25);
    }
}
