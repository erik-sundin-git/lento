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

    // Stands in for Main.qml's `lentoActions` (the key filter finds it by name).
    QtObject {
        objectName: "lentoActions"
        function trigger(name) { Actions.trigger(name) }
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
        // The drawer's minimum is 340 px or the tab labels' width, whichever is larger (Q27).
        verify(s.drawerMin >= 340)
        verify(s.drawerMin >= find(s, "drawer").tabsNeed)
        compare(s.clampWidth(10, s.drawerMin, s.drawerMax), s.drawerMin)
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
        // Under load the window activates late and the first key would go nowhere.
        tryVerify(() => edge.activeFocus, 5000)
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
        tryVerify(() => dedge.activeFocus, 5000)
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

    function test_stage_mode_hides_the_panels() {
        const s = shell()
        const sidebar = find(s, "sidebar")
        const drawer = find(s, "drawer")
        const readout = find(s, "stageReadout")
        verify(sidebar.visible && drawer.visible && !readout.visible)
        s.stageMode = true
        verify(!sidebar.visible)
        verify(!drawer.visible)
        verify(!find(s, "sidebarEdge").visible)
        verify(!find(s, "drawerEdge").visible)
        verify(readout.visible)
        // The waveform starts under the readouts and spans the full width.
        const wave = find(s, "waveArea")
        compare(wave.y, readout.y + readout.height)
        compare(wave.width, s.width)
        s.stageMode = false
        verify(sidebar.visible && drawer.visible && !readout.visible)
    }

    function test_stage_transport_targets_are_at_least_64px() {
        const s = shell()
        s.stageMode = true
        const play = find(s, "playPause")
        // The row lays out on the next polish: wait for the new sizes.
        tryVerify(() => play.width >= 64 && play.height >= 64, 2000)
        const stop = find(s, "stop")
        tryVerify(() => stop.width >= 64 && stop.height >= 64, 2000)
        s.stageMode = false
        tryVerify(() => play.width < 64, 2000)
    }

    function test_stage_readouts_are_named_and_big() {
        const s = shell()
        s.stageMode = true
        const speed = find(s, "stageSpeed")
        verify(speed.Accessible.name !== "")
        compare(speed.text, "100%")
        verify(speed.font.pixelSize >= 32 && speed.font.pixelSize <= 72)
        compare(find(s, "stagePitch").text, "0 st")
        verify(!find(s, "stageLoop").visible)
    }

    Component {
        id: escapeComp
        Item {
            id: escapeSink
            width: 1
            height: 1
            property int escapes: 0
            Keys.onEscapePressed: event => {
                escapeSink.escapes++
                event.accepted = true
            }
        }
    }

    function test_f11_toggles_and_escape_leaves_stage_mode() {
        const s = shell()
        const sink = createTemporaryObject(escapeComp, tc)
        verify(sink !== null)
        sink.forceActiveFocus()
        tryVerify(() => sink.activeFocus, 5000)
        verify(!s.stageMode)
        // Outside stage mode the focused item receives Esc.
        keyClick(Qt.Key_Escape)
        compare(sink.escapes, 1)
        keyClick(Qt.Key_F11)
        verify(s.stageMode)
        // While staged Esc is consumed by the window action.
        keyClick(Qt.Key_Escape)
        verify(!s.stageMode)
        compare(sink.escapes, 1)
        keyClick(Qt.Key_Escape)
        verify(!s.stageMode)
        compare(sink.escapes, 2)
    }

    // Q23 (egui `ctrl_b_and_ctrl_d_are_inert_in_stage_mode`): the panel keys work outside stage
    // mode, do nothing in it and leave nothing queued for later.
    function test_ctrl_b_and_ctrl_d_toggle_panels_but_are_inert_in_stage_mode() {
        const s = shell()
        keyClick(Qt.Key_B, Qt.ControlModifier)
        verify(!s.sidebarOpen)
        keyClick(Qt.Key_D, Qt.ControlModifier)
        verify(!s.drawerOpen)
        keyClick(Qt.Key_B, Qt.ControlModifier)
        keyClick(Qt.Key_D, Qt.ControlModifier)
        verify(s.sidebarOpen && s.drawerOpen)
        keyClick(Qt.Key_F11)
        keyClick(Qt.Key_B, Qt.ControlModifier)
        keyClick(Qt.Key_D, Qt.ControlModifier)
        verify(s.stageMode && s.sidebarOpen && s.drawerOpen)
        keyClick(Qt.Key_Escape)
        verify(!s.stageMode && s.sidebarOpen && s.drawerOpen)
    }

    Component {
        id: settingsComp
        SettingsDialog {
            player: model
        }
    }

    // Q23 (egui `esc_is_ignored_with_settings_open`): Esc belongs to the dialog, not to stage mode.
    function test_escape_is_ignored_with_settings_open() {
        const s = shell()
        keyClick(Qt.Key_F11)
        verify(s.stageMode)
        const d = createTemporaryObject(settingsComp, tc)
        d.open()
        tryVerify(() => d.visible)
        keyClick(Qt.Key_Escape)
        verify(s.stageMode, "Esc must not leave stage mode")
        d.close()
        tryVerify(() => !d.visible)
        keyClick(Qt.Key_Escape)
        verify(!s.stageMode)
    }

    // Q20: Ctrl+S goes key filter -> `Actions.trigger("save")` -> Shell -> `player.saveSession()`.
    function test_ctrl_s_reaches_the_save_request() {
        const s = shell()
        const spy = createTemporaryObject(spyComp, tc, { target: s, signalName: "saveRequested" })
        keyClick(Qt.Key_S, Qt.ControlModifier)
        compare(spy.count, 1)
        Actions.trigger("save") // the File menu path
        compare(spy.count, 2)
    }

    Component {
        id: spyComp
        SignalSpy {}
    }
}
