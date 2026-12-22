// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// The settings dialog (SPEC-GUI-015). The window-level key filter finds it by `objectName`
// (`lentoSettings`) for the settings key; the File menu opens it through `Actions`.
Dialog {
    id: root
    objectName: "lentoSettings"
    title: Tr.t("settings-title")
    modal: true
    anchors.centerIn: parent
    standardButtons: Dialog.Close
    width: Math.min(parent ? parent.width - 40 : 560, 560 * LentoStyle.scale)

    property alias form: form
    property var player: null

    function toggle(): void {
        if (visible)
            close()
        else
            open()
    }

    contentItem: SettingsForm {
        id: form
        player: root.player
        Accessible.role: Accessible.Pane
        Accessible.name: root.title
    }
}
