// SPDX-License-Identifier: GPL-3.0-or-later
// Q8 in QML: markers in the waveform (click seeks, drag moves, double-click renames), snapping
// on a drag, Alt+drag pan, `setDragging` while a gesture runs, the "Loops & markers" page's
// actions and the Edit menu. Run from a temp dir next to a generated `song.wav` (12 s);
// see tests/gui-qt/loops.rs. 800 px wide: 0.015 s per px when the whole song is shown.
import QtQuick
import QtQuick.Controls
import QtTest
import org.lento.app

TestCase {
    id: tc
    name: "loops"
    visible: true
    width: 800
    height: 700
    when: windowShown

    readonly property PlayerModel pm: player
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
        x: 0
        y: 0
        width: 800
        height: 300
        playerModel: player
    }
    LoopsPage {
        id: page
        x: 0
        y: 300
        width: 800
        height: 400
        player: tc.pm
    }
    Component {
        id: barComp
        AppMenuBar {
            player: tc.pm
        }
    }

    property bool loaded: false
    readonly property real dtop: 46
    readonly property real strip: 300 - 13 // y of the diamonds
    function px(t) { return wf.xAt(t) }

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

    function markerTimes() { return wf.markers.map(m => m.t) }
    function find(item, name) {
        if (item.objectName === name)
            return item
        for (let i = 0; i < item.children.length; i++) {
            const r = find(item.children[i], name)
            if (r)
                return r
        }
        return null
    }
    function findAll(item, name, out) {
        if (item.objectName === name)
            out.push(item)
        for (let i = 0; i < item.children.length; i++)
            findAll(item.children[i], name, out)
        return out
    }

    function test_1_add_marker_from_the_page_and_the_edit_menu() {
        player.seek(3)
        tryVerify(function() { return Math.abs(player.position - 3) < 0.2 })
        mouseClick(find(page, "addMarker"))
        tryVerify(function() { return wf.markers.length === 1 })
        verify(Math.abs(wf.markers[0].t - 3) < 0.3)
        compare(page.markerRows.length, 1)
        player.seek(9)
        tryVerify(function() { return Math.abs(player.position - 9) < 0.2 })
        const bar = createTemporaryObject(barComp, tc)
        const edit = bar.menuAt(2)
        edit.itemAt(3).triggered() // Add marker
        tryVerify(function() { return wf.markers.length === 2 })
        edit.itemAt(4).triggered() // Delete marker (nearest the playhead)
        tryVerify(function() { return wf.markers.length === 1 })
    }

    function test_2_edit_menu_set_a_and_b_use_the_playhead() {
        const bar = createTemporaryObject(barComp, tc)
        const edit = bar.menuAt(2)
        player.seek(1)
        tryVerify(function() { return Math.abs(player.position - 1) < 0.2 })
        edit.itemAt(0).triggered()
        player.seek(5)
        tryVerify(function() { return Math.abs(player.position - 5) < 0.2 })
        edit.itemAt(1).triggered()
        tryVerify(function() { return player.loopA >= 0 && player.loopB > player.loopA })
        fuzzyCompare(player.loopA, 1, 0.3)
        fuzzyCompare(player.loopB, 5, 0.3)
    }

    function test_3_clicking_a_marker_seeks_to_it() {
        wf.model.zoomToSong()
        const t = wf.markers[0].t
        mouseClick(wf, px(t) + 3, tc.strip)
        tryVerify(function() { return Math.abs(player.position - t) < 0.05 })
    }

    function test_4_dragging_a_marker_moves_it_after_the_release() {
        const t = wf.markers[0].t
        mousePress(wf, px(t), tc.strip)
        mouseMove(wf, px(t) + 40, tc.strip)
        mouseMove(wf, px(t) + 80, tc.strip)
        verify(wf.markers[0].t > t + 0.5, "the preview follows the pointer")
        verify(page.markerRows[0].t < t + 0.01, "the session is unchanged until the release")
        mouseRelease(wf, px(t) + 80, tc.strip)
        tryVerify(function() { return page.markerRows[0].t > t + 0.5 })
        fuzzyCompare(page.markerRows[0].t, t + 80 * wf.model.secsPerPx, 0.1)
    }

    function test_5_double_click_on_a_marker_opens_the_rename_dialog() {
        const t = wf.markers[0].t
        mouseDoubleClickSequence(wf, px(t), tc.strip)
        let dlg = null
        for (const d of wf.data)
            if (d.objectName === "renameMarker")
                dlg = d
        verify(dlg !== null)
        tryVerify(function() { return dlg.visible })
        dlg.close()
    }

    function test_6_page_renames_and_jumps_and_deletes_a_marker() {
        const name = find(page, "markerRowName")
        verify(name !== null)
        name.text = "Verse"
        name.editingFinished()
        tryVerify(function() { return wf.markers[0].label === "Verse" })
        const jump = find(page, "jumpMarker")
        player.seek(0)
        tryVerify(function() { return player.position < 0.3 })
        mouseClick(jump)
        tryVerify(function() { return Math.abs(player.position - wf.markers[0].t) < 0.1 })
        mouseClick(find(page, "deleteMarker"))
        tryVerify(function() { return wf.markers.length === 0 })
        compare(page.markerRows.length, 0)
    }

    function test_7_page_saves_renames_recalls_and_deletes_a_loop() {
        player.setLoop(2, 4)
        tryVerify(function() { return player.loopA === 2 })
        const field = find(page, "loopName")
        field.text = "Riff"
        mouseClick(find(page, "saveLoop"))
        tryVerify(function() { return page.loopRows.length === 1 })
        compare(page.loopRows[0].name, "Riff")
        const rn = find(page, "loopRowName")
        rn.text = "Riff 2"
        rn.editingFinished()
        tryVerify(function() { return page.loopRows[0].name === "Riff 2" })
        const a = find(page, "loopRowA")
        a.text = "0:03"
        a.editingFinished()
        tryVerify(function() { return page.loopRows[0].a === 3 })
        player.setLoop(6, 7)
        tryVerify(function() { return player.loopA === 6 })
        mouseClick(find(page, "recallLoop"))
        tryVerify(function() { return player.loopA === 3 && player.loopB === 4 })
        mouseClick(find(page, "deleteLoop"))
        tryVerify(function() { return page.loopRows.length === 0 })
    }

    function test_8_a_dragged_loop_edge_snaps_to_a_marker_unless_ctrl_is_held() {
        wf.model.zoomToSong()
        player.seek(3)
        tryVerify(function() { return Math.abs(player.position - 3) < 0.2 })
        player.addMarkerAtPlayhead()
        tryVerify(function() { return wf.markers.length === 1 })
        const m = wf.markers[0].t
        // 4 px (0.06 s) past the marker: inside the 8 px band, so it snaps.
        mousePress(wf, px(8), tc.dtop + 100)
        mouseMove(wf, px(m) + 40, tc.dtop + 100)
        mouseMove(wf, px(m) + 4, tc.dtop + 100)
        mouseRelease(wf, px(m) + 4, tc.dtop + 100)
        tryVerify(function() { return player.loopB > 0 && Math.abs(player.loopA - m) < 1e-6 || Math.abs(player.loopB - m) < 1e-6 })
        // Ctrl: free.
        mousePress(wf, px(9), tc.dtop + 100)
        mouseMove(wf, px(m) + 40, tc.dtop + 100)
        mouseMove(wf, px(m) + 4, tc.dtop + 100)
        mouseRelease(wf, px(m) + 4, tc.dtop + 100, Qt.LeftButton, Qt.ControlModifier)
        tryVerify(function() { return Math.abs(player.loopA - 9) < 0.2 || Math.abs(player.loopB - 9) < 0.2 })
        verify(Math.abs(player.loopA - m) > 1e-3 && Math.abs(player.loopB - m) > 1e-3)
        player.deleteMarkerAtPlayhead()
    }

    function test_9_alt_drag_pans_without_touching_the_loop_or_the_playhead() {
        // A running playhead would move between the two reads below.
        player.pause()
        tryVerify(function() { return !player.playing })
        wf.model.zoomAt(400, 0.25)
        const s = wf.model.viewStart
        const a = player.loopA
        const b = player.loopB
        const pos = player.position
        mousePress(wf, 400, tc.dtop + 100, Qt.LeftButton, Qt.AltModifier)
        mouseMove(wf, 450, tc.dtop + 100)
        mouseMove(wf, 520, tc.dtop + 100)
        mouseRelease(wf, 520, tc.dtop + 100, Qt.LeftButton, Qt.AltModifier)
        verify(wf.model.viewStart < s, "dragging right scrolls earlier")
        compare(player.loopA, a)
        compare(player.loopB, b)
        wait(100)
        compare(player.position, pos)
    }

    function test_10_set_dragging_drives_frames_for_the_length_of_a_gesture() {
        player.pause()
        tryVerify(function() { return !player.frameDriven })
        mousePress(wf, 300, tc.dtop + 100)
        tryVerify(function() { return player.frameDriven })
        mouseRelease(wf, 300, tc.dtop + 100)
        tryVerify(function() { return !player.frameDriven })
    }

    // Q23 (egui `ctrl_z_and_ctrl_shift_z_undo_and_redo`): the keys undo and redo the loop edges.
    function test_zz1_ctrl_z_and_ctrl_shift_z_undo_and_redo_the_loop() {
        player.setLoop(1, 5)
        tryVerify(function() { return Math.abs(player.loopA - 1) < 0.05 && Math.abs(player.loopB - 5) < 0.05 })
        player.setLoop(2, 6)
        tryVerify(function() { return Math.abs(player.loopA - 2) < 0.05 && Math.abs(player.loopB - 6) < 0.05 })
        tc.forceActiveFocus()
        keyClick(Qt.Key_Z, Qt.ControlModifier)
        tryVerify(function() { return Math.abs(player.loopA - 1) < 0.05 && Math.abs(player.loopB - 5) < 0.05 })
        keyClick(Qt.Key_Z, Qt.ControlModifier | Qt.ShiftModifier)
        tryVerify(function() { return Math.abs(player.loopA - 2) < 0.05 && Math.abs(player.loopB - 6) < 0.05 })
    }

    Component {
        id: stageComp
        StageReadout {
            width: 800
            height: 100
            player: tc.pm
        }
    }

    // Q23 (egui `the_loop_name_is_shown_in_stage_mode`): the active loop's name is in the readout.
    function test_zz2_the_active_loop_name_is_in_the_stage_readout() {
        player.setLoop(3, 7)
        tryVerify(function() { return Math.abs(player.loopA - 3) < 0.05 })
        player.saveLoop("Verse solo")
        const r = createTemporaryObject(stageComp, tc)
        const label = find(r, "stageLoop")
        tryVerify(function() { return label.visible && label.text === "Verse solo" })
    }
}
