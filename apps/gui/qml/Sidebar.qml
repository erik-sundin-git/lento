// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The library sidebar (SPEC-GUI-001, SPEC-GUI-012): recent files and playlists. No "Folders"
// section (hidden for 1.0, owner 2026-12-21). It never opens a song itself: `openRequested`
// carries the path to the shell.
Rectangle {
    id: root

    required property PlayerModel player
    required property LibraryModel library

    signal openRequested(string path)
    signal addSongRequested
    signal importRequested

    color: LentoStyle.panel
    Accessible.role: Accessible.Pane
    Accessible.name: Tr.t("menu-item-library-sidebar")

    // A song opened or failed to: the recent list, the current track and the missing marks
    // changed (the player moves the playlist's current track).
    Connections {
        target: root.player
        function onStateChanged() { root.library.refreshRecent() }
        function onStatusChanged() { root.library.refreshRecent() }
        function onDurationChanged() { root.library.refreshRecent() }
    }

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
        RecentList {
            id: recent
            objectName: "recentList"
            Layout.minimumHeight: LentoStyle.minControl * 2
            library: root.library
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: 1
            onOpenRequested: path => root.openRequested(path)
        }
        Playlists {
            id: playlists
            objectName: "playlists"
            Layout.minimumHeight: LentoStyle.minControl * 4.5
            library: root.library
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredHeight: 1
            onOpenRequested: path => root.openRequested(path)
            onAddSongRequested: root.addSongRequested()
            onImportRequested: root.importRequested()
        }
    }
}
