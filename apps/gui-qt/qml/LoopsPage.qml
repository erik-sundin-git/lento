// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The "Loops & markers" drawer page (SPEC-GUI-013 AC4): the saved loops (save the current one,
// rename, recall, delete, typed A and B, trainer progress and best) and the markers (rename,
// jump, loop to the next, delete). The lists come from `LoopsModel` (control's loop and marker
// rows as JSON); every action is a `PlayerModel` invokable that calls control. Rows are in
// time order: control has no manual order.
Item {
    id: root

    required property PlayerModel player
    readonly property alias model: loops
    readonly property bool hasLoop: root.player.loopA >= 0 && root.player.loopB > root.player.loopA
    readonly property var loopRows: JSON.parse(loops.loopsJson)
    readonly property var markerRows: JSON.parse(loops.markersJson)
    readonly property var practice: JSON.parse(loops.practiceJson)

    LoopsModel {
        id: loops
    }
    Connections {
        target: root.player
        function onTicked() { loops.sync(root.player) }
    }
    Component.onCompleted: loops.sync(root.player)

    ScrollView {
        id: scroll
        anchors.fill: parent
        anchors.margins: LentoStyle.spacing
        contentWidth: availableWidth
        clip: true

        ColumnLayout {
            width: scroll.availableWidth
            spacing: LentoStyle.spacing

            Label {
                text: Tr.t("loops-heading")
                font.bold: true
                font.pixelSize: LentoStyle.fontSize
                color: LentoStyle.text
                Accessible.role: Accessible.Heading
                Accessible.name: text
            }

            RowLayout {
                Layout.fillWidth: true
                TextField {
                    id: nameField
                    objectName: "loopName"
                    Layout.fillWidth: true
                    Layout.preferredWidth: 60
                    Layout.minimumHeight: LentoStyle.minControl
                    placeholderText: loops.suggestedName
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: Tr.t("loops-name-hint")
                    onAccepted: saveButton.clicked()
                }
                Button {
                    id: saveButton
                    objectName: "saveLoop"
                    text: Tr.t("loops-save-loop")
                    enabled: root.hasLoop
                    Layout.minimumHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: text
                    onClicked: {
                        root.player.saveLoop(nameField.text)
                        nameField.text = ""
                    }
                }
            }

            Label {
                visible: root.loopRows.length === 0
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: Tr.t("loops-none")
                color: LentoStyle.textDim
                font.pixelSize: LentoStyle.fontSize
            }

            Repeater {
                objectName: "loopRows"
                model: root.loopRows
                delegate: Rectangle {
                    id: row
                    required property var modelData
                    Layout.fillWidth: true
                    implicitHeight: col.implicitHeight + LentoStyle.spacing
                    color: modelData.active ? LentoStyle.surface : "transparent"
                    border.color: modelData.active ? LentoStyle.accent : LentoStyle.border
                    radius: LentoStyle.radius
                    Accessible.role: Accessible.ListItem
                    Accessible.name: modelData.name

                    ColumnLayout {
                        id: col
                        anchors.fill: parent
                        anchors.margins: LentoStyle.spacing / 2
                        RowLayout {
                            Layout.fillWidth: true
                            TextField {
                                objectName: "loopRowName"
                                Layout.fillWidth: true
                                Layout.preferredWidth: 60
                                Layout.minimumHeight: LentoStyle.minControl
                                text: row.modelData.name
                                font.pixelSize: LentoStyle.fontSize
                                Accessible.name: Tr.t("loops-rename-loop")
                                onEditingFinished: {
                                    if (text !== row.modelData.name)
                                        root.player.renameLoop(row.modelData.id, text)
                                }
                            }
                            Button {
                                objectName: "recallLoop"
                                text: Tr.t("loops-recall")
                                Layout.minimumHeight: LentoStyle.minControl
                                font.pixelSize: LentoStyle.fontSize
                                Accessible.name: text + " " + row.modelData.name
                                onClicked: root.player.recallLoop(row.modelData.id)
                            }
                            Button {
                                objectName: "deleteLoop"
                                text: Tr.t("loops-delete")
                                Layout.minimumHeight: LentoStyle.minControl
                                font.pixelSize: LentoStyle.fontSize
                                Accessible.name: text + " " + row.modelData.name
                                onClicked: root.player.deleteLoop(row.modelData.id)
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            TextField {
                                id: aField
                                objectName: "loopRowA"
                                Layout.preferredWidth: 80 * LentoStyle.scale
                                Layout.minimumHeight: LentoStyle.minControl
                                text: row.modelData.aText
                                font.pixelSize: LentoStyle.fontSize
                                Accessible.name: Tr.t("qt-loop-time-a")
                                onEditingFinished: {
                                    if (text !== row.modelData.aText || bField.text !== row.modelData.bText)
                                        root.player.setLoopText(row.modelData.id, text, bField.text)
                                }
                            }
                            TextField {
                                id: bField
                                objectName: "loopRowB"
                                Layout.preferredWidth: 80 * LentoStyle.scale
                                Layout.minimumHeight: LentoStyle.minControl
                                text: row.modelData.bText
                                font.pixelSize: LentoStyle.fontSize
                                Accessible.name: Tr.t("qt-loop-time-b")
                                onEditingFinished: {
                                    if (text !== row.modelData.bText || aField.text !== row.modelData.aText)
                                        root.player.setLoopText(row.modelData.id, aField.text, text)
                                }
                            }
                            Label {
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                color: LentoStyle.textDim
                                font.pixelSize: LentoStyle.fontSize * 0.85
                                text: (row.modelData.slot > 0 ? row.modelData.slot + "  " : "")
                                      + (row.modelData.reached !== ""
                                         ? Tr.t("loops-reached", { value: row.modelData.reached }) + "  " : "")
                                      + (row.modelData.best !== ""
                                         ? Tr.t("loops-best", { value: row.modelData.best }) : "")
                            }
                        }
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.topMargin: LentoStyle.spacing
                Label {
                    Layout.fillWidth: true
                    text: Tr.t("loops-markers-heading")
                    font.bold: true
                    font.pixelSize: LentoStyle.fontSize
                    color: LentoStyle.text
                    Accessible.role: Accessible.Heading
                    Accessible.name: text
                }
                Button {
                    objectName: "addMarker"
                    text: Tr.t("menu-item-add-marker")
                    enabled: root.player.duration > 0
                    Layout.minimumHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: text
                    onClicked: root.player.addMarkerAtPlayhead()
                }
            }

            Label {
                visible: root.markerRows.length === 0
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: Tr.t("loops-no-markers")
                color: LentoStyle.textDim
                font.pixelSize: LentoStyle.fontSize
            }

            Repeater {
                objectName: "markerRows"
                model: root.markerRows
                delegate: RowLayout {
                    id: mrow
                    required property var modelData
                    Layout.fillWidth: true
                    Accessible.role: Accessible.ListItem
                    Accessible.name: Tr.t("transport-marker-a11y", { label: modelData.label })

                    Label {
                        text: mrow.modelData.number
                        color: LentoStyle.textDim
                        font.pixelSize: LentoStyle.fontSize
                    }
                    TextField {
                        objectName: "markerRowName"
                        Layout.fillWidth: true
                        Layout.preferredWidth: 60
                        Layout.minimumHeight: LentoStyle.minControl
                        text: mrow.modelData.label
                        font.pixelSize: LentoStyle.fontSize
                        Accessible.name: Tr.t("loops-marker-name-hint")
                        onEditingFinished: {
                            if (text !== mrow.modelData.label)
                                root.player.renameMarker(mrow.modelData.id, text)
                        }
                    }
                    Button {
                        objectName: "jumpMarker"
                        text: mrow.modelData.tText
                        Layout.minimumHeight: LentoStyle.minControl
                        font.pixelSize: LentoStyle.fontSize
                        Accessible.name: Tr.t("qt-marker-go") + " " + mrow.modelData.label
                        onClicked: root.player.seek(mrow.modelData.t)
                    }
                    Button {
                        objectName: "loopToNext"
                        text: "↻"
                        Layout.minimumHeight: LentoStyle.minControl
                        font.pixelSize: LentoStyle.fontSize
                        Accessible.name: Tr.t("loops-loop-to-next") + " " + mrow.modelData.label
                        onClicked: root.player.loopFromMarker(mrow.modelData.id)
                    }
                    Button {
                        objectName: "deleteMarker"
                        text: "✕"
                        Layout.minimumHeight: LentoStyle.minControl
                        font.pixelSize: LentoStyle.fontSize
                        Accessible.name: Tr.t("loops-marker-delete") + " " + mrow.modelData.label
                        onClicked: root.player.deleteMarker(mrow.modelData.id)
                    }
                }
            }

            Label {
                Layout.topMargin: LentoStyle.spacing
                text: Tr.t("qt-practice-heading")
                font.bold: true
                font.pixelSize: LentoStyle.fontSize
                color: LentoStyle.text
                Accessible.role: Accessible.Heading
                Accessible.name: text
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 2
                columnSpacing: LentoStyle.spacing

                Label {
                    text: Tr.t("loops-gap")
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize
                }
                TextField {
                    objectName: "practiceGap"
                    Layout.preferredWidth: 80 * LentoStyle.scale
                    Layout.minimumHeight: LentoStyle.minControl
                    enabled: !root.practice.gapLoop
                    text: String(root.practice.gap)
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: Tr.t("loops-gap")
                    onEditingFinished: root.player.setPractice("gap", text)
                }
                CheckBox {
                    objectName: "practiceGapLoop"
                    palette.windowText: LentoStyle.text
                    Layout.columnSpan: 2
                    text: Tr.t("loops-gap-is-loop-length")
                    Layout.fillWidth: true
                    checked: root.practice.gapLoop
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: text
                    onToggled: root.player.setPractice("gap", checked ? "loop" : String(root.practice.gap))
                }

                Label {
                    text: Tr.t("loops-start-delay")
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize
                }
                TextField {
                    objectName: "practiceDelay"
                    Layout.preferredWidth: 80 * LentoStyle.scale
                    Layout.minimumHeight: LentoStyle.minControl
                    text: String(root.practice.delay)
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: Tr.t("loops-start-delay")
                    onEditingFinished: root.player.setPractice("delay", text)
                }

                Label {
                    text: Tr.t("loops-loop-count")
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize
                }
                SpinBox {
                    objectName: "practicePasses"
                    from: 0
                    to: 999
                    editable: true
                    value: root.practice.passes
                    Layout.minimumHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: Tr.t("loops-loop-count")
                    // The Tab stop is the editor inside; it needs the name too.
                    Component.onCompleted: contentItem.Accessible.name = Tr.t("loops-loop-count")
                    onValueModified: root.player.setPractice("passes", String(value))
                }

                Label {
                    text: Tr.t("settings-rewind")
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize
                }
                TextField {
                    objectName: "practiceRewind"
                    Layout.preferredWidth: 80 * LentoStyle.scale
                    Layout.minimumHeight: LentoStyle.minControl
                    text: String(root.practice.rewind)
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: Tr.t("settings-rewind")
                    onEditingFinished: root.player.setRewindOnStop(parseFloat(text) || 0)
                }
            }
        }
    }
}
