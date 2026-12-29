// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// A Yes/No question with a message; `confirmed()` on Yes.
Dialog {
    id: root

    property string message: ""

    signal confirmed

    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    // Fusion measures the header and footer using the allocated dialog width.
    // The scaled minimum fits the title and Yes/No buttons in both locales.
    implicitWidth: Math.min(parent.width, Math.max(240 * LentoStyle.scale,
                                                  contentItem.implicitWidth + leftPadding + rightPadding))
    standardButtons: Dialog.Yes | Dialog.No
    onAccepted: confirmed()

    contentItem: Label {
        text: root.message
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        color: LentoStyle.text
        font.pixelSize: LentoStyle.fontSize
    }
}
