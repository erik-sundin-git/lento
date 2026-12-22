// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.lento.app

// The draggable inner edge of a side panel. `direction` is 1 when dragging right makes the
// panel wider (the sidebar's right edge) and -1 for the drawer's left edge. It asks for a new
// width with `resized(w)` (clamped to minimum..maximum) and says `finished()` when the drag or
// key press is over, so the owner can save it. Arrow keys resize too (16 px, Shift 4 px).
Rectangle {
    id: root

    property real size: 0
    property real minimum: 0
    property real maximum: 1000
    property int direction: 1
    property string label: ""

    signal resized(real w)
    signal finished

    width: 6 * LentoStyle.scale
    color: hover.hovered || drag.active || activeFocus ? LentoStyle.accent : LentoStyle.border
    activeFocusOnTab: true
    // The window key filter leaves the arrow keys to this item while it has focus.
    property bool ownsKeys: true

    Accessible.name: label
    Accessible.role: Accessible.Splitter

    function clampSize(w: real): real {
        return Math.max(minimum, Math.min(maximum, w))
    }

    property real startSize: 0
    property real startX: 0

    HoverHandler {
        id: hover
        cursorShape: Qt.SizeHorCursor
    }

    DragHandler {
        id: drag
        target: null
        xAxis.enabled: true
        yAxis.enabled: false
        cursorShape: Qt.SizeHorCursor
        onActiveChanged: {
            if (active) {
                root.startSize = root.size
                root.startX = centroid.scenePosition.x
            } else {
                root.finished()
            }
        }
        onCentroidChanged: {
            if (active)
                root.resized(root.clampSize(
                    root.startSize + root.direction * (centroid.scenePosition.x - root.startX)))
        }
    }

    Keys.onPressed: event => {
        const d = event.key === Qt.Key_Right ? 1 : event.key === Qt.Key_Left ? -1 : 0
        if (d === 0)
            return
        const stepPx = (event.modifiers & Qt.ShiftModifier) ? 4 : 16
        root.resized(root.clampSize(root.size + root.direction * d * stepPx))
        root.finished()
        event.accepted = true
    }
}
