// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import org.lento.app

// The main window's content (SPEC-GUI-001): menu bar on top, the library sidebar on the left,
// the drawer on the right (both resizable by their inner edge; widths come from and go to
// `[gui] sidebar_width` / `drawer_width`), the waveform area in the middle and the transport
// bar at the bottom. It lives inside the root's `scene` item so snapshots include it.
Item {
    id: root
    objectName: "lentoShell" // The key filter queries this window's stage mode before handling Esc.

    required property PlayerModel player

    // Same limits as the egui window (apps/gui sidebar.rs and drawer.rs).
    readonly property real sidebarMin: 160 * LentoStyle.scale
    readonly property real sidebarMax: 480 * LentoStyle.scale
    // At least as wide as the five tab labels (any scale, any language), so none is cut off.
    readonly property real drawerMin: Math.max(340 * LentoStyle.scale, Math.ceil(drawer.tabsNeed))
    readonly property real drawerMax: Math.max(600 * LentoStyle.scale, drawerMin)

    property bool sidebarOpen: true
    property bool drawerOpen: true
    // Stage mode (Q13, SPEC-GUI-003): hides the sidebar and drawer, shows the readouts and
    // bigger transport targets. The menu's View entry, F11 and Esc reach it through `Actions`.
    property bool stageMode: false
    readonly property bool sidebarShown: sidebarOpen && !stageMode
    readonly property bool drawerShown: drawerOpen && !stageMode
    property real sidebarWidth: clampWidth(LentoStyle.config.sidebarWidth, sidebarMin, sidebarMax)
    property real drawerWidth: clampWidth(LentoStyle.config.drawerWidth, drawerMin, drawerMax)

    // The Help dialog is Q6's: it listens to this.
    signal helpRequested
    signal saveRequested // Q20: Ctrl+S / File > Save, before `player.saveSession()`

    function clampWidth(w: real, lo: real, hi: real): real {
        return Math.max(lo, Math.min(hi, w))
    }

    // Q12: every route that opens a song (dialog, recent list, playlist, drop) ends here.
    function openPath(path: string): void {
        player.open(path)
        libraryModel.noteOpened(path)
    }

    function saveWidths(): void {
        LentoStyle.config.saveWidths(sidebarWidth, drawerWidth)
    }

    LibraryModel {
        id: libraryModel
    }

    // The window-level stage requests (the key filter and the View menu send them).
    Connections {
        target: Actions
        function onRequested(name) {
            if (name === "toggleStage")
                root.stageMode = !root.stageMode
            else if (name === "leaveStage")
                root.stageMode = false
            // Q23: the panel keys are inert on stage (nothing is queued for later).
            else if (name === "toggleSidebar" && !root.stageMode)
                root.sidebarOpen = !root.sidebarOpen
            else if (name === "toggleDrawer" && !root.stageMode)
                root.drawerOpen = !root.drawerOpen
        }
    }

    AppMenuBar {
        id: menu
        player: root.player
        library: libraryModel
        onOpenPathRequested: path => root.openPath(path)
        sidebarOpen: root.sidebarOpen
        drawerOpen: root.drawerOpen
        stageMode: root.stageMode
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        onToggleSidebar: root.sidebarOpen = !root.sidebarOpen
        onToggleDrawer: root.drawerOpen = !root.drawerOpen
        onHelpRequested: root.helpRequested()
    }

    // File > Open and the `open` key both arrive as `Actions.trigger("open")`.
    Connections {
        target: Actions
        function onRequested(name) {
            if (name === "open")
                openDialog.open()
            else if (name === "save") {
                root.saveRequested() // Q20
                root.player.saveSession()
            }
        }
    }

    FileDialog {
        id: openDialog
        title: Tr.t("qt-open-title")
        nameFilters: [Tr.t("dialog-audio-files") + " (" + libraryModel.audioGlobs() + ")",
                      Tr.t("dialog-all-files") + " (*)"]
        onAccepted: root.openPath(libraryModel.localPath(String(selectedFile)))
    }

    Sidebar {
        id: sidebar
        objectName: "sidebar"
        visible: root.sidebarShown
        anchors.top: menu.bottom
        anchors.bottom: transport.top
        anchors.left: parent.left
        width: root.sidebarWidth
        player: root.player
        library: libraryModel
        onOpenRequested: path => root.openPath(path)
        onAddSongRequested: addDialog.open()
        onImportRequested: importDialog.open()
    }

    FileDialog {
        id: addDialog
        title: Tr.t("qt-add-song-title")
        fileMode: FileDialog.OpenFiles
        nameFilters: [Tr.t("dialog-audio-files") + " (" + libraryModel.audioGlobs() + ")",
                      Tr.t("dialog-all-files") + " (*)"]
        onAccepted: { for (const f of selectedFiles) libraryModel.addTrack(String(f)) }
    }

    FileDialog {
        id: importDialog
        title: Tr.t("qt-open-playlist-title")
        nameFilters: [Tr.t("dialog-playlists") + " (*.m3u *.m3u8)", Tr.t("dialog-all-files") + " (*)"]
        onAccepted: libraryModel.importPlaylist(String(selectedFile))
    }

    ResizeEdge {
        id: sidebarEdge
        objectName: "sidebarEdge"
        visible: root.sidebarShown
        anchors.top: sidebar.top
        anchors.bottom: sidebar.bottom
        anchors.left: sidebar.right
        size: root.sidebarWidth
        minimum: root.sidebarMin
        maximum: root.sidebarMax
        direction: 1
        label: Tr.t("qt-sidebar-resize")
        onResized: w => root.sidebarWidth = w
        onFinished: root.saveWidths()
    }

    // Stage mode readouts sit under the menu bar, above the waveform.
    StageReadout {
        id: stageReadout
        objectName: "stageReadout"
        visible: root.stageMode
        player: root.player
        anchors.top: menu.bottom
        anchors.left: parent.left
        anchors.right: parent.right
    }

    // The central area: the waveform (Q3) fills it.
    Rectangle {
        id: waveArea
        color: LentoStyle.bg
        objectName: "waveArea"
        anchors.top: root.stageMode ? stageReadout.bottom : menu.bottom
        anchors.bottom: transport.top
        anchors.left: root.sidebarShown ? sidebarEdge.right : parent.left
        anchors.right: root.drawerShown ? drawerEdge.left : parent.right

        Waveform {
            objectName: "waveform"
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: stemStrip.top
            playerModel: root.player
        }

        // Q10: the stem mixer strip (no height without stems).
        StemStrip {
            id: stemStrip
            objectName: "stemStrip"
            player: root.player
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: implicitHeight
        }
    }

    // After the waveform in declaration order, which is the Tab order: library, waveform, drawer.
    Drawer {
        id: drawer
        objectName: "drawer"
        player: root.player
        visible: root.drawerShown
        anchors.top: menu.bottom
        anchors.bottom: transport.top
        anchors.right: parent.right
        width: root.drawerWidth
    }

    ResizeEdge {
        id: drawerEdge
        objectName: "drawerEdge"
        visible: root.drawerShown
        anchors.top: drawer.top
        anchors.bottom: drawer.bottom
        anchors.right: drawer.left
        size: root.drawerWidth
        minimum: root.drawerMin
        maximum: root.drawerMax
        direction: -1
        label: Tr.t("qt-drawer-resize")
        onResized: w => root.drawerWidth = w
        onFinished: root.saveWidths()
    }

    Transport {
        id: transport
        player: root.player
        stage: root.stageMode
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
    }

    FileDrop {
        anchors.fill: parent
        library: libraryModel
        onOpenRequested: path => root.openPath(path)
    }

    Relink {
        player: root.player
    }
}
