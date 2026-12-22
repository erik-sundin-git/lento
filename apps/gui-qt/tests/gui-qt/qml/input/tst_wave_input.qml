// SPDX-License-Identifier: GPL-3.0-or-later
// Mouse input on the waveform (Q4). Run from a temp dir next to a generated `song.wav` (12 s);
// see tests/gui-qt/wave_input.rs. 800 px wide: the whole song is 0.015 s per px.
import QtQuick
import QtTest
import org.lento.app

TestCase {
    id: tc
    name: "waveinput"
    visible: true
    width: 800
    height: 300
    when: windowShown

    PlayerModel {
        id: player
    }
    Timer {
        interval: 16
        repeat: true
        running: true
        onTriggered: player.tick()
    }
    Waveform {
        id: wf
        anchors.fill: parent
        playerModel: player
    }

    property bool loaded: false

    function init() {
        if (loaded)
            return
        player.open(Qt.resolvedUrl("song.wav").toString().replace("file://", ""))
        tryVerify(function() { return player.duration > 0 }, 20000)
        player.pause()
        tryVerify(function() { return !player.playing }, 5000)
        tryVerify(function() { return wf.model.filled }, 20000)
        loaded = true
    }

    // Detail view origin in this item; x of song time t.
    readonly property real dtop: 50
    function px(t) { return wf.xAt(t) }
    function waitFor(cond) { tryVerify(cond, 5000) }

    function test_1_drag_makes_a_loop_and_turns_looping_on() {
        player.setLoopOn(false)
        mousePress(wf, px(2), dtop + 100)
        mouseMove(wf, px(4), dtop + 100)
        mouseMove(wf, px(6), dtop + 100)
        mouseRelease(wf, px(6), dtop + 100)
        waitFor(function() { return player.loopOn && player.loopA >= 0 })
        fuzzyCompare(player.loopA, 2, 0.1)
        fuzzyCompare(player.loopB, 6, 0.1)
    }

    function test_2_dragging_a_handle_keeps_looping_off() {
        player.setLoopOn(false)
        waitFor(function() { return !player.loopOn })
        // The A tab at the top, not only the 1-2 px line.
        const xa = px(player.loopA)
        mousePress(wf, xa + 10, dtop + 10)
        mouseMove(wf, xa + 30, dtop + 10)
        mouseMove(wf, xa + 60, dtop + 10)
        mouseRelease(wf, xa + 60, dtop + 10)
        waitFor(function() { return player.loopA > 2.5 })
        compare(player.loopOn, false)
        fuzzyCompare(player.loopB, 6, 0.1)
    }

    function test_3_dragging_a_handle_keeps_looping_on() {
        player.setLoopOn(true)
        waitFor(function() { return player.loopOn })
        const xb = px(player.loopB)
        mousePress(wf, xb + 3, dtop + 150) // inside the line's grab band
        mouseMove(wf, xb + 40, dtop + 150)
        mouseRelease(wf, xb + 40, dtop + 150)
        waitFor(function() { return player.loopB > 6.3 })
        compare(player.loopOn, true)
    }

    function test_4_double_click_inside_the_loop_toggles_looping() {
        const mid = px((player.loopA + player.loopB) / 2)
        const was = player.loopOn
        mouseDoubleClickSequence(wf, mid, dtop + 100)
        waitFor(function() { return player.loopOn !== was })
        mouseDoubleClickSequence(wf, mid, dtop + 100)
        waitFor(function() { return player.loopOn === was })
    }

    function test_5_click_seeks() {
        const x = px(10)
        mouseClick(wf, x, dtop + 100)
        waitFor(function() { return Math.abs(player.position - 10) < 0.2 })
    }

    function test_6_wheel_zooms_around_the_pointer() {
        const t = wf.model.timeAt(400)
        const spp = wf.model.secsPerPx
        mouseWheel(wf, 400, dtop + 100, 0, 120)
        verify(wf.model.secsPerPx < spp)
        fuzzyCompare(wf.model.timeAt(400), t, 0.02)
    }

    function test_7_overview_click_jumps() {
        mouseClick(wf, 100, 20) // the strip on top: x 100 of 800 = 1.5 s of 12 s
        waitFor(function() { return Math.abs(player.position - 1.5) < 0.2 })
    }
}
