// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import org.lento.app

// The overview strip (SPEC-GUI-002): the whole song, the loop, the playhead and a rectangle
// for what the detail view shows. Press or drag jumps there (seek, and the detail view centres
// on it). It has its own `WaveModel`, always zoomed to the whole song.
Item {
    id: root

    required property PlayerModel player
    /// The detail view's model (its view is the rectangle).
    required property WaveModel detail
    readonly property WaveModel model: ov
    readonly property bool hasSong: root.player.duration > 0

    function xAt(t: real): real {
        return t / ov.secsPerPx
    }
    function fit() {
        if (root.hasSong && Math.abs(ov.secsPerPx * ov.width - root.player.duration) > 0.01)
            ov.zoomToSong()
    }
    function jump(x: real) {
        const t = Math.max(0, Math.min(root.player.duration, ov.timeAt(x)))
        root.player.seek(t)
        root.detail.centerOn(t)
    }

    clip: true
    onWidthChanged: root.fit()
    Accessible.role: Accessible.Slider
    Accessible.name: Tr.t("qt-waveform-overview")
    // The value interface of a slider reads these.
    property real spokenPos: 0 // throttled by `Waveform`
    readonly property real value: root.spokenPos
    readonly property real minimumValue: 0
    readonly property real maximumValue: root.player.duration

    WaveModel {
        id: ov
        width: root.width
    }

    Connections {
        target: root.player
        function onTicked() {
            ov.sync(root.player)
            root.fit()
        }
    }

    Rectangle {
        anchors.fill: parent
        color: LentoStyle.panel
    }

    WaveformItem {
        anchors.fill: parent
        model: ov
        color: LentoStyle.waveFill
    }

    Rectangle {
        visible: root.hasSong && root.player.loopA >= 0 && root.player.loopB > root.player.loopA
        x: root.xAt(root.player.loopA)
        width: root.xAt(root.player.loopB) - x
        height: root.height
        color: Qt.rgba(LentoStyle.accent.r, LentoStyle.accent.g, LentoStyle.accent.b,
                       root.player.loopOn ? 0.3 : 0.12)
    }

    // The detail view's extent.
    Rectangle {
        visible: root.hasSong
        x: root.xAt(root.detail.viewStart)
        width: Math.max(2, root.detail.secsPerPx * root.detail.width / ov.secsPerPx)
        height: root.height
        color: "transparent"
        border.color: LentoStyle.text
        border.width: 1
        opacity: 0.8
    }

    Rectangle {
        visible: root.hasSong
        x: Math.round(root.xAt(root.player.position)) - width / 2
        width: 2
        height: root.height
        color: LentoStyle.playhead
    }

    MouseArea {
        anchors.fill: parent
        enabled: root.hasSong
        onPressed: m => {
            root.player.setDragging(true)
            root.jump(m.x)
        }
        onPositionChanged: m => {
            if (pressed)
                root.jump(m.x)
        }
        onReleased: root.player.setDragging(false)
        onCanceled: root.player.setDragging(false)
    }
}
