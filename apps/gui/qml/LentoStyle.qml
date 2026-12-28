// SPDX-License-Identifier: GPL-3.0-or-later
// Singleton: xtask lints this file with the `import` category off (a false file-level
// "not declared as singleton" warning; cxx-qt's generated qmldir declares it).
pragma Singleton
import QtQuick
import org.lento.app

// Sizes, spacing, focus ring and colours (SPEC-GUI-030). The palettes are the egui GUI's tokens.
// `theme` and `uiScale` start from `[gui] theme` / `ui_scale`; `system` follows the desktop
// colour scheme (QStyleHints::colorScheme), dark when the desktop does not say. With a Qt
// platform theme that brings its own palette (qt6ct, as Stylix sets it up) `system` takes its
// colours from that palette.
QtObject {
    id: root

    readonly property StyleConfig config: StyleConfig {}

    // `system`, `dark`, `light` or `high-contrast`.
    property string theme: config.theme
    property real uiScale: config.uiScale

    readonly property real scale: Math.max(0.75, Math.min(2.0, uiScale))
    readonly property string resolved: {
        if (theme === "dark" || theme === "light" || theme === "high-contrast")
            return theme
        if (followsDesktop)
            return luminance(desktop.window) < luminance(desktop.windowText) ? "dark" : "light"
        return Application.styleHints.colorScheme === Qt.Light ? "light" : "dark"
    }
    // The application palette, not the window's (`ThemedWindow` sets that one from the tokens).
    readonly property SystemPalette desktop: SystemPalette {}
    readonly property bool followsDesktop: theme !== "dark" && theme !== "light"
        && theme !== "high-contrast" && config.platformTheme && !isQtDefault(desktop)

    readonly property bool dark: resolved !== "light"
    readonly property bool highContrast: resolved === "high-contrast"

    // Sizes (logical px, scaled). Primary controls are at least 44 px (SPEC-GUI-030 AC3).
    readonly property real minControl: 44 * scale
    readonly property real spacing: 8 * scale
    readonly property real radius: 4 * scale
    readonly property real fontSize: 14 * scale
    readonly property real focusRingWidth: (highContrast ? 3 : 2) * scale
    readonly property real focusRingOffset: 2 * scale
    readonly property real waveLineWidth: (highContrast ? 2 : 1) * scale

    // Stage mode (SPEC-GUI-003): transport targets of at least 64 px, numerals of 32 to 72 px.
    readonly property real stageControl: 88 * scale
    readonly property real stageNumeral: Math.max(32, Math.min(72, 64 * scale))
    readonly property real stageLabel: Math.max(24, Math.min(48, 32 * scale))

    // Colour tokens of the resolved theme.
    readonly property var palette: ({
        "dark": {
            bg: "#202226", panel: "#2a2d32", surface: "#363a40", text: "#e8eaed",
            textDim: "#a0a6ae", border: "#4a4f57", accent: "#4da3ff", onAccent: "#0b1420",
            waveFill: "#4a7fb5", playhead: "#ffffff", loopFill: "#334da3ff"
        },
        "light": {
            bg: "#f4f5f7", panel: "#e9ebee", surface: "#ffffff", text: "#1b1e23",
            textDim: "#585f69", border: "#b4bac3", accent: "#0066cc", onAccent: "#ffffff",
            waveFill: "#5b8dc4", playhead: "#1b1e23", loopFill: "#330066cc"
        },
        "high-contrast": {
            bg: "#000000", panel: "#101010", surface: "#1c1c1c", text: "#ffffff",
            textDim: "#e0e0e0", border: "#ffffff", accent: "#ffd700", onAccent: "#000000",
            waveFill: "#ffffff", playhead: "#ffd700", loopFill: "#66ffd700"
        }
    })
    readonly property var colors: followsDesktop ? fromDesktop(desktop) : palette[resolved]

    // Qt's built-in palette: the platform theme has no colours of its own or did not load.
    function isQtDefault(p: var): bool {
        return Qt.colorEqual(p.highlight, "#308cc6")
    }

    // WCAG relative luminance and contrast ratio.
    function luminance(c: color): real {
        const f = v => v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4)
        return 0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }
    function contrast(a: color, b: color): real {
        const x = luminance(a), y = luminance(b)
        return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
    }
    function mix(a: color, b: color, t: real): color {
        return Qt.rgba(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, 1)
    }
    // `c` moved towards `to` until it has the contrast `min` on every colour in `on`.
    function readable(c: color, to: color, on: var, min: real): color {
        for (let t = 0; t < 1; t += 0.1) {
            const m = mix(c, to, t)
            if (on.every(b => contrast(m, b) >= min))
                return m
        }
        return to
    }

    // The tokens from a desktop palette `p`. Such palettes often use one colour for several
    // roles and do not promise contrast, so missing steps are mixed and text is kept readable.
    function fromDesktop(p: var): var {
        const bg = p.window
        const ink = contrast("#ffffff", bg) > contrast("#000000", bg) ? "#ffffff" : "#000000"
        const surface = contrast(p.button, bg) >= 1.1 ? p.button : mix(bg, ink, 0.12)
        const panel = contrast(p.alternateBase, bg) >= 1.05 && contrast(p.alternateBase, surface) >= 1.05
                    ? p.alternateBase : mix(bg, surface, 0.4)
        const on = [bg, panel, surface]
        const text = readable(p.windowText, ink, on, 4.5)
        const accent = readable(p.highlight, text, [bg, panel], 3)
        const inkOnAccent = contrast("#ffffff", accent) > contrast("#000000", accent) ? "#ffffff" : "#000000"
        return {
            bg: bg, panel: panel, surface: surface, text: text,
            textDim: readable(p.placeholderText, text, on, 4.5),
            border: contrast(p.mid, surface) >= 1.5 && contrast(p.mid, panel) >= 1.5
                    ? p.mid : mix(surface, text, 0.3),
            accent: accent,
            onAccent: readable(p.highlightedText, inkOnAccent, [accent], 4.5),
            waveFill: mix(accent, bg, 0.3), playhead: text,
            loopFill: Qt.rgba(accent.r, accent.g, accent.b, 0.2)
        }
    }

    readonly property color bg: colors.bg
    readonly property color panel: colors.panel
    readonly property color surface: colors.surface
    readonly property color text: colors.text
    readonly property color textDim: colors.textDim
    readonly property color border: colors.border
    readonly property color accent: colors.accent
    readonly property color onAccent: colors.onAccent
    readonly property color focusRing: colors.accent
    readonly property color waveFill: colors.waveFill
    readonly property color waveEdge: colors.accent
    readonly property color playhead: colors.playhead
    readonly property color loopFill: colors.loopFill
}
