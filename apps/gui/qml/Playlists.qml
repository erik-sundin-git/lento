// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// Playlists (SPEC-GUI-012): choose, create, rename and delete a playlist; add, remove and
// reorder its tracks; previous and next track. A click on a track plays it. A recent song
// dropped here (`RecentList`) joins the active playlist.
Item {
    id: root

    required property LibraryModel library

    readonly property var lists: JSON.parse(library.playlists)
    readonly property var rows: JSON.parse(library.tracks)

    property alias nameDialog: nameAsk

    signal openRequested(string path)
    // The shell owns the file dialogs (they are `FileDialog`s: one per window).
    signal addSongRequested
    signal importRequested

    implicitHeight: column.implicitHeight
    implicitWidth: column.implicitWidth


    function step(forward: bool): void {
        const p = library.step(forward)
        if (p !== "")
            openRequested(p)
    }

    function playTrack(i: int): void {
        const p = library.playTrack(i)
        if (p !== "")
            openRequested(p)
    }

    // New (`rename` false) or rename the active playlist; the name comes from the dialog.
    function askName(rename: bool): void {
        nameAsk.rename = rename
        nameAsk.start(rename && library.active >= 0 ? lists[library.active].name : "")
    }

    ColumnLayout {
        id: column
        anchors.fill: parent
        spacing: LentoStyle.spacing / 2

        RowLayout {
            Layout.fillWidth: true
            Label {
                Layout.fillWidth: true
                text: Tr.t("playlist-heading")
                font.bold: true
                font.pixelSize: LentoStyle.fontSize
                color: LentoStyle.text
                Accessible.role: Accessible.Heading
            }
            ToolButton {
                palette.buttonText: LentoStyle.text
                palette.mid: LentoStyle.textDim
                objectName: "newPlaylist"
                text: "+"
                font.pixelSize: LentoStyle.fontSize * 1.2
                implicitWidth: LentoStyle.minControl
                implicitHeight: LentoStyle.minControl
                Accessible.name: Tr.t("qt-playlist-new")
                onClicked: root.askName(false)
            }
        }

        RowLayout {
            Layout.fillWidth: true
            visible: root.lists.length > 0
            ComboBox {
                id: combo
                objectName: "playlistChoice"
                Layout.fillWidth: true
                model: root.lists.map(l => l.name)
                currentIndex: root.library.active
                Accessible.name: Tr.t("playlist-heading")
                onActivated: i => root.library.selectPlaylist(i)
            }
            ToolButton {
                palette.buttonText: LentoStyle.text
                palette.mid: LentoStyle.textDim
                objectName: "renamePlaylist"
                text: "✎"
                Accessible.name: Tr.t("qt-playlist-rename")
                onClicked: root.askName(true)
            }
            ToolButton {
                palette.buttonText: LentoStyle.text
                palette.mid: LentoStyle.textDim
                objectName: "deletePlaylist"
                text: "✕"
                Accessible.name: Tr.t("qt-playlist-delete")
                onClicked: deleteDialog.open()
            }
        }

        Label {
            visible: root.lists.length === 0
            Layout.fillWidth: true
            text: Tr.t("qt-playlist-none")
            color: LentoStyle.textDim
            font.pixelSize: LentoStyle.fontSize
            wrapMode: Text.Wrap
        }

        RowLayout {
            Layout.fillWidth: true
            visible: root.lists.length > 0
            ToolButton {
                palette.buttonText: LentoStyle.text
                palette.mid: LentoStyle.textDim
                objectName: "prevTrack"
                id: prevBtn
                enabled: root.rows.length > 0
                Accessible.name: Tr.t("qt-playlist-prev")
                MediaIcon {
                    anchors.centerIn: parent
                    kind: "prev"
                    size: prevBtn.font.pixelSize
                    color: prevBtn.enabled ? LentoStyle.text : LentoStyle.textDim
                }
                onClicked: root.step(false)
            }
            ToolButton {
                palette.buttonText: LentoStyle.text
                palette.mid: LentoStyle.textDim
                objectName: "nextTrack"
                id: nextBtn
                enabled: root.rows.length > 0
                Accessible.name: Tr.t("qt-playlist-next")
                MediaIcon {
                    anchors.centerIn: parent
                    kind: "next"
                    size: nextBtn.font.pixelSize
                    color: nextBtn.enabled ? LentoStyle.text : LentoStyle.textDim
                }
                onClicked: root.step(true)
            }
            Item {
                Layout.fillWidth: true
            }
            Button {
                objectName: "addSong"
                text: Tr.t("playlist-add-song")
                font.pixelSize: LentoStyle.fontSize
                onClicked: root.addSongRequested()
            }
        }

        ListView {
            id: tracks
            objectName: "trackList"
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: LentoStyle.minControl * 2
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: root.rows
            Accessible.role: Accessible.List
            Accessible.name: Tr.t("qt-playlist-list")

            Label {
                anchors.fill: parent
                visible: tracks.count === 0 && root.lists.length > 0
                text: Tr.t("playlist-empty")
                color: LentoStyle.textDim
                font.pixelSize: LentoStyle.fontSize
                wrapMode: Text.Wrap
            }

            delegate: RowLayout {
                id: row
                required property int index
                required property var modelData
                width: ListView.view.width
                spacing: 0
                ItemDelegate {
                    id: item
                    objectName: "trackRow" + row.index
                    Layout.fillWidth: true
                    implicitHeight: LentoStyle.minControl
                    text: row.modelData.title
                    font.bold: row.modelData.current
                    font.pixelSize: LentoStyle.fontSize
                    opacity: row.modelData.missing ? 0.5 : 1
                    Accessible.name: row.modelData.missing
                                     ? Tr.t("playlist-not-found", { path: row.modelData.title })
                                     : row.modelData.title
                    background: Rectangle {
                        color: item.hovered || item.visualFocus ? LentoStyle.surface : "transparent"
                        border.color: LentoStyle.focusRing
                        border.width: item.visualFocus ? LentoStyle.focusRingWidth : 0
                    }
                    contentItem: Label {
                        text: item.text
                        elide: Text.ElideRight
                        verticalAlignment: Text.AlignVCenter
                        color: row.modelData.current ? LentoStyle.accent : LentoStyle.text
                        font: item.font
                    }
                    onClicked: root.playTrack(row.index)
                    Keys.onPressed: ev => {
                        if ((ev.modifiers & (Qt.ControlModifier | Qt.ShiftModifier))
                                && (ev.key === Qt.Key_Up || ev.key === Qt.Key_Down)) {
                            root.library.moveTrack(row.index, row.index + (ev.key === Qt.Key_Up ? -1 : 1))
                            ev.accepted = true
                        }
                    }
                }
                ToolButton {
                    palette.buttonText: LentoStyle.text
                    palette.mid: LentoStyle.textDim
                    objectName: "trackUp" + row.index
                    text: "▲"
                    enabled: row.index > 0
                    Accessible.name: Tr.t("qt-playlist-up")
                    onClicked: root.library.moveTrack(row.index, row.index - 1)
                }
                ToolButton {
                    palette.buttonText: LentoStyle.text
                    palette.mid: LentoStyle.textDim
                    objectName: "trackDown" + row.index
                    text: "▼"
                    enabled: row.index < tracks.count - 1
                    Accessible.name: Tr.t("qt-playlist-down")
                    onClicked: root.library.moveTrack(row.index, row.index + 1)
                }
                ToolButton {
                    palette.buttonText: LentoStyle.text
                    palette.mid: LentoStyle.textDim
                    objectName: "trackRemove" + row.index
                    text: "✕"
                    Accessible.name: Tr.t("playlist-remove")
                    onClicked: root.library.removeTrack(row.index)
                }
            }
        }

        Button {
            objectName: "openPlaylist"
            Layout.fillWidth: true
            text: Tr.t("playlist-open-playlist")
            font.pixelSize: LentoStyle.fontSize
            Layout.minimumHeight: LentoStyle.minControl
            onClicked: root.importRequested()
        }
    }

    DropArea {
        id: songDrop
        objectName: "songDrop"
        anchors.fill: parent
        keys: ["lento/recent"]
        onDropped: drop => {
            const from = drop.source as RecentList
            if (from && root.library.addRecent(from.dragPath)) {
                drop.accept()
                Qt.callLater(tracks.positionViewAtEnd) // show the new last row
            }
        }

        Rectangle {
            anchors.fill: parent
            visible: songDrop.containsDrag
            color: Qt.rgba(LentoStyle.accent.r, LentoStyle.accent.g, LentoStyle.accent.b, 0.18)
            border.color: LentoStyle.accent
            border.width: 2 * LentoStyle.scale
        }
    }

    NameDialog {
        id: nameAsk
        onChosen: name => {
            if (rename ? root.library.renamePlaylist(root.library.active, name)
                       : root.library.createPlaylist(name))
                close()
        }
    }

    ConfirmDialog {
        id: deleteDialog
        title: Tr.t("qt-playlist-delete")
        message: root.library.active >= 0 ? root.lists[root.library.active].name : ""
        onConfirmed: root.library.deletePlaylist(root.library.active)
    }
}
