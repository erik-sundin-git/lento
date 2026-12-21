// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The library sidebar (SPEC-GUI-001): recent files and playlists. No "Folders" section (hidden
// for 1.0, owner 2026-12-21). The lists fill in with the library issue; for now the empty states.
Rectangle {
    id: root

    color: LentoStyle.panel
    Accessible.role: Accessible.Pane
    Accessible.name: Tr.t("menu-item-library-sidebar")

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: LentoStyle.spacing
        spacing: LentoStyle.spacing

        Label {
            text: Tr.t("playlist-recent-files")
            font.bold: true
            font.pixelSize: LentoStyle.fontSize
            color: LentoStyle.text
            Accessible.role: Accessible.Heading
        }
        Label {
            text: Tr.t("playlist-no-recent")
            color: LentoStyle.textDim
            font.pixelSize: LentoStyle.fontSize
        }
        Label {
            text: Tr.t("playlist-heading")
            font.bold: true
            font.pixelSize: LentoStyle.fontSize
            color: LentoStyle.text
            Accessible.role: Accessible.Heading
        }
        Item {
            Layout.fillHeight: true
        }
    }
}
