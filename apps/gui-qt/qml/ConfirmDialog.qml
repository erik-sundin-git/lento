// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// A Yes/No question with one line of text; `confirmed()` on Yes.
Dialog {
    id: root

    property string message: ""

    signal confirmed

    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    standardButtons: Dialog.Yes | Dialog.No
    onAccepted: confirmed()

    contentItem: Label {
        text: root.message
        color: LentoStyle.text
        font.pixelSize: LentoStyle.fontSize
    }
}
