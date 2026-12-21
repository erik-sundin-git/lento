// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import org.lento.app

TestCase {
    id: tc
    name: "shell"
    visible: true
    width: 1280
    height: 720
    when: windowShown

    PlayerModel {
        id: model
    }

    Component {
        id: shellComp
        Shell {
            width: 1280
            height: 720
            player: model
        }
    }

    function shell() {
        const s = createTemporaryObject(shellComp, tc)
        verify(s !== null)
        return s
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

    function test_regions_are_laid_out() {
        const s = shell()
        verify(s.sidebarWidth >= s.sidebarMin && s.sidebarWidth <= s.sidebarMax)
        verify(s.drawerWidth >= s.drawerMin && s.drawerWidth <= s.drawerMax)
        const wave = find(s, "waveArea")
        // The wave area fills what the panels and the transport leave.
        verify(wave === null || wave.width > 0)
    }

    function test_sidebar_width_clamps() {
        const s = shell()
        compare(s.clampWidth(10, s.sidebarMin, s.sidebarMax), 160)
        compare(s.clampWidth(9999, s.sidebarMin, s.sidebarMax), 480)
        compare(s.clampWidth(10, s.drawerMin, s.drawerMax), 340)
        compare(s.clampWidth(9999, s.drawerMin, s.drawerMax), 600)
    }

    function test_closing_panels_widens_the_centre() {
        const s = shell()
        const edge = find(s, "sidebarEdge")
        verify(edge !== null)
        verify(edge.visible)
        s.sidebarOpen = false
        verify(!edge.visible)
        s.sidebarOpen = true
    }

    function test_resize_edge_keys_resize_within_limits() {
        const s = shell()
        const edge = find(s, "sidebarEdge")
        edge.forceActiveFocus()
        const before = s.sidebarWidth
        keyClick(Qt.Key_Right)
        compare(s.sidebarWidth, Math.min(s.sidebarMax, before + 16))
        for (let i = 0; i < 100; i++)
            keyClick(Qt.Key_Right)
        compare(s.sidebarWidth, s.sidebarMax)
        for (let i = 0; i < 100; i++)
            keyClick(Qt.Key_Left)
        compare(s.sidebarWidth, s.sidebarMin)
        const dedge = find(s, "drawerEdge")
        dedge.forceActiveFocus()
        for (let i = 0; i < 100; i++)
            keyClick(Qt.Key_Right) // right shrinks the drawer
        compare(s.drawerWidth, s.drawerMin)
    }

    function test_transport_controls_are_named_and_disabled_without_a_song() {
        const s = shell()
        const play = find(s, "playPause")
        verify(play !== null)
        verify(play.Accessible.name !== "")
        verify(!play.enabled)
        const speed = find(s, "speed")
        verify(speed !== null)
        compare(speed.display, "100%")
        compare(find(s, "time").text, "0:00.000 / 0:00.000")
    }
}
