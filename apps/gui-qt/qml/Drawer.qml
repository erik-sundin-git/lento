// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The tabbed drawer on the right (SPEC-GUI-001, SPEC-GUI-014): Loops & Markers, EQ & Mix,
// Trainer, Export. The panels come with their own issues; each tab is an empty page for now.
Rectangle {
    id: root

    property alias currentIndex: tabs.currentIndex
    property PlayerModel player: null

    color: LentoStyle.panel
    Accessible.role: Accessible.Pane
    Accessible.name: Tr.t("menu-item-drawer")

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        TabBar {
            id: tabs
            Layout.fillWidth: true
            Accessible.role: Accessible.PageTabList

            TabButton {
                text: Tr.t("drawer-tab-loops").replace("&", "&&")
                implicitHeight: LentoStyle.minControl
                width: Math.max(implicitWidth, tabs.width / tabs.count)
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text.replace("&&", "&")
            }
            TabButton {
                text: Tr.t("drawer-tab-eq").replace("&", "&&")
                implicitHeight: LentoStyle.minControl
                width: Math.max(implicitWidth, tabs.width / tabs.count)
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text.replace("&&", "&")
            }
            TabButton {
                text: Tr.t("drawer-tab-trainer").replace("&", "&&")
                implicitHeight: LentoStyle.minControl
                width: Math.max(implicitWidth, tabs.width / tabs.count)
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text.replace("&&", "&")
            }
            TabButton {
                text: Tr.t("drawer-tab-export").replace("&", "&&")
                implicitHeight: LentoStyle.minControl
                width: Math.max(implicitWidth, tabs.width / tabs.count)
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text.replace("&&", "&")
            }
            // Q10:
            TabButton {
                text: Tr.t("drawer-tab-stems").replace("&", "&&")
                implicitHeight: LentoStyle.minControl
                width: Math.max(implicitWidth, tabs.width / tabs.count)
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text.replace("&&", "&")
            }
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: tabs.currentIndex

            Loader {
                active: root.player !== null
                sourceComponent: LoopsPage { player: root.player }
            }
            MixPage {
                player: root.player
            }
            TrainerPage {
                player: root.player
            }
            ExportPage {}
            StemsPanel {
                player: root.player
            }
        }
    }

    // Q11: the export key and menu entry select this tab (the shell opens the drawer).
    Connections {
        target: Actions
        function onRequested(name) {
            if (name === "export")
                tabs.currentIndex = 3
        }
    }
}
