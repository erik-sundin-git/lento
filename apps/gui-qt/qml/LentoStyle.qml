// SPDX-License-Identifier: GPL-3.0-or-later
// Singleton: xtask lints this file with the `import` category off (a false file-level
// "not declared as singleton" warning; cxx-qt's generated qmldir declares it).
pragma Singleton
import QtQuick
import org.lento.app

// Sizes, spacing, focus ring and colours (SPEC-GUI-030). The palettes are the egui GUI's tokens.
// `theme` and `uiScale` start from `[gui] theme` / `ui_scale`; `system` follows the desktop
// colour scheme (QStyleHints::colorScheme), dark when the desktop does not say.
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
        return Application.styleHints.colorScheme === Qt.Light ? "light" : "dark"
    }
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
    readonly property var colors: palette[resolved]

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
