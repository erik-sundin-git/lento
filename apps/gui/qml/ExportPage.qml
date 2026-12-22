// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The Export page of the drawer (SPEC-GUI-014): format, range (whole song, the A-B range or
// the loop x N), the speed and pitch that will be applied, progress and cancel. The export
// runs on the worker thread; this page only starts and cancels it.
Item {
    id: root
    objectName: "exportPage"

    property PlayerModel player: Actions.player
    readonly property bool hasSong: player !== null && (player.state === "ready"
                                    || player.state === "playing" || player.state === "paused")

    ExportModel {
        id: exporter
    }

    Connections {
        target: root.player
        function onTicked() { exporter.sync(root.player) }
    }
    Component.onCompleted: exporter.sync(root.player)

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: LentoStyle.spacing
        spacing: LentoStyle.spacing

        Label {
            text: Tr.t("qt-export-song-needed")
            visible: !root.hasSong
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            color: LentoStyle.textDim
            font.pixelSize: LentoStyle.fontSize
        }

        Label {
            text: Tr.t("qt-export-format")
            color: LentoStyle.text
            font.pixelSize: LentoStyle.fontSize
        }
        ComboBox {
            id: format
            objectName: "exportFormat"
            Layout.fillWidth: true
            Layout.preferredHeight: LentoStyle.minControl
            enabled: !exporter.running
            font.pixelSize: LentoStyle.fontSize
            model: { void Tr.language; return exporter.formatNames() }
            currentIndex: exporter.format
            onActivated: index => exporter.format = index
            Accessible.name: Tr.t("qt-export-format")
        }

        Label {
            text: Tr.t("qt-export-scope")
            color: LentoStyle.text
            font.pixelSize: LentoStyle.fontSize
        }
        ComboBox {
            id: scope
            objectName: "exportScope"
            Layout.fillWidth: true
            Layout.preferredHeight: LentoStyle.minControl
            enabled: !exporter.running
            font.pixelSize: LentoStyle.fontSize
            model: [Tr.t("export-scope-song"), Tr.t("export-scope-range"), Tr.t("export-scope-loop")]
            currentIndex: exporter.scope
            onActivated: index => exporter.scope = index
            Accessible.name: Tr.t("qt-export-scope")
        }

        RowLayout {
            visible: exporter.scope === 2
            Layout.fillWidth: true
            Label {
                text: Tr.t("export-passes")
                color: LentoStyle.text
                font.pixelSize: LentoStyle.fontSize
            }
            SpinBox {
                id: passes
                objectName: "exportPasses"
                from: 1
                to: 99
                value: exporter.passes
                enabled: !exporter.running
                Layout.preferredHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                onValueModified: exporter.passes = value
                Accessible.name: Tr.t("export-passes")
            }
        }

        Label {
            objectName: "exportApplied"
            text: exporter.applied
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            color: LentoStyle.text
            font.pixelSize: LentoStyle.fontSize
            Accessible.name: text
        }
        Label {
            objectName: "exportTarget"
            visible: exporter.target !== ""
            text: Tr.t("export-file", { path: exporter.target })
            Layout.fillWidth: true
            wrapMode: Text.WrapAnywhere
            color: LentoStyle.textDim
            font.pixelSize: LentoStyle.fontSize
            Accessible.name: text
        }

        RowLayout {
            Layout.fillWidth: true
            visible: exporter.needsReplace
            Label {
                text: Tr.t("export-exists", { name: exporter.target })
                Layout.fillWidth: true
                wrapMode: Text.WrapAnywhere
                color: LentoStyle.text
                font.pixelSize: LentoStyle.fontSize
            }
            Button {
                objectName: "exportReplace"
                text: Tr.t("export-replace")
                Layout.preferredHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                onClicked: exporter.start(root.player, true)
                Accessible.name: text
            }
            Button {
                objectName: "exportKeep"
                text: Tr.t("export-keep")
                Layout.preferredHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                onClicked: exporter.keepExisting()
                Accessible.name: text
            }
        }

        ProgressBar {
            id: bar
            objectName: "exportProgress"
            Layout.fillWidth: true
            visible: exporter.running
            from: 0
            to: 1
            value: exporter.progress
            indeterminate: exporter.decoding && exporter.progress === 0
            Accessible.name: exporter.decoding ? Tr.t("export-decoding") : Tr.t("qt-export-progress")
        }

        RowLayout {
            Layout.fillWidth: true
            Button {
                objectName: "exportStart"
                text: Tr.t("export-start")
                enabled: root.hasSong && !exporter.running
                Layout.fillWidth: true
                Layout.preferredHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                onClicked: exporter.start(root.player, false)
                Accessible.name: text
            }
            Button {
                objectName: "exportCancel"
                text: Tr.t("export-cancel")
                enabled: exporter.running
                Layout.fillWidth: true
                Layout.preferredHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                onClicked: exporter.cancel(root.player)
                Accessible.name: text
            }
        }

        Label {
            objectName: "exportStatus"
            text: exporter.status
            visible: text !== ""
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            color: LentoStyle.text
            font.pixelSize: LentoStyle.fontSize
            Accessible.name: text
            Accessible.role: Accessible.StaticText
        }

        Item {
            Layout.fillHeight: true
        }
    }
}
