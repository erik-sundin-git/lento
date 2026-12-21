// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The tabbed drawer on the right (SPEC-GUI-001, SPEC-GUI-014): Loops & Markers, EQ & Mix,
// Trainer, Export. The panels come with their own issues; each tab is an empty page for now.
Rectangle {
    id: root

    property alias currentIndex: tabs.currentIndex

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
                text: Tr.t("drawer-tab-loops")
                implicitHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text
            }
            TabButton {
                text: Tr.t("drawer-tab-eq")
                implicitHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text
            }
            TabButton {
                text: Tr.t("drawer-tab-trainer")
                implicitHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text
            }
            TabButton {
                text: Tr.t("drawer-tab-export")
                implicitHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text
            }
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: tabs.currentIndex

            Item {}
            Item {}
            Item {}
            Item {}
        }
    }
}
