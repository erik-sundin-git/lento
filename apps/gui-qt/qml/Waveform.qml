// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import org.lento.app

// The detail waveform (qt6-rewrite-plan section 3): the C++ `WaveformItem` draws the bars from
// `WaveModel`; loop shading, A/B edges and the playhead are plain items on top, positioned from
// the model's view (song seconds to x). The loop is drawn dim while looping is off
// (SPEC-GUI-010 AC8). Nothing is drawn without a song.
Item {
    id: root

    required property PlayerModel playerModel
    readonly property WaveModel model: wave
    readonly property bool hasSong: root.playerModel.duration > 0
    // The loop as drawn: the one being dragged (preview), else the player's.
    readonly property bool previewing: wave.previewA >= 0
    readonly property real shownA: root.previewing ? wave.previewA : root.playerModel.loopA
    readonly property real shownB: root.previewing ? wave.previewB : root.playerModel.loopB
    readonly property bool hasLoop: hasSong && root.shownA >= 0 && root.shownB > root.shownA
    readonly property real tabSize: 24 // logical px, same as `wave_input::TAB_PX`
    readonly property real overviewHeight: 44
    readonly property color loopColor: root.playerModel.loopOn || root.previewing ? LentoStyle.accent : LentoStyle.textDim

    // Song seconds to x in this item (may lie outside it).
    function xAt(t: real): real {
        return (t - wave.viewStart) / wave.secsPerPx
    }

    // Time as a screen reader says it ("0:12.5"): m:ss.d.
    function spoken(secs: real): string {
        const ds = Math.round(Math.max(0, secs) * 10)
        const m = Math.floor(ds / 600)
        const s = Math.floor(ds / 10) % 60
        return m + ":" + (s < 10 ? "0" : "") + s + "." + (ds % 10)
    }

    clip: true
    // The playhead proxy (SPEC-GUI-031): a slider whose value is the position; the A/B and
    // marker proxies are children below. Arrow keys stay with the window key map.
    activeFocusOnTab: true
    Accessible.role: Accessible.Slider
    Accessible.name: Tr.t("transport-waveform")
    // The slider's numeric value, which the Qt value interface reads from these properties.
    readonly property real value: root.spokenPos
    // The position a screen reader sees: while playing it moves once a second (a value change
    // per tick would make Orca talk all the time), else at once; a seek jumps at once.
    property real spokenPos: root.playerModel.position
    property alias spokenChanges: spokenCount.n
    QtObject {
        id: spokenCount
        property int n: 0
    }
    onSpokenPosChanged: spokenCount.n += 1
    Timer {
        interval: 1000
        repeat: true
        running: root.playerModel.playing
        onTriggered: root.spokenPos = root.playerModel.position
    }
    Connections {
        target: root.playerModel
        function onPositionChanged() {
            if (!root.playerModel.playing || Math.abs(root.playerModel.position - root.spokenPos) > 5)
                root.spokenPos = root.playerModel.position
        }
        function onPlayingChanged() { root.spokenPos = root.playerModel.position }
    }
    readonly property real minimumValue: 0
    readonly property real maximumValue: root.playerModel.duration
    readonly property real stepSize: 1
    Accessible.onIncreaseAction: root.playerModel.seek(Math.min(root.playerModel.duration, root.playerModel.position + 1))
    Accessible.onDecreaseAction: root.playerModel.seek(Math.max(0, root.playerModel.position - 1))

    // The playhead as text for a screen reader walking the tree ("Playhead 0:12.5").
    Item {
        visible: root.hasSong
        Accessible.role: Accessible.StaticText
        Accessible.name: Tr.t("transport-playhead") + " " + root.spoken(root.spokenPos)
    }

    // Loop A and B as named items (they exist only with a loop), pressing one seeks to it.
    Repeater {
        model: root.hasLoop ? [true, false] : []
        Item {
            id: edge
            required property bool modelData
            readonly property real at: modelData ? root.shownA : root.shownB
            Accessible.role: Accessible.Button
            Accessible.name: Tr.t(modelData ? "transport-loop-a" : "transport-loop-b") + " " + root.spoken(at)
            Accessible.onPressAction: root.playerModel.seek(at)
        }
    }

    // Visible focus ring (keyboard focus on the waveform).
    Rectangle {
        anchors.fill: parent
        z: 10
        visible: root.activeFocus
        color: "transparent"
        border.color: LentoStyle.accent
        border.width: 2
    }

    // The session's markers, the dragged one at its preview time (`WaveModel.markersJson`).
    readonly property var markers: JSON.parse(wave.markersJson || "[]")

    WaveModel {
        id: wave
        width: root.width
        height: detail.height
    }

    Connections {
        target: root.playerModel
        function onTicked() { wave.sync(root.playerModel) }
    }

    Overview {
        id: overview
        spokenPos: root.spokenPos
        player: root.playerModel
        detail: wave
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        height: root.overviewHeight
    }

    // The detail view.
    Item {
        id: detail
        anchors.top: overview.bottom
        anchors.topMargin: 2
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        clip: true

        // Loop shading, behind the bars.
        Rectangle {
            visible: root.hasLoop
            x: root.xAt(root.shownA)
            width: root.xAt(root.shownB) - x
            height: detail.height
            color: Qt.rgba(root.loopColor.r, root.loopColor.g, root.loopColor.b, 0.18)
        }

        WaveformItem {
            anchors.fill: parent
            model: wave
            color: LentoStyle.waveFill
        }

        Repeater {
            model: root.hasLoop ? [root.shownA, root.shownB] : []
            Rectangle {
                required property real modelData
                x: Math.round(root.xAt(modelData)) - width / 2
                width: 2
                height: detail.height
                color: root.loopColor
            }
        }

        Rectangle {
            visible: root.hasSong
            x: Math.round(root.xAt(root.playerModel.position)) - width / 2
            width: 2
            height: detail.height
            color: LentoStyle.playhead
        }

        // A/B tabs: the grab area is the tab and a band around the line, not only the line.
        Repeater {
            model: root.hasLoop ? [true, false] : []
            Rectangle {
                id: tab
                required property bool modelData
                readonly property real edge: Math.round(root.xAt(modelData ? root.shownA : root.shownB))
                x: modelData ? edge : edge - width
                width: root.tabSize
                height: root.tabSize
                radius: 2
                color: root.loopColor
                Text {
                    anchors.centerIn: parent
                    text: tab.modelData ? "A" : "B"
                    color: LentoStyle.onAccent
                    font.pixelSize: LentoStyle.fontSize
                    font.bold: true
                }
            }
        }

        // Markers (SPEC-GUI-013 AC1): a line, a diamond and the label in the bottom strip.
        // Hit-testing is `WaveModel` (8 px around the line, bottom 26 px), not these items.
        Repeater {
            model: root.hasSong ? root.markers : []
            Item {
                id: mark
                required property var modelData
                readonly property real edge: Math.round(root.xAt(modelData.t))
                visible: edge > -200 && edge < detail.width + 8
                Accessible.role: Accessible.Button
                Accessible.name: Tr.t("transport-marker-a11y", { label: modelData.label }) + " " + root.spoken(modelData.t)
                Accessible.onPressAction: root.playerModel.seek(modelData.t)
                Rectangle {
                    x: mark.edge - 0.5
                    width: 1
                    height: detail.height
                    color: Qt.rgba(LentoStyle.text.r, LentoStyle.text.g, LentoStyle.text.b, 0.45)
                }
                Rectangle {
                    x: mark.edge - 6
                    y: detail.height - 13 - 6
                    width: 12
                    height: 12
                    rotation: 45
                    color: LentoStyle.text
                    border.color: LentoStyle.bg
                    border.width: 1
                }
                Text {
                    x: mark.edge + 9
                    y: detail.height - 13 - height / 2
                    text: mark.modelData.label
                    color: LentoStyle.text
                    font.pixelSize: LentoStyle.fontSize * 0.85
                }
            }
        }

        WaveInput {
            anchors.fill: parent
            wave: root.model
            player: root.playerModel
            onRenameRequested: id => rename.open(id)
        }
    }

    // Rename a marker (double-click or the context menu).
    Dialog {
        id: rename
        objectName: "renameMarker"
        property string markerId: ""
        function open(id: string): void {
            markerId = id
            for (const m of root.markers)
                if (m.id === id)
                    field.text = m.label
            visible = true
            field.forceActiveFocus()
            field.selectAll()
        }
        anchors.centerIn: parent
        modal: true
        title: Tr.t("app-rename-marker")
        standardButtons: Dialog.Ok | Dialog.Cancel
        onAccepted: root.playerModel.renameMarker(markerId, field.text)
        TextField {
            id: field
            implicitWidth: 260
            Accessible.name: Tr.t("loops-marker-name-hint")
            onAccepted: rename.accept()
        }
    }
}
