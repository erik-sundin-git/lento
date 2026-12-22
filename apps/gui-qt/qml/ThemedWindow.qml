// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// The application window with the theme applied at the root (Q27): the Controls palette and the
// default font come from `LentoStyle`, so every standard control (menu bar, tabs, text fields,
// spin boxes, buttons, popups) follows the theme and the UI scale without per-control styling.
ApplicationWindow {
    font.pixelSize: LentoStyle.fontSize

    palette {
        window: LentoStyle.bg
        windowText: LentoStyle.text
        base: LentoStyle.surface
        alternateBase: LentoStyle.panel
        text: LentoStyle.text
        button: LentoStyle.surface
        buttonText: LentoStyle.text
        brightText: LentoStyle.text
        highlight: LentoStyle.accent
        highlightedText: LentoStyle.onAccent
        placeholderText: LentoStyle.textDim
        toolTipBase: LentoStyle.surface
        toolTipText: LentoStyle.text
        light: LentoStyle.surface
        midlight: LentoStyle.panel
        mid: LentoStyle.border
        dark: LentoStyle.border
        shadow: LentoStyle.bg
        link: LentoStyle.accent
        disabled {
            windowText: LentoStyle.textDim
            text: LentoStyle.textDim
            buttonText: LentoStyle.textDim
            button: LentoStyle.panel
            base: LentoStyle.panel
        }
    }
}
