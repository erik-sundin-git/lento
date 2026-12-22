// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The Trainer page of the drawer (SPEC-GUI-014, SPEC-TRAIN-001/002): start, target, step and
// every N, Start/Stop and Reset, what happens at the target, the manual gate, resume and the
// chime. `TrainerModel` reads and writes through `lento_control`'s view and trainer driver.
Item {
    id: root

    property PlayerModel player: null
    readonly property TrainerModel model: trainer

    function act(name: string, value: real): void {
        trainer.act(root.player, name, value)
    }

    Accessible.role: Accessible.Pane
    Accessible.name: Tr.t("drawer-tab-trainer")

    TrainerModel {
        id: trainer
    }

    Connections {
        target: root.player
        function onTicked(): void {
            trainer.sync(root.player)
        }
    }

    Component.onCompleted: trainer.sync(root.player)

    ScrollView {
        anchors.fill: parent
        contentWidth: availableWidth
        clip: true

        ColumnLayout {
            width: parent.width
            spacing: LentoStyle.spacing

            Flow {
                Layout.fillWidth: true
                Layout.margins: LentoStyle.spacing
                spacing: LentoStyle.spacing

                Button {
                    objectName: "toggle"
                    text: trainer.running ? Tr.t("trainer-stop-trainer") : Tr.t("trainer-start-trainer")
                    enabled: trainer.canStart
                    implicitHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: text
                    ToolTip.visible: !trainer.canStart && hovered
                    ToolTip.text: Tr.t("trainer-needs-loop")
                    onClicked: root.act("toggle", 0)
                }
                Button {
                    objectName: "reset"
                    text: Tr.t("trainer-reset-trainer")
                    implicitHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: text
                    onClicked: root.act("reset", 0)
                }
                Button {
                    objectName: "confirm"
                    visible: trainer.gateSpeed >= 0
                    text: Tr.t("trainer-clean-pass")
                    highlighted: trainer.confirmed
                    implicitHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: text
                    onClicked: root.act("confirm", 0)
                }
            }

            Label {
                objectName: "status"
                Layout.fillWidth: true
                Layout.leftMargin: LentoStyle.spacing
                Layout.rightMargin: LentoStyle.spacing
                wrapMode: Text.Wrap
                text: trainer.status
                color: trainer.running ? LentoStyle.accent : LentoStyle.textDim
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text
            }

            ProgressBar {
                objectName: "progress"
                visible: trainer.progress >= 0
                Layout.fillWidth: true
                Layout.leftMargin: LentoStyle.spacing
                Layout.rightMargin: LentoStyle.spacing
                from: 0
                to: 1
                value: Math.max(0, trainer.progress)
                Accessible.name: trainer.status
            }

            GridLayout {
                columns: 1
                Layout.fillWidth: true
                Layout.margins: LentoStyle.spacing
                rowSpacing: LentoStyle.spacing

                Label {
                    text: Tr.t("trainer-start")
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize
                }
                ValueControl {
                    objectName: "start"
                    name: Tr.t("trainer-start")
                    value: trainer.start
                    from: 20
                    to: 200
                    step: 5
                    fineStep: 1
                    defaultValue: 100
                    suffix: " %"
                    onRequested: v => root.act("start", v)
                }
                Label {
                    text: Tr.t("trainer-target")
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize
                }
                ValueControl {
                    objectName: "target"
                    name: Tr.t("trainer-target")
                    value: trainer.target
                    from: 20
                    to: 200
                    step: 5
                    fineStep: 1
                    defaultValue: 100
                    suffix: " %"
                    onRequested: v => root.act("target", v)
                }
                Label {
                    text: Tr.t("trainer-step")
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize
                }
                ValueControl {
                    objectName: "step"
                    name: Tr.t("trainer-step")
                    value: trainer.step
                    from: 0.1
                    to: 50
                    step: 1
                    fineStep: 0.1
                    defaultValue: 5
                    decimals: 1
                    suffix: " %"
                    onRequested: v => root.act("step", v)
                }
                Label {
                    text: Tr.t("trainer-every")
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize
                }
                ValueControl {
                    objectName: "every"
                    name: Tr.t("trainer-every")
                    value: trainer.every
                    from: 1
                    to: 99
                    step: 1
                    defaultValue: 3
                    suffix: " " + Tr.t("trainer-passes-suffix")
                    onRequested: v => root.act("every", v)
                }
            }

            Label {
                visible: trainer.running
                Layout.leftMargin: LentoStyle.spacing
                text: Tr.t("trainer-applies-next-start")
                color: LentoStyle.textDim
                font.pixelSize: LentoStyle.fontSize
            }

            Label {
                Layout.leftMargin: LentoStyle.spacing
                text: Tr.t("trainer-at-target")
                color: LentoStyle.text
                font.pixelSize: LentoStyle.fontSize
            }
            Flow {
                Layout.fillWidth: true
                Layout.leftMargin: LentoStyle.spacing
                Layout.rightMargin: LentoStyle.spacing
                spacing: LentoStyle.spacing

                Repeater {
                    model: ["trainer-at-keep", "trainer-at-stop", "trainer-at-again"]
                    delegate: Button {
                        id: choice
                        required property int index
                        required property string modelData
                        objectName: "at-target-" + index
                        text: Tr.t(modelData)
                        highlighted: trainer.atTarget === index
                        implicitHeight: LentoStyle.minControl
                        font.pixelSize: LentoStyle.fontSize
                        Accessible.name: text
                        Accessible.role: Accessible.RadioButton
                        Accessible.checked: trainer.atTarget === index
                        onClicked: root.act("atTarget", index)
                    }
                }
            }

            CheckBox {
                id: gateBox
                objectName: "gate"
                text: Tr.t("trainer-manual-gate")
                checked: trainer.gate
                Layout.leftMargin: LentoStyle.spacing
                implicitHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text
                ToolTip.visible: hovered
                ToolTip.text: Tr.t("trainer-manual-gate-tip")
                onClicked: {
                    root.act("gate", checked ? 1 : 0)
                    checked = Qt.binding(() => trainer.gate)
                }
            }
            CheckBox {
                id: resumeBox
                objectName: "resume"
                text: Tr.t("trainer-resume")
                checked: trainer.resume
                Layout.leftMargin: LentoStyle.spacing
                implicitHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text
                ToolTip.visible: hovered
                ToolTip.text: Tr.t("trainer-resume-tip")
                onClicked: {
                    root.act("resume", checked ? 1 : 0)
                    checked = Qt.binding(() => trainer.resume)
                }
            }
            CheckBox {
                id: chimeBox
                objectName: "chime"
                text: Tr.t("trainer-chime")
                checked: trainer.chime
                Layout.leftMargin: LentoStyle.spacing
                implicitHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                Accessible.name: text
                onClicked: {
                    root.act("chime", checked ? 1 : 0)
                    checked = Qt.binding(() => trainer.chime)
                }
            }
        }
    }
}
