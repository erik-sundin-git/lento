// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The stem mixer strip under the waveform (SPEC-DSP-041, M7-10): per stem a gain slider, mute
// and solo, second-pass stems (`vocals/lead`) indented below their parent. It shows nothing
// without stems. Every change goes to `PlayerModel.stemsAct`; the rows come from `StemsModel`.
Rectangle {
    id: root

    property PlayerModel player: null
    // The rows as JSON (`stems::rows_json`); tests set it to show a mix without an engine.
    property string rowsJson: stems.rows
    readonly property var rows: {
        try {
            return JSON.parse(rowsJson)
        } catch (e) {
            return []
        }
    }
    readonly property real cellMin: 300 * LentoStyle.scale
    readonly property int columns: Math.max(1, Math.min(rows.length, Math.floor(width / cellMin)))
    readonly property real cellWidth: (width - 2 * LentoStyle.spacing - (columns - 1) * LentoStyle.spacing) / columns

    // Emitted after each command (tests watch it).
    signal acted(string name, int row, real value)

    function act(name: string, row: int, value: real): void {
        if (root.player && root.player.stemsAct(name, row, value))
            stems.sync(root.player)
        root.acted(name, row, value)
    }

    visible: rows.length > 0
    implicitHeight: visible ? flow.implicitHeight + 2 * LentoStyle.spacing : 0
    color: LentoStyle.panel
    Accessible.role: Accessible.Pane
    Accessible.name: Tr.t("qt-stems-strip")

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

    Flow {
        id: flow
        x: LentoStyle.spacing
        y: LentoStyle.spacing
        width: root.width - 2 * LentoStyle.spacing
        spacing: LentoStyle.spacing

        Repeater {
            model: root.rows
            delegate: RowLayout {
                id: cell
                required property var modelData
                required property int index
                width: root.cellWidth
                spacing: LentoStyle.spacing

                Label {
                    Layout.preferredWidth: 84 * LentoStyle.scale
                    Layout.leftMargin: cell.modelData.depth * 12 * LentoStyle.scale
                    text: (cell.modelData.depth > 0 ? "↳ " : "") + cell.modelData.label
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize
                    elide: Text.ElideRight
                    Accessible.ignored: true
                }
                Slider {
                    id: slider
                    objectName: "stem-gain-" + cell.index
                    // The window-level key actions stay out of the slider's way.
                    property bool ownsKeys: true
                    Layout.fillWidth: true
                    Layout.preferredHeight: LentoStyle.minControl
                    from: -60
                    to: 6
                    stepSize: 1
                    snapMode: Slider.SnapAlways
                    Accessible.name: Tr.t("stems-fader", { name: cell.modelData.label })
                    Accessible.role: Accessible.Slider
                    Accessible.description: cell.modelData.gainText
                    onMoved: root.act("gain", cell.index, value)

                    Binding {
                        target: slider
                        property: "value"
                        value: cell.modelData.gain
                        when: !slider.pressed
                    }
                    TapHandler {
                        acceptedButtons: Qt.LeftButton
                        onDoubleTapped: root.act("gain", cell.index, 0)
                    }
                }
                Label {
                    Layout.preferredWidth: 48 * LentoStyle.scale
                    text: cell.modelData.gainText
                    color: LentoStyle.textDim
                    font.family: "monospace"
                    font.pixelSize: LentoStyle.fontSize * 0.85
                    horizontalAlignment: Text.AlignRight
                    Accessible.ignored: true
                }
                ToggleButton {
                    objectName: "stem-mute-" + cell.index
                    text: "M"
                    on: cell.modelData.mute
                    Accessible.name: Tr.t("stems-mute", { name: cell.modelData.label })
                    onClicked: root.act("mute", cell.index, 0)
                }
                ToggleButton {
                    objectName: "stem-solo-" + cell.index
                    text: "S"
                    on: cell.modelData.solo
                    Accessible.name: Tr.t("stems-solo", { name: cell.modelData.label })
                    onClicked: root.act("solo", cell.index, 0)
                }
            }
        }
    }
}
