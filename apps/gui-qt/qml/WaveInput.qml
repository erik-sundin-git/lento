// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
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

    acceptedButtons: Qt.LeftButton
    hoverEnabled: true
    cursorShape: root.pressed || root.wave.grabAt(root.mouseX, root.mouseY) >= 0
                 ? Qt.SizeHorCursor : Qt.ArrowCursor

    onPressed: m => {
        root.player.setDragging(true)
        root.wave.press(m.x, m.y, (m.modifiers & Qt.ShiftModifier) !== 0)
    }
    onPositionChanged: m => {
        if (root.pressed)
            root.wave.drag(m.x)
    }
    onReleased: m => {
        root.wave.release(m.x, (m.modifiers & Qt.ControlModifier) !== 0)
        root.player.setDragging(false)
    }
    onCanceled: {
        root.wave.cancel()
        root.player.setDragging(false)
    }
    onDoubleClicked: m => root.wave.doubleClick(m.x)
    onWheel: w => root.wave.wheel(w.x, w.angleDelta.x, w.angleDelta.y,
                                  (w.modifiers & Qt.ControlModifier) !== 0)

    Connections {
        target: root.wave
        function onGesture(kind: string, a: real, b: real, free: bool) {
            switch (kind) {
            case "seek": root.player.seek(a); break
            case "flagA": root.player.dragFlag(true, a, free); break
            case "flagB": root.player.dragFlag(false, a, free); break
            case "newLoop": root.player.dragLoop(a, b, free); break
            case "extend": root.player.extendLoop(a, free); break
            case "toggleLoop": root.player.setLoopOn(!root.player.loopOn); break
            }
        }
    }
}
