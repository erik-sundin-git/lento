// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// Pointer input for the detail waveform (SPEC-GUI-002 AC3, SPEC-GUI-010). QML only forwards:
// `WaveModel` (Rust) classifies the gesture (flag grab, click, drag, extend) and answers with
// `gesture` signals; those go to `PlayerModel`, which edits the loop through control's mouse
// methods. The wheel scrolls, Ctrl+wheel zooms around the pointer. A drag is only previewed
// (`wave.previewA/B`); the loop changes on release.
MouseArea {
    id: root

    required property WaveModel wave
    required property PlayerModel player

    // The marker a context menu or rename acts on.
    property string menuMarker: ""
    signal renameRequested(string id)

    // Snapping is 8 px of the current zoom (SPEC-GUI-010 AC5); Ctrl (free) turns it off.
    function snapped(t: real, free: bool): real {
        return free ? t : root.player.snapEdge(t, 8 * root.wave.secsPerPx)
    }

    acceptedButtons: Qt.LeftButton | Qt.RightButton
    hoverEnabled: true
    cursorShape: (root.pressed && !alt) || root.wave.grabAt(root.mouseX, root.mouseY) >= 0
                 || root.wave.markerAt(root.mouseX, root.mouseY) !== ""
                 ? Qt.SizeHorCursor : (root.pressed ? Qt.ClosedHandCursor : Qt.ArrowCursor)
    property bool alt: false

    onPressed: m => {
        if (m.button === Qt.RightButton) {
            root.menuMarker = root.wave.markerAt(m.x, m.y)
            if (root.menuMarker !== "")
                markerMenu.popup()
            return
        }
        root.alt = (m.modifiers & Qt.AltModifier) !== 0
        root.player.setDragging(true)
        root.wave.press(m.x, m.y, (m.modifiers & Qt.ShiftModifier) !== 0, root.alt)
    }
    onPositionChanged: m => {
        if (root.pressed && (m.buttons & Qt.LeftButton))
            root.wave.drag(m.x)
    }
    onReleased: m => {
        if (m.button !== Qt.LeftButton)
            return
        root.wave.release(m.x, (m.modifiers & Qt.ControlModifier) !== 0)
        root.player.setDragging(false)
        root.alt = false
    }
    onCanceled: {
        root.wave.cancel()
        root.player.setDragging(false)
        root.alt = false
    }
    onDoubleClicked: m => root.wave.doubleClick(m.x)
    onWheel: w => root.wave.wheel(w.x, w.angleDelta.x, w.angleDelta.y,
                                  (w.modifiers & Qt.ControlModifier) !== 0)

    Connections {
        target: root.wave
        function onGesture(kind: string, a: real, b: real, free: bool) {
            switch (kind) {
            case "seek": root.player.seek(a); break
            case "flagA": root.player.dragFlag(true, root.snapped(a, free), free); break
            case "flagB": root.player.dragFlag(false, root.snapped(a, free), free); break
            case "newLoop": root.player.dragLoop(root.snapped(a, free), root.snapped(b, free), free); break
            case "extend": root.player.extendLoop(root.snapped(a, free), free); break
            case "toggleLoop": root.player.setLoopOn(!root.player.loopOn); break
            }
        }
    }

    Connections {
        target: root.wave
        function onMarkerMoved(id: string, t: real) { root.player.moveMarker(id, t) }
        function onMarkerRenameRequested(id: string) { root.renameRequested(id) }
    }

    Menu {
        id: markerMenu
        MenuItem {
            text: Tr.t("loops-rename")
            onTriggered: root.renameRequested(root.menuMarker)
        }
        MenuItem {
            text: Tr.t("loops-marker-delete")
            onTriggered: root.player.deleteMarker(root.menuMarker)
        }
    }
}
