// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// Files dropped on the window: the first song opens, more songs go to the active playlist,
// a `.m3u`/`.m3u8` becomes a playlist. Fills its parent; mouse events pass through.
DropArea {
    id: root

    // Files only: a recent song dragged inside the window belongs to the playlist.
    keys: ["text/uri-list"]

    required property LibraryModel library

    signal openRequested(string path)

    // The drop's URLs (a list of url or string); also the entry point for tests.
    function handle(urls: var): void {
        const p = library.dropUrls(urls.map(u => String(u)).join("\n"))
        if (p !== "")
            openRequested(p)
    }

    onDropped: drop => {
        handle(drop.urls)
        drop.accept()
    }

    Rectangle {
        anchors.fill: parent
        visible: root.containsDrag
        color: Qt.rgba(LentoStyle.accent.r, LentoStyle.accent.g, LentoStyle.accent.b, 0.18)
        border.color: LentoStyle.accent
        border.width: 2 * LentoStyle.scale
        Label {
            anchors.centerIn: parent
            text: Tr.t("qt-drop-here")
            color: LentoStyle.text
            font.pixelSize: LentoStyle.fontSize * 1.4
        }
    }
}
