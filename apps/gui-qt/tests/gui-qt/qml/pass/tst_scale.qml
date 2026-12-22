// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtTest
import org.lento.app

// Q27: at the largest UI scale (2.0) nothing in the transport row or the Loops page lies
// beyond its parent's right edge, the menu bar follows `LentoStyle.fontSize`, and the window
// palette carries LentoStyle's tokens (dark theme).
TestCase {
    id: tc
    name: "scale"
    visible: true
    width: 1920
    height: 1000
    when: windowShown

    PlayerModel {
        id: model
    }

    Component {
        id: shellComp
        Shell {
            width: 1920
            height: 1000
            player: model
        }
    }
    Component {
        id: loopsComp
        LoopsPage {
            width: 340 * 2 * 1.2
            height: 1200
            player: model
        }
    }
    Component {
        id: windowComp
        ThemedWindow {
            visible: false
        }
    }

    function init() {
        LentoStyle.uiScale = 2.0
        LentoStyle.theme = "dark"
    }
    function cleanup() {
        LentoStyle.uiScale = 1.0
    }

    function find(item, objectName) {
        if (item.objectName === objectName)
            return item
        for (let i = 0; i < item.children.length; i++) {
            const r = find(item.children[i], objectName)
            if (r)
                return r
        }
        return null
    }

    // Every visible descendant with a size must end at or before `bound`'s right edge.
    function checkInside(item, bound, path) {
        for (let i = 0; i < item.children.length; i++) {
            const c = item.children[i]
            if (!c.visible || c.width <= 0 || c.height <= 0)
                continue
            const p = c.mapToItem(bound, 0, 0)
            verify(p.x >= -0.5 && p.x + c.width <= bound.width + 0.5,
                   path + "/" + c.toString() + " (" + c.objectName + ") x=" + p.x + " w="
                   + c.width + " bound=" + bound.width)
            checkInside(c, bound, path + "/" + c.objectName)
        }
    }

    function test_transport_fits_at_200() {
        const s = createTemporaryObject(shellComp, tc)
        verify(s !== null)
        const t = find(s, "speed").parent.parent
        verify(t !== null)
        let bar = find(s, "playPause")
        while (bar && bar.Accessible.role !== Accessible.ToolBar)
            bar = bar.parent
        verify(bar !== null)
        wait(50)
        checkInside(bar, bar, "transport")
        verify(bar.height >= 44 * 2)
    }

    function test_loops_page_fits_at_200() {
        const page = createTemporaryObject(loopsComp, tc)
        verify(page !== null)
        wait(50)
        checkInside(page, page, "loops")
    }

    function test_menu_bar_uses_style_font() {
        const s = createTemporaryObject(shellComp, tc)
        let menu = null
        for (let i = 0; i < s.children.length; i++)
            if (s.children[i].toString().indexOf("MenuBar") >= 0)
                menu = s.children[i]
        verify(menu !== null)
        compare(menu.font.pixelSize, LentoStyle.fontSize)
    }

    function test_window_palette_has_dark_tokens() {
        const w = createTemporaryObject(windowComp, tc)
        verify(w !== null)
        compare(w.palette.base, LentoStyle.surface)
        compare(w.palette.button, LentoStyle.surface)
        compare(w.palette.window, LentoStyle.bg)
        compare(w.palette.text, LentoStyle.text)
        compare(w.palette.highlight, LentoStyle.accent)
        compare(w.font.pixelSize, LentoStyle.fontSize)
    }
}
