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
    // Do not size the popup from the footer's implicit width: in Fusion the
    // button box measures its laid-out buttons, which depend on the dialog width.
    // Leave room for Yes/No, growing to fit the title and playlist name.
    width: Math.max(240 * LentoStyle.scale,
                    contentItem.implicitWidth + leftPadding + rightPadding,
                    implicitHeaderWidth)
    standardButtons: Dialog.Yes | Dialog.No
    onAccepted: confirmed()

    contentItem: Label {
        text: root.message
        color: LentoStyle.text
        font.pixelSize: LentoStyle.fontSize
    }
}
