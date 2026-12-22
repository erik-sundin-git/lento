// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The keyboard shortcut list (SPEC-GUI-020), from the control help table. The window-level key
// filter finds it by `objectName` and calls `toggle()` for the help key; Esc closes it.
Dialog {
    id: root
    objectName: "lentoHelp"
    title: Tr.t("menu-item-keyboard-shortcuts")
    modal: true
    anchors.centerIn: parent
    standardButtons: Dialog.Close
    width: Math.min(parent ? parent.width - 40 : 700, 720)
    height: Math.min(parent ? parent.height - 40 : 500, 560)

    property var groups: []

    function toggle() {
        if (visible)
            close()
        else
            open()
    }

    KeyHelp { id: help }

    onAboutToShow: groups = JSON.parse(help.json())

    ScrollView {
        anchors.fill: parent
        contentWidth: availableWidth

        ColumnLayout {
            width: parent.width
            spacing: 4

            Repeater {
                model: root.groups
                delegate: ColumnLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    spacing: 2

                    Label {
                        text: Tr.t(parent.modelData.group)
                        font.bold: true
                        font.pixelSize: LentoStyle.fontSize
                        Layout.topMargin: 6
                    }
                    Repeater {
                        model: parent.modelData.rows
                        delegate: RowLayout {
                            required property var modelData
                            Layout.fillWidth: true
                            Label {
                                text: parent.modelData.keys
                                font.family: "monospace"
                                font.pixelSize: LentoStyle.fontSize
                                Layout.preferredWidth: 200
                            }
                            Label {
                                text: Tr.t(parent.modelData.what)
                                font.pixelSize: LentoStyle.fontSize
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                            }
                        }
                    }
                }
            }
        }
    }
}
