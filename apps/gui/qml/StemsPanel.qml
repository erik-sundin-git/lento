// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The Stems page of the drawer (SPEC-DSP-041, M7-04): split the song with a chosen model (with
// progress and cancel, and the cache status), split one stem again with a second-pass profile,
// reset the mix and apply its presets. The faders are in the strip under the waveform.
Item {
    id: root

    property PlayerModel player: null
    readonly property StemsModel model: stems
    readonly property bool hasSong: player !== null && (player.state === "ready" || player.state === "playing"
                                                        || player.state === "paused")
    function parse(json: string): var {
        try {
            return JSON.parse(json)
        } catch (e) {
            return []
        }
    }
    readonly property var rows: parse(stems.rows)
    // The stems of the model itself (second-pass stems cannot be split again), with their row.
    readonly property var parents: rows.map((r, i) => ({ label: r.label, row: i, depth: r.depth })).filter(r => r.depth === 0)
    readonly property var profiles: parse(stems.profiles)

    function act(name: string, row: int, value: real): void {
        if (root.player && root.player.stemsAct(name, row, value))
            stems.sync(root.player)
    }

    Accessible.role: Accessible.Pane
    Accessible.name: Tr.t("drawer-tab-stems")

    StemsModel {
        id: stems
    }

    Connections {
        target: root.player
        function onTicked(): void {
            stems.sync(root.player)
        }
    }

    onPlayerChanged: stems.sync(root.player)
    Component.onCompleted: stems.sync(root.player)

    component Caption: Label {
        Layout.fillWidth: true
        color: LentoStyle.text
        font.pixelSize: LentoStyle.fontSize
        wrapMode: Text.WordWrap
    }
    component Action: Button {
        implicitHeight: LentoStyle.minControl
        font.pixelSize: LentoStyle.fontSize
        Accessible.name: text
    }

    ScrollView {
        anchors.fill: parent
        contentWidth: availableWidth
        clip: true

        ColumnLayout {
            width: parent.width
            spacing: LentoStyle.spacing

            Caption {
                Layout.margins: LentoStyle.spacing
                objectName: "stemsStatus"
                text: root.hasSong ? stems.cacheText : Tr.t("stems-open-song")
                Accessible.name: text
            }

            // Not busy and without stems: choose a model and split.
            ColumnLayout {
                Layout.fillWidth: true
                Layout.leftMargin: LentoStyle.spacing
                Layout.rightMargin: LentoStyle.spacing
                visible: !stems.busy && !stems.loaded
                spacing: LentoStyle.spacing

                Caption {
                    text: Tr.t("stems-choose-model")
                }
                ComboBox {
                    id: backend
                    objectName: "stemsBackend"
                    Layout.fillWidth: true
                    Layout.preferredHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    model: root.parse(stems.backends)
                    Accessible.name: Tr.t("stems-choose-model")
                }
                Action {
                    objectName: "stemsSplit"
                    text: Tr.t("stems-split")
                    enabled: root.hasSong && backend.count > 0
                    onClicked: root.act("split", 0, backend.currentIndex)
                }
                Action {
                    objectName: "stemsDownload"
                    visible: stems.downloadText !== ""
                    text: stems.downloadText
                    onClicked: root.act("download", 0, backend.currentIndex)
                }
            }

            // A job is running.
            ColumnLayout {
                Layout.fillWidth: true
                Layout.leftMargin: LentoStyle.spacing
                Layout.rightMargin: LentoStyle.spacing
                visible: stems.busy
                spacing: LentoStyle.spacing

                Caption {
                    objectName: "stemsStage"
                    text: stems.stageText
                }
                ProgressBar {
                    objectName: "stemsProgress"
                    Layout.fillWidth: true
                    from: 0
                    to: 1
                    value: stems.progress
                    indeterminate: stems.progress === 0
                    Accessible.name: stems.stageText
                }
                Action {
                    objectName: "stemsCancel"
                    text: Tr.t("stems-cancel")
                    onClicked: root.act("cancel", 0, 0)
                }
            }

            Caption {
                Layout.leftMargin: LentoStyle.spacing
                Layout.rightMargin: LentoStyle.spacing
                objectName: "stemsError"
                visible: stems.error !== ""
                text: stems.error
                color: LentoStyle.dark ? "#ff8a80" : "#b3261e"
                Accessible.name: text
            }

            // Stems are loaded: split one again, reset, presets.
            ColumnLayout {
                Layout.fillWidth: true
                Layout.leftMargin: LentoStyle.spacing
                Layout.rightMargin: LentoStyle.spacing
                visible: stems.loaded && !stems.busy
                spacing: LentoStyle.spacing

                Caption {
                    text: Tr.t("stems-resplit-stem")
                }
                ComboBox {
                    id: parentBox
                    objectName: "stemsParent"
                    Layout.fillWidth: true
                    Layout.preferredHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    model: root.parents.map(p => p.label)
                    Accessible.name: Tr.t("stems-resplit-stem")
                }
                Caption {
                    text: Tr.t("stems-resplit-profile")
                }
                ComboBox {
                    id: profile
                    objectName: "stemsProfile"
                    Layout.fillWidth: true
                    Layout.preferredHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    model: root.profiles
                    Accessible.name: Tr.t("stems-resplit-profile")
                }
                Action {
                    objectName: "stemsResplit"
                    text: Tr.t("stems-resplit")
                    enabled: parentBox.count > 0 && profile.count > 0
                    onClicked: root.act("resplit", root.parents[parentBox.currentIndex].row, profile.currentIndex)
                }

                Caption {
                    text: Tr.t("stems-presets")
                }
                Flow {
                    Layout.fillWidth: true
                    spacing: LentoStyle.spacing

                    Action {
                        objectName: "stemsReset"
                        text: Tr.t("stems-reset")
                        onClicked: root.act("reset", 0, 0)
                    }
                    Repeater {
                        model: root.parse(stems.presets)
                        delegate: Action {
                            required property string modelData
                            required property int index
                            objectName: "stemsPreset-" + index
                            text: modelData
                            onClicked: root.act("preset", 0, index + 1)
                        }
                    }
                }
            }
        }
    }
}
