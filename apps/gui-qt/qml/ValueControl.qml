// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// A numeric control for speed and pitch (SPEC-GUI-011): minus and plus buttons, arrow keys and
// wheel (Shift = fine step), double-click to reset, typed entry. A value away from its default
// shows an accent ring and a text badge. The control never changes `value` itself: it asks
// with `requested(v)` (clamped to from..to, rounded to `decimals`) and the owner sets `value`.
RowLayout {
    id: root

    // The name used by the accessible labels ("Speed").
    property string name: ""
    property real value: 0
    property real from: 0
    property real to: 100
    property real step: 1
    property real fineStep: step
    property real defaultValue: 0
    property int decimals: 0
    // Appended to the number when shown ("%", " st"); stripped when typed.
    property string suffix: ""
    property bool showSign: false
    // Shown while the value differs from the default.
    property string badge: ""
    // A typed trailing `x` multiplies by this (speed: 100, `0.75x` is 75 %); 0 = not accepted.
    property real xFactor: 0

    // Q24: a value that can be absent (BPM without a grid): shown as `--` at or below 0, not
    // stepped from there, and reset asks with `cleared()` instead of a value.
    property bool optional: false

    readonly property bool isDefault: Math.abs(value - defaultValue) < Math.pow(10, -decimals) / 2
    readonly property string display: format(value)

    signal requested(real v)
    signal cleared()

    spacing: LentoStyle.spacing

    function clamp(v: real): real {
        const k = Math.pow(10, decimals)
        return Math.round(Math.max(from, Math.min(to, v)) * k) / k
    }

    function format(v: real): string {
        if (optional && v <= 0)
            return "--"
        const s = v.toFixed(decimals)
        return (showSign && v > 0 ? "+" : "") + s + suffix
    }

    // One step up (`dir` 1) or down (-1); `fine` uses `fineStep`.
    function stepBy(dir: int, fine: bool): void {
        if (optional && value <= 0)
            return
        requested(clamp(value + dir * (fine ? fineStep : step)))
    }

    function reset(): void {
        if (optional) {
            cleared()
            return
        }
        requested(clamp(defaultValue))
    }

    // Typed entry: `75`, `75%`, `+3 st`, `0.75x`. Returns false for text that is not a number.
    function commitText(text: string): bool {
        let t = text.trim().toLowerCase()
        let mult = 1
        if (xFactor !== 0 && t.endsWith("x")) {
            mult = xFactor
            t = t.slice(0, -1)
        }
        if (suffix.trim() !== "" && t.endsWith(suffix.trim().toLowerCase()))
            t = t.slice(0, t.length - suffix.trim().length)
        const m = /^[+-]?\d+([.,]\d+)?$/.exec(t.trim())
        if (!m)
            return false
        requested(clamp(parseFloat(t.replace(",", ".")) * mult))
        return true
    }

    Button {
        text: "−"
        font.pixelSize: LentoStyle.fontSize * 1.2
        Layout.preferredWidth: LentoStyle.minControl
        Layout.preferredHeight: LentoStyle.minControl
        Accessible.name: Tr.t("value-down", { name: root.name })
        Accessible.role: Accessible.Button
        onClicked: root.stepBy(-1, false)
    }

    TextField {
        id: field
        Layout.preferredWidth: 96 * LentoStyle.scale
        Layout.preferredHeight: LentoStyle.minControl
        horizontalAlignment: TextInput.AlignHCenter
        font.pixelSize: LentoStyle.fontSize
        color: LentoStyle.text
        text: root.display
        selectByMouse: true
        Accessible.name: Tr.t("value-value", { name: root.name })
        Accessible.role: Accessible.EditableText

        background: Rectangle {
            radius: LentoStyle.radius
            color: LentoStyle.surface
            border.width: root.isDefault ? 1 : LentoStyle.focusRingWidth
            border.color: root.isDefault ? LentoStyle.border : LentoStyle.accent
        }

        onAccepted: {
            root.commitText(text)
            text = Qt.binding(() => root.display)
            focus = false
        }
        onActiveFocusChanged: {
            if (!activeFocus)
                text = Qt.binding(() => root.display)
        }

        Keys.onUpPressed: event => root.stepBy(1, event.modifiers & Qt.ShiftModifier)
        Keys.onDownPressed: event => root.stepBy(-1, event.modifiers & Qt.ShiftModifier)

        WheelHandler {
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            onWheel: event => root.stepBy(event.angleDelta.y > 0 ? 1 : -1,
                                          event.modifiers & Qt.ShiftModifier)
        }
        TapHandler {
            acceptedButtons: Qt.LeftButton
            onDoubleTapped: root.reset()
        }
    }

    Button {
        text: "+"
        font.pixelSize: LentoStyle.fontSize * 1.2
        Layout.preferredWidth: LentoStyle.minControl
        Layout.preferredHeight: LentoStyle.minControl
        Accessible.name: Tr.t("value-up", { name: root.name })
        Accessible.role: Accessible.Button
        onClicked: root.stepBy(1, false)
    }

    Label {
        visible: !root.isDefault && root.badge !== ""
        text: root.badge
        color: LentoStyle.accent
        font.pixelSize: LentoStyle.fontSize * 0.85
    }
}
