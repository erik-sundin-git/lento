// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The EQ & Mix page of the drawer (SPEC-GUI-014, SPEC-DSP-010..012, SPEC-PLAY-050..052,
// SPEC-DSP-030 AC4): ten band sliders, preamp, bypass, presets, balance, channel mode, volume,
// limiter with a gain-reduction meter. `MixModel` sends every change as a `MixAction`.
Item {
    id: root

    property PlayerModel player: null
    readonly property MixModel model: mix

    function act(name: string, value: real): void {
        mix.act(root.player, name, value)
    }

    // `+3.5` / `0` / `-6`.
    function dbText(db: real): string {
        return db === 0 ? "0" : (db > 0 ? "+" : "") + db.toFixed(1)
    }

    Accessible.role: Accessible.Pane
    Accessible.name: Tr.t("drawer-tab-eq")

    MixModel {
        id: mix
    }

    Connections {
        target: root.player
        function onTicked(): void {
            mix.sync(root.player)
        }
    }

    Component.onCompleted: mix.sync(root.player)

    component Toggle: Button {
        property bool on: false
        highlighted: on
        implicitHeight: LentoStyle.minControl
        font.pixelSize: LentoStyle.fontSize
        Accessible.name: text
        Accessible.role: Accessible.CheckBox
        Accessible.checkable: true
        Accessible.checked: on
    }

    component Caption: Label {
        color: LentoStyle.text
        font.pixelSize: LentoStyle.fontSize
    }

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

                Toggle {
                    objectName: "eqOn"
                    text: Tr.t("mix-eq-on")
                    on: mix.eqOn
                    onClicked: root.act("eqOn", 0)
                }
                Toggle {
                    objectName: "bypass"
                    text: Tr.t("mix-bypass-all")
                    on: mix.bypass
                    onClicked: root.act("bypass", 0)
                }
                Toggle {
                    objectName: "formant"
                    text: Tr.t("mix-formant")
                    on: mix.formant
                    onClicked: root.act("formant", 0)
                }
                Button {
                    objectName: "presets"
                    text: Tr.t("mix-presets")
                    implicitHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: text
                    onClicked: presetMenu.popup()

                    Menu {
                        id: presetMenu
                        Repeater {
                            model: mix.presetCount()
                            delegate: MenuItem {
                                required property int index
                                objectName: "preset-" + index
                                text: mix.presetName(index)
                                font.pixelSize: LentoStyle.fontSize
                                Accessible.name: text
                                onTriggered: root.act("preset", index)
                            }
                        }
                    }
                }
                Button {
                    objectName: "autoPreamp"
                    text: Tr.t("mix-auto-preamp")
                    implicitHeight: LentoStyle.minControl
                    font.pixelSize: LentoStyle.fontSize
                    Accessible.name: text
                    onClicked: root.act("autoPreamp", 0)
                }
            }

            GridLayout {
                columns: 5
                Layout.fillWidth: true
                Layout.leftMargin: LentoStyle.spacing
                Layout.rightMargin: LentoStyle.spacing
                columnSpacing: LentoStyle.spacing
                rowSpacing: LentoStyle.spacing

                Repeater {
                    model: 10
                    delegate: ColumnLayout {
                        id: band
                        required property int index
                        readonly property real gain: mix.bands[index] ?? 0
                        readonly property string label: mix.bandLabel(index)
                        Layout.fillWidth: true
                        Layout.alignment: Qt.AlignTop
                        spacing: 2

                        Label {
                            Layout.alignment: Qt.AlignHCenter
                            text: band.label
                            color: LentoStyle.textDim
                            font.pixelSize: LentoStyle.fontSize * 0.8
                        }
                        Slider {
                            id: slider
                            objectName: "band-" + band.index
                            // The window-level key actions stay out of the slider's way.
                            property bool ownsKeys: true
                            Layout.alignment: Qt.AlignHCenter
                            Layout.preferredHeight: 96 * LentoStyle.scale
                            Layout.preferredWidth: LentoStyle.minControl
                            orientation: Qt.Vertical
                            from: -12
                            to: 12
                            stepSize: 0.5
                            snapMode: Slider.SnapAlways
                            Accessible.name: Tr.t("mix-band-gain", { name: band.label, value: root.dbText(band.gain) })
                            Accessible.role: Accessible.Slider
                            onMoved: root.act("band" + band.index, value)

                            Binding {
                                target: slider
                                property: "value"
                                value: band.gain
                                when: !slider.pressed
                            }
                            TapHandler {
                                acceptedButtons: Qt.LeftButton
                                onDoubleTapped: root.act("band" + band.index, 0)
                            }
                        }
                        Label {
                            Layout.alignment: Qt.AlignHCenter
                            text: root.dbText(band.gain)
                            color: LentoStyle.text
                            font.family: "monospace"
                            font.pixelSize: LentoStyle.fontSize * 0.85
                        }
                    }
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                Layout.margins: LentoStyle.spacing
                spacing: LentoStyle.spacing

                Caption {
                    text: Tr.t("mix-preamp")
                }
                ValueControl {
                    objectName: "preamp"
                    name: Tr.t("mix-preamp")
                    value: mix.preamp
                    from: -12
                    to: 6
                    step: 0.5
                    defaultValue: 0
                    decimals: 1
                    suffix: " dB"
                    showSign: true
                    badge: Tr.t("mix-preamp-badge")
                    onRequested: v => root.act("preamp", v)
                }
                Caption {
                    text: Tr.t("mix-balance")
                }
                ValueControl {
                    objectName: "balance"
                    name: Tr.t("mix-balance")
                    value: mix.balance
                    from: -100
                    to: 100
                    step: 10
                    fineStep: 1
                    defaultValue: 0
                    showSign: true
                    badge: Tr.t("mix-balance-badge")
                    onRequested: v => root.act("balance", v)
                }
                Caption {
                    text: Tr.t("mix-volume")
                }
                RowLayout {
                    spacing: LentoStyle.spacing
                    ValueControl {
                        objectName: "volume"
                        name: Tr.t("mix-volume")
                        value: mix.volume
                        from: -60
                        to: 12
                        step: 1
                        fineStep: 0.5
                        defaultValue: 0
                        decimals: 1
                        suffix: " dB"
                        showSign: true
                        badge: Tr.t("mix-volume-badge")
                        onRequested: v => root.act("volume", v)
                    }
                    Label {
                        visible: mix.muted
                        text: Tr.t("mix-mute")
                        color: LentoStyle.accent
                        font.pixelSize: LentoStyle.fontSize
                    }
                }
            }

            Caption {
                Layout.leftMargin: LentoStyle.spacing
                text: Tr.t("mix-channels")
            }
            Flow {
                Layout.fillWidth: true
                Layout.leftMargin: LentoStyle.spacing
                Layout.rightMargin: LentoStyle.spacing
                spacing: LentoStyle.spacing

                Repeater {
                    model: mix.modeCount()
                    delegate: Toggle {
                        required property int index
                        objectName: "mode-" + index
                        text: mix.modeName(index)
                        on: mix.mode === index
                        Accessible.role: Accessible.RadioButton
                        onClicked: root.act("mode", index)
                    }
                }
                Toggle {
                    objectName: "mono"
                    text: Tr.t("mix-mono-processing")
                    on: mix.mono
                    onClicked: root.act("mono", 0)
                }
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.margins: LentoStyle.spacing
                spacing: LentoStyle.spacing

                Toggle {
                    objectName: "limiter"
                    text: Tr.t("mix-limiter")
                    on: mix.limiter
                    onClicked: root.act("limiter", 0)
                }
                Rectangle {
                    id: meter
                    objectName: "meter"
                    Layout.preferredWidth: 120 * LentoStyle.scale
                    Layout.preferredHeight: 16 * LentoStyle.scale
                    color: "transparent"
                    radius: LentoStyle.radius
                    border.width: 1
                    border.color: LentoStyle.border
                    Accessible.role: Accessible.ProgressBar
                    Accessible.name: Tr.t("mix-gain-reduction", { value: mix.gr.toFixed(1) })

                    Rectangle {
                        width: parent.width * Math.max(0, Math.min(1, mix.gr / 12))
                        height: parent.height
                        radius: LentoStyle.radius
                        color: LentoStyle.accent
                    }
                }
                Label {
                    text: mix.gr.toFixed(1) + " dB"
                    color: LentoStyle.textDim
                    font.pixelSize: LentoStyle.fontSize
                }
                Rectangle {
                    objectName: "clip"
                    Layout.preferredWidth: 16 * LentoStyle.scale
                    Layout.preferredHeight: 16 * LentoStyle.scale
                    radius: width / 2
                    color: mix.clip ? "#e03030" : LentoStyle.border
                    Accessible.role: Accessible.StaticText
                    Accessible.name: mix.clip ? Tr.t("mix-clip-on") : Tr.t("mix-clip-off")
                }
            }
        }
    }
}
