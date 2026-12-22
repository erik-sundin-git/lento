// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import org.lento.app

// File, View, Edit (set A/B at the playhead), Playback and Help (SPEC-GUI-001). Every entry calls the same `PlayerModel`
// invokable as the transport; an entry that does not apply (no song) is greyed out
// (SPEC-GUI-001 AC3). Shortcut texts come with the key map (Q6). Named `AppMenuBar` because
// `MenuBar` is the Controls type it wraps. The other Edit entries wait for the loop drawer.
MenuBar {
    id: root

    required property PlayerModel player

    font.pixelSize: LentoStyle.fontSize
    property LibraryModel library: null
    property bool sidebarOpen: true
    property bool drawerOpen: true
    property bool stageMode: false

    signal openPathRequested(string path)
    signal toggleSidebar
    signal toggleDrawer
    signal helpRequested

    readonly property bool hasSong: player.state === "ready" || player.state === "playing"
                                    || player.state === "paused"

    Menu {
        title: Tr.t("menu-file")
        MenuItem {
            text: Tr.t("menu-item-open")
            onTriggered: Actions.trigger("open")
        }
        MenuItem {
            text: Tr.t("menu-item-export")
            enabled: root.hasSong
            onTriggered: Actions.trigger("export")
        }
        MenuItem {
            text: Tr.t("menu-item-settings")
            onTriggered: Actions.trigger("settings")
        }
        Menu {
            id: recentMenu
            objectName: "recentMenu"
            title: Tr.t("files-open-recent")
            readonly property var rows: root.library ? JSON.parse(root.library.recent) : []
            enabled: rows.length > 0
            Instantiator {
                model: recentMenu.rows
                delegate: MenuItem {
                    required property var modelData
                    text: modelData.title
                    enabled: !modelData.missing
                    onTriggered: root.openPathRequested(modelData.path)
                }
                onObjectAdded: (i, o) => recentMenu.insertItem(i, o)
                onObjectRemoved: (i, o) => recentMenu.removeItem(o)
            }
        }
        MenuSeparator {}
        MenuItem {
            text: Tr.t("qt-menu-quit")
            onTriggered: Qt.quit()
        }
    }

    Menu {
        title: Tr.t("menu-view")
        MenuItem {
            text: Tr.t("menu-item-library-sidebar")
            checkable: true
            checked: root.sidebarOpen
            onTriggered: root.toggleSidebar()
        }
        MenuItem {
            text: Tr.t("menu-item-drawer")
            checkable: true
            checked: root.drawerOpen
            onTriggered: root.toggleDrawer()
        }
        MenuSeparator {}
        MenuItem {
            objectName: "stageMode"
            text: Tr.t("menu-item-stage-mode")
            checkable: true
            checked: root.stageMode
            onTriggered: Actions.trigger("toggleStage")
        }
    }

    Menu {
        title: Tr.t("menu-edit")
        MenuItem {
            text: Tr.t("menu-item-set-a")
            enabled: root.hasSong
            onTriggered: root.player.setAAtPlayhead()
        }
        MenuItem {
            text: Tr.t("menu-item-set-b")
            enabled: root.hasSong
            onTriggered: root.player.setBAtPlayhead()
        }
        MenuSeparator {}
        MenuItem {
            text: Tr.t("menu-item-add-marker")
            enabled: root.hasSong
            onTriggered: root.player.addMarkerAtPlayhead()
        }
        MenuItem {
            text: Tr.t("loops-marker-delete")
            enabled: root.hasSong
            onTriggered: root.player.deleteMarkerAtPlayhead()
        }
    }

    Menu {
        title: Tr.t("menu-playback")
        MenuItem {
            text: Tr.t("menu-item-play-pause")
            enabled: root.hasSong
            onTriggered: root.player.togglePlay()
        }
        MenuItem {
            text: Tr.t("menu-item-go-to-start")
            enabled: root.hasSong
            onTriggered: root.player.seek(0)
        }
        MenuItem {
            text: Tr.t("menu-item-go-to-end")
            enabled: root.hasSong
            onTriggered: root.player.seek(root.player.duration)
        }
        MenuItem {
            text: Tr.t("menu-item-back-2-s")
            enabled: root.hasSong
            onTriggered: root.player.seek(Math.max(0, root.player.position - 2))
        }
        MenuItem {
            text: Tr.t("menu-item-forward-2-s")
            enabled: root.hasSong
            onTriggered: root.player.seek(Math.min(root.player.duration, root.player.position + 2))
        }
        MenuSeparator {}
        MenuItem {
            text: Tr.t("menu-item-loop-on-off")
            enabled: root.hasSong && root.player.loopA >= 0 && root.player.loopB >= 0
            onTriggered: root.player.setLoopOn(!root.player.loopOn)
        }
        MenuItem {
            text: Tr.t("menu-item-speed-100")
            enabled: root.hasSong
            onTriggered: root.player.setSpeed(100)
        }
        MenuItem {
            text: Tr.t("menu-item-reset-pitch")
            enabled: root.hasSong
            onTriggered: root.player.setPitch(0)
        }
    }

    Menu {
        title: Tr.t("menu-help")
        MenuItem {
            text: Tr.t("menu-item-keyboard-shortcuts")
            onTriggered: root.helpRequested()
        }
    }
}
