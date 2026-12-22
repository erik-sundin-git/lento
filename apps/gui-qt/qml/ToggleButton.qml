// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// A button that shows an on/off or selected state with the accent fill (the egui panels' toggle
// buttons). It never flips `on` itself: the owner binds it to the model and acts in `onClicked`.
Button {
    id: root

    property bool on: false
    // Radio-like (one of several) rather than a switch: only the accessible role differs.
    property bool radio: false

    implicitHeight: LentoStyle.minControl
    implicitWidth: Math.max(implicitHeight, label.implicitWidth + 2 * LentoStyle.spacing)
    font.pixelSize: LentoStyle.fontSize
    Accessible.name: text
    Accessible.role: radio ? Accessible.RadioButton : Accessible.CheckBox
    Accessible.checkable: true
    Accessible.checked: on

    contentItem: Text {
        id: label
        text: root.text
        font: root.font
        color: !root.enabled ? LentoStyle.textDim : (root.on ? LentoStyle.onAccent : LentoStyle.text)
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
    background: Rectangle {
        radius: LentoStyle.radius
        color: root.on ? LentoStyle.accent : LentoStyle.surface
        border.width: root.visualFocus ? LentoStyle.focusRingWidth : 1
        border.color: root.visualFocus ? LentoStyle.accent : LentoStyle.border
        opacity: root.enabled ? 1 : 0.5
    }
}
