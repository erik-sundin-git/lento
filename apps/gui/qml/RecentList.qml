// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import org.lento.app

// The recent songs (SPEC-GUI-012): click or Enter opens, right click (or the Menu key) offers
// "Add to playlist" with a choice of playlist, and "Remove from the list". Dragging a song onto
// the playlist adds it there (`Playlists`). A song whose file is gone is dimmed and does not
// open or drag.
ListView {
    id: root

    required property LibraryModel library

    readonly property var rows: JSON.parse(library.recent)
    readonly property var lists: JSON.parse(library.playlists)

    property alias contextMenu: ctxMenu

    // The dragged song's path, "" when none is (read by the drop area in `Playlists`).
    readonly property alias dragPath: ghost.path

    signal openRequested(string path)

    model: rows
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    // A mouse drag moves a song, not the list (the wheel and touch still scroll it).
    acceptedButtons: Qt.NoButton
    Accessible.role: Accessible.List
    Accessible.name: Tr.t("qt-recent-list")

    function showMenu(row: int): void {
        ctxMenu.row = row
        ctxMenu.popup()
    }

    Label {
        anchors.fill: parent
        visible: root.count === 0
        text: Tr.t("playlist-no-recent")
        color: LentoStyle.textDim
        font.pixelSize: LentoStyle.fontSize
        wrapMode: Text.Wrap
    }

    // On the list, not the rows: a refresh of the list replaces the rows, also mid-drag.
    DragHandler {
        id: dragger
        target: null
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
        cursorShape: active ? Qt.DragMoveCursor : undefined
        onActiveChanged: {
            if (active)
                ghost.begin(centroid.scenePressPosition)
            else
                ghost.finish()
        }
        onCanceled: ghost.cancel()
    }

    // The name that follows the pointer; it lives in the window, the list clips.
    Rectangle {
        id: ghost
        objectName: "dragGhost"
        property string path: ""
        property string title: ""

        function begin(press: point): void {
            const p = root.contentItem.mapFromItem(null, press)
            const row = root.rows[root.indexAt(p.x, p.y)]
            if (!row || row.missing)
                return
            path = row.path
            title = row.title
            Drag.start()
        }
        function finish(): void {
            if (path !== "")
                Drag.drop()
            path = ""
        }
        function cancel(): void {
            Drag.cancel()
            path = ""
        }

        parent: root.Window.contentItem
        z: 1000
        visible: path !== ""
        x: dragger.centroid.scenePosition.x + 12 * LentoStyle.scale
        y: dragger.centroid.scenePosition.y + 12 * LentoStyle.scale
        width: Math.min(name.implicitWidth + 2 * LentoStyle.spacing, 240 * LentoStyle.scale)
        height: name.implicitHeight + LentoStyle.spacing
        color: LentoStyle.surface
        border.color: LentoStyle.accent
        Drag.keys: ["lento/recent"]
        Drag.source: root
        Drag.hotSpot: Qt.point(-12 * LentoStyle.scale, -12 * LentoStyle.scale)

        Label {
            id: name
            anchors.centerIn: parent
            width: parent.width - 2 * LentoStyle.spacing
            text: ghost.title
            elide: Text.ElideRight
            color: LentoStyle.text
            font.pixelSize: LentoStyle.fontSize
        }
    }

    delegate: ItemDelegate {
        id: row
        required property int index
        required property var modelData
        objectName: "recentRow" + index
        width: ListView.view.width
        implicitHeight: contentItem.implicitHeight + 2 * LentoStyle.spacing
        text: modelData.title
        enabled: true
        opacity: modelData.missing ? 0.5 : 1
        font.pixelSize: LentoStyle.fontSize
        Accessible.name: modelData.missing
                         ? Tr.t("playlist-not-found", { path: modelData.title }) : modelData.title
        background: Rectangle {
            color: row.hovered || row.visualFocus ? LentoStyle.surface : "transparent"
            border.color: LentoStyle.focusRing
            border.width: row.visualFocus ? LentoStyle.focusRingWidth : 0
        }
        contentItem: Label {
            text: row.text
            elide: Text.ElideRight
            verticalAlignment: Text.AlignVCenter
            color: LentoStyle.text
            font: row.font
        }
        onClicked: if (!modelData.missing) root.openRequested(modelData.path)
        Keys.onMenuPressed: root.showMenu(index)
        TapHandler {
            acceptedButtons: Qt.RightButton
            onTapped: root.showMenu(row.index)
        }
    }

    Menu {
        id: ctxMenu
        objectName: "recentMenu"
        property int row: -1
        readonly property string path: row >= 0 && row < root.rows.length ? root.rows[row].path : ""

        Menu {
            id: addTo
            objectName: "addToPlaylist"
            title: Tr.t("playlist-add-recent")
            enabled: root.lists.length > 0
            Instantiator {
                model: root.lists
                delegate: MenuItem {
                    required property int index
                    required property var modelData
                    objectName: "addTo" + index
                    text: modelData.name
                    onTriggered: root.library.addRecentTo(index, ctxMenu.path)
                }
                onObjectAdded: (i, o) => addTo.insertItem(i, o)
                onObjectRemoved: (i, o) => addTo.removeItem(o)
            }
        }
        MenuItem {
            objectName: "removeRecent"
            text: Tr.t("qt-recent-remove")
            onTriggered: root.library.removeRecent(ctxMenu.path)
        }
    }
}
