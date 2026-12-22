// SPDX-License-Identifier: GPL-3.0-or-later
// Q16 (SPEC-GUI-031): the accessibility tree of the whole shell, read through `QAccessible`
// (the tree an AT-SPI bridge publishes). Run from a temp dir next to a generated `song.wav`
// (12 s); see tests/gui-qt/a11y.rs.
import QtQuick
import QtTest
import org.lento.app
import org.lento.a11y

TestCase {
    id: tc
    name: "a11y"
    visible: true
    width: 1280
    height: 720
    when: windowShown

    PlayerModel {
        id: model
    }
    QtObject {
        objectName: "lentoActions"
        function trigger(name) { Actions.trigger(name) }
    }
    Timer {
        interval: 16
        repeat: true
        running: true
        onTriggered: model.tick()
    }
    Shell {
        id: shell
        anchors.fill: parent
        player: model
    }

    property bool loaded: false

    function init() {
        if (loaded)
            return
        model.open(Qt.resolvedUrl("song.wav").toString().replace("file://", ""))
        tryVerify(function() { return model.duration > 0 }, 20000)
        model.pause()
        tryVerify(function() { return !model.playing }, 5000)
        model.setLoop(2, 6)
        model.setLoopOn(true)
        model.seek(3.3)
        model.addMarkerAtPlayhead()
        tryVerify(function() { return model.loopA === 2 }, 5000)
        wait(500)
        loaded = true
    }

    function nodes() {
        return A11yProbe.tree(tc.Window.window)
    }
    function named(list, name) {
        return list.filter(n => n.name === name)
    }

    // AC1: no focusable control without a name or role.
    function test_every_focusable_control_is_named() {
        const list = nodes()
        verify(list.length > 20, "the tree has " + list.length + " nodes")
        // Qt's own scroll bars and the editor inside a spin box or combo box have no name of
        // their own: the control around them has (checked in the Tab walk below).
        const bad = list.filter((n, i) => n.focusable && !n.invisible && !n.offscreen
                                && n.role !== "ScrollBar"
                                && !(n.role === "EditableText" && n.name === "" && n.depth > 0
                                     && ["SpinBox", "ComboBox"].includes(list[i - 1].role))
                                && (n.name === "" || n.role === "NoRole" || n.role === "Client"))
        compare(JSON.stringify(bad.map(n => n.role + ":" + n.name)), "[]")
    }

    // AC2: the waveform and its proxies.
    function test_waveform_exposes_playhead_loop_and_markers() {
        const list = nodes()
        const wf = list.filter(n => n.role === "Slider" && n.name === "Waveform" && n.number !== undefined)
        compare(wf.length, 1)
        fuzzyCompare(wf[0].number, 3.3, 0.05)
        compare(named(list, "Playhead 0:03.3").length, 1)
        compare(named(list, "Waveform overview").length, 1)
        compare(named(list, "Loop A 0:02.0").length, 1)
        compare(named(list, "Loop B 0:06.0").length, 1)
        compare(named(list, "Loop A 0:02.0")[0].role, "Button")
        const marker = list.filter(n => n.role === "Button" && n.name.startsWith("marker "))
        compare(marker.length, 1)
        verify(marker[0].name.endsWith("0:03.3"), marker[0].name)
    }

    function test_main_controls_have_names_and_roles() {
        const list = nodes()
        for (const n of ["Transport", "Position and duration"])
            verify(named(list, n).length >= 1, "missing " + n)
        const buttons = list.filter(n => n.role === "Button" && n.name !== "")
        verify(buttons.length >= 5, "buttons: " + buttons.length)
    }

    // AC3: Tab walks the shell in reading order: menu, library, waveform, drawer, transport;
    // every stop is named.
    function test_tab_order_follows_the_layout() {
        tc.Window.window.contentItem.forceActiveFocus()
        const seen = []
        const names = []
        for (let i = 0; i < 80; i++) {
            keyClick(Qt.Key_Tab)
            const f = tc.Window.window.activeFocusItem
            if (!f)
                continue
            const d = A11yProbe.describe(f)
            const where = region(f)
            if (where !== "" && seen[seen.length - 1] !== where)
                seen.push(where)
            names.push(where + ":" + d.role + ":" + d.name)
            if (names.length > 2 && names[0] === names[names.length - 1])
                break
        }
        compare(names.filter(n => n.endsWith(":")).length, 0, "unnamed stops: " + names.join(" | "))
        const order = ["menu", "sidebar", "waveform", "drawer", "transport"]
        const idx = seen.map(s => order.indexOf(s))
        verify(!idx.includes(-1), seen.join(","))
        for (let i = 1; i < idx.length; i++)
            verify(idx[i] > idx[i - 1] || i >= order.length, "order " + seen.join(",") + " via " + names.join(" | "))
    }

    function region(item) {
        for (let p = item; p; p = p.parent) {
            if (p === shell) break
            if (p.objectName === "sidebar") return "sidebar"
            if (p.objectName === "drawer") return "drawer"
            if (p.objectName === "waveArea") return "waveform"
            if (p.toString().indexOf("AppMenuBar") === 0) return "menu"
            if (p.toString().indexOf("Transport") === 0) return "transport"
        }
        return ""
    }
}
