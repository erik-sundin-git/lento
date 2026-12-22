// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import org.lento.app

// Playlists (SPEC-GUI-012): choose, create, rename and delete a playlist; add, remove and
// reorder its tracks; previous and next track. A click on a track plays it.
ColumnLayout {
    id: root

    required property LibraryModel library

    readonly property var lists: JSON.parse(library.playlists)
    readonly property var rows: JSON.parse(library.tracks)

    property alias nameDialog: nameDialog
    property alias nameField: nameField

    signal openRequested(string path)

    spacing: LentoStyle.spacing / 2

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
        nameDialog.rename = rename
        nameField.text = rename && library.active >= 0 ? lists[library.active].name : ""
        nameDialog.open()
        nameField.forceActiveFocus()
    }

    function commitName(): void {
        const ok = nameDialog.rename ? library.renamePlaylist(library.active, nameField.text)
                                     : library.createPlaylist(nameField.text)
        if (ok)
            nameDialog.close()
    }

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
            objectName: "newPlaylist"
            text: "+"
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
            objectName: "renamePlaylist"
            text: "✎"
            Accessible.name: Tr.t("qt-playlist-rename")
            onClicked: root.askName(true)
        }
        ToolButton {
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
            objectName: "prevTrack"
            text: "⏮"
            enabled: root.rows.length > 0
            Accessible.name: Tr.t("qt-playlist-prev")
            onClicked: root.step(false)
        }
        ToolButton {
            objectName: "nextTrack"
            text: "⏭"
            enabled: root.rows.length > 0
            Accessible.name: Tr.t("qt-playlist-next")
            onClicked: root.step(true)
        }
        Item {
            Layout.fillWidth: true
        }
        Button {
            objectName: "addSong"
            text: Tr.t("playlist-add-song")
            onClicked: addDialog.open()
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
                objectName: "trackUp" + row.index
                text: "▲"
                enabled: row.index > 0
                Accessible.name: Tr.t("qt-playlist-up")
                onClicked: root.library.moveTrack(row.index, row.index - 1)
            }
            ToolButton {
                objectName: "trackDown" + row.index
                text: "▼"
                enabled: row.index < tracks.count - 1
                Accessible.name: Tr.t("qt-playlist-down")
                onClicked: root.library.moveTrack(row.index, row.index + 1)
            }
            ToolButton {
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
        onClicked: importDialog.open()
    }

    FileDialog {
        id: addDialog
        title: Tr.t("qt-add-song-title")
        fileMode: FileDialog.OpenFiles
        nameFilters: [Tr.t("dialog-audio-files") + " (" + root.library.audioGlobs() + ")",
                      Tr.t("dialog-all-files") + " (*)"]
        onAccepted: for (const f of selectedFiles) root.library.addTrack(String(f))
    }

    FileDialog {
        id: importDialog
        title: Tr.t("qt-open-playlist-title")
        nameFilters: [Tr.t("dialog-playlists") + " (*.m3u *.m3u8)", Tr.t("dialog-all-files") + " (*)"]
        onAccepted: root.library.importPlaylist(String(selectedFile))
    }

    Dialog {
        id: nameDialog
        objectName: "nameDialog"
        property bool rename: false
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        title: rename ? Tr.t("qt-playlist-rename") : Tr.t("qt-playlist-new")
        standardButtons: Dialog.Ok | Dialog.Cancel
        onAccepted: root.commitName()
        contentItem: TextField {
            id: nameField
            objectName: "nameField"
            placeholderText: Tr.t("qt-playlist-name")
            Accessible.name: Tr.t("qt-playlist-name")
            onAccepted: root.commitName()
        }
    }

    Dialog {
        id: deleteDialog
        objectName: "deleteDialog"
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        title: Tr.t("qt-playlist-delete")
        standardButtons: Dialog.Yes | Dialog.No
        onAccepted: root.library.deletePlaylist(root.library.active)
        contentItem: Label {
            text: root.library.active >= 0 ? root.lists[root.library.active].name : ""
            color: LentoStyle.text
        }
    }
}
