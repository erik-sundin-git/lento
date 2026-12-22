// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// Asks for a playlist name (new or rename). `chosen(name)` fires on OK or Enter; the owner
// closes the dialog when the name was accepted (it stays open for an empty or taken name).
Dialog {
    id: root

    property bool rename: false
    property alias field: input

    signal chosen(string name)

    objectName: "nameDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    title: rename ? Tr.t("qt-playlist-rename") : Tr.t("qt-playlist-new")
    standardButtons: Dialog.Ok | Dialog.Cancel

    function start(text: string): void {
        input.text = text
        open()
        input.forceActiveFocus()
        input.selectAll()
    }

    onAccepted: chosen(input.text)

    contentItem: TextField {
        id: input
        objectName: "nameField"
        placeholderText: Tr.t("qt-playlist-name")
        Accessible.name: Tr.t("qt-playlist-name")
        onAccepted: root.chosen(text)
    }
}
