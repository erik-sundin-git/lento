// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import org.lento.app

// The main window's content (SPEC-GUI-001): menu bar on top, the library sidebar on the left,
// the drawer on the right (both resizable by their inner edge; widths come from and go to
// `[gui] sidebar_width` / `drawer_width`), the waveform area in the middle and the transport
// bar at the bottom. It lives inside the root's `scene` item so snapshots include it.
Item {
    id: root

    required property PlayerModel player

    // Same limits as the egui window (apps/gui sidebar.rs and drawer.rs).
    readonly property real sidebarMin: 160
    readonly property real sidebarMax: 480
    readonly property real drawerMin: 340
    readonly property real drawerMax: 600

    property bool sidebarOpen: true
    property bool drawerOpen: true
    property real sidebarWidth: clampWidth(LentoStyle.config.sidebarWidth, sidebarMin, sidebarMax)
    property real drawerWidth: clampWidth(LentoStyle.config.drawerWidth, drawerMin, drawerMax)

    // The Help dialog is Q6's: it listens to this.
    signal helpRequested

    function clampWidth(w: real, lo: real, hi: real): real {
        return Math.max(lo, Math.min(hi, w))
    }

    function saveWidths(): void {
        LentoStyle.config.saveWidths(sidebarWidth, drawerWidth)
    }

    AppMenuBar {
        id: menu
        player: root.player
        sidebarOpen: root.sidebarOpen
        drawerOpen: root.drawerOpen
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        onOpenRequested: openDialog.open()
        onToggleSidebar: root.sidebarOpen = !root.sidebarOpen
        onToggleDrawer: root.drawerOpen = !root.drawerOpen
        onHelpRequested: root.helpRequested()
    }

    FileDialog {
        id: openDialog
        onAccepted: root.player.open(decodeURIComponent(selectedFile.toString().replace(/^file:\/\//, "")))
    }

    Sidebar {
        id: sidebar
        visible: root.sidebarOpen
        anchors.top: menu.bottom
        anchors.bottom: transport.top
        anchors.left: parent.left
        width: root.sidebarWidth
    }

    ResizeEdge {
        id: sidebarEdge
        objectName: "sidebarEdge"
        visible: root.sidebarOpen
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

    Drawer {
        id: drawer
        player: root.player
        visible: root.drawerOpen
        anchors.top: menu.bottom
        anchors.bottom: transport.top
        anchors.right: parent.right
        width: root.drawerWidth
    }

    ResizeEdge {
        id: drawerEdge
        objectName: "drawerEdge"
        visible: root.drawerOpen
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

    // The central area: the waveform (Q3) fills it.
    Rectangle {
        id: waveArea
        color: LentoStyle.bg
        objectName: "waveArea"
        anchors.top: menu.bottom
        anchors.bottom: transport.top
        anchors.left: root.sidebarOpen ? sidebarEdge.right : parent.left
        anchors.right: root.drawerOpen ? drawerEdge.left : parent.right

        Waveform {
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

    Transport {
        id: transport
        player: root.player
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
    }
}
