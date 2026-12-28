// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import org.lento.app

// M7-29: the tokens made from a desktop palette (qt6ct). The tests run without a platform
// theme, so palettes are passed in.
TestCase {
    name: "desktop_palette"

    function pal(window, text, button, highlight, dim) {
        return {
            window: Qt.color(window), windowText: Qt.color(text), button: Qt.color(button),
            alternateBase: Qt.color(window), highlight: Qt.color(highlight),
            highlightedText: Qt.color(window), placeholderText: Qt.color(dim), mid: Qt.color(button)
        }
    }

    function test_tokens_data() {
        return [
            // A Stylix palette: window, base and alternate base are one colour, as are button and mid.
            { tag: "stylix", p: pal("#071e2d", "#bee9ff", "#254964", "#4b95e5", "#6aa3d3") },
            { tag: "light", p: pal("#fafafa", "#383a42", "#e5e5e6", "#4078f2", "#a0a1a7") },
            { tag: "flat grey", p: pal("#777777", "#808080", "#777777", "#7a7a7a", "#777777") },
            { tag: "black", p: pal("#000000", "#111111", "#000000", "#000000", "#000000") }
        ]
    }

    function test_tokens(d) {
        const s = LentoStyle, c = s.fromDesktop(d.p)
        for (const on of [c.bg, c.panel, c.surface]) {
            verify(s.contrast(c.text, on) >= 4.5 || Qt.colorEqual(c.text, "#000000")
                   || Qt.colorEqual(c.text, "#ffffff"), "text " + c.text + " on " + on)
        }
        verify(s.contrast(c.onAccent, c.accent) >= 4.5)
        verify(!Qt.colorEqual(c.panel, c.bg))
        verify(!Qt.colorEqual(c.surface, c.panel))
        verify(!Qt.colorEqual(c.border, c.surface))
        // Every token of the built-in themes is there.
        for (const k in s.palette.dark)
            verify(c[k] !== undefined, k)
    }

    function test_a_readable_palette_is_kept() {
        const c = LentoStyle.fromDesktop(pal("#071e2d", "#bee9ff", "#254964", "#4b95e5", "#6aa3d3"))
        compare(String(c.bg), "#071e2d")
        compare(String(c.surface), "#254964")
        compare(String(c.text), "#bee9ff")
        compare(String(c.accent), "#4b95e5")
        verify(LentoStyle.contrast(c.textDim, c.surface) >= 4.5)
    }

    function test_without_a_platform_theme_nothing_changes() {
        verify(!LentoStyle.config.platformTheme)
        verify(!LentoStyle.followsDesktop)
        verify(LentoStyle.isQtDefault({ highlight: Qt.color("#308cc6") }))
    }
}
