// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.lento.app

// The detail waveform (qt6-rewrite-plan section 3): the C++ `WaveformItem` draws the bars from
// `WaveModel`; loop shading, A/B edges and the playhead are plain items on top, positioned from
// the model's view (song seconds to x). The loop is drawn dim while looping is off
// (SPEC-GUI-010 AC8). Nothing is drawn without a song.
Item {
    id: root

    required property PlayerModel player
    readonly property WaveModel model: wave
    readonly property bool hasSong: root.player.duration > 0
    readonly property bool hasLoop: hasSong && root.player.loopA >= 0 && root.player.loopB > root.player.loopA
    readonly property color loopColor: root.player.loopOn ? LentoStyle.accent : LentoStyle.textDim

    // Song seconds to x in this item (may lie outside it).
    function xAt(t: real): real {
        return (t - wave.viewStart) / wave.secsPerPx
    }

    clip: true
    Accessible.role: Accessible.Slider
    Accessible.name: Tr.t("transport-waveform", Tr.revision)

    WaveModel {
        id: wave
        width: root.width
    }

    Connections {
        target: root.player
        function onTicked() { wave.sync(root.player) }
    }

    // Loop shading, behind the bars.
    Rectangle {
        visible: root.hasLoop
        x: root.xAt(root.player.loopA)
        width: root.xAt(root.player.loopB) - x
        height: root.height
        color: Qt.rgba(root.loopColor.r, root.loopColor.g, root.loopColor.b, 0.18)
    }

    WaveformItem {
        anchors.fill: parent
        model: wave
        color: LentoStyle.waveFill
    }

    Repeater {
        model: root.hasLoop ? [root.player.loopA, root.player.loopB] : []
        Rectangle {
            required property real modelData
            x: Math.round(root.xAt(modelData)) - width / 2
            width: 2
            height: root.height
            color: root.loopColor
        }
    }

    Rectangle {
        visible: root.hasSong
        x: Math.round(root.xAt(root.player.position)) - width / 2
        width: 2
        height: root.height
        color: LentoStyle.playhead
    }
}
