// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The transport bar (SPEC-GUI-001 regions 4 and 5): go to start, back, play/pause, stop,
// forward, go to end, loop, the time readout, speed and pitch. Everything goes through
// `PlayerModel`; the controls only show what the model says.
Rectangle {
    id: root

    required property PlayerModel player
    // Stage mode (Q13): bigger targets (at least 64 px).
    property bool stage: false

    readonly property bool hasSong: player.state === "ready" || player.state === "playing"
                                    || player.state === "paused"
    // Pitch as whole semitones plus cents (-99..99, same sign), like the egui fields.
    readonly property int totalCents: Math.round(player.pitch * 100)
    readonly property int semitones: Math.trunc(totalCents / 100)
    readonly property int cents: totalCents - semitones * 100

    implicitHeight: grid.implicitHeight + 2 * LentoStyle.spacing
    color: LentoStyle.panel
    Accessible.role: Accessible.ToolBar
    Accessible.name: Tr.t("qt-transport-bar")

    // m:ss.fff, the readout of SPEC-GUI-001.
    function clock(secs: real): string {
        const ms = Math.round(Math.max(0, secs) * 1000)
        const m = Math.floor(ms / 60000)
        const s = Math.floor(ms / 1000) % 60
        return m + ":" + (s < 10 ? "0" : "") + s + "." + String(ms % 1000).padStart(3, "0")
    }

    function stop(): void {
        player.pause()
        player.seek(0)
    }

    component Btn: Button {
        id: btn
        Layout.preferredWidth: root.stage ? LentoStyle.stageControl : LentoStyle.minControl
        Layout.preferredHeight: root.stage ? LentoStyle.stageControl : LentoStyle.minControl
        // In stage mode the targets never shrink below their size (the row overflows instead).
        Layout.minimumWidth: root.stage ? LentoStyle.stageControl : -1
        Layout.minimumHeight: root.stage ? LentoStyle.stageControl : -1
        enabled: root.hasSong
        font.pixelSize: root.stage ? LentoStyle.stageLabel : LentoStyle.fontSize
        Accessible.name: ToolTip.text
        Accessible.role: Accessible.Button
        ToolTip.visible: hovered
        ToolTip.delay: 600
        // Q22: drawn icon (kind), not a font glyph; buttons with `text` keep the label.
        property string iconKind: ""
        MediaIcon {
            anchors.centerIn: parent
            visible: btn.iconKind !== ""
            kind: btn.iconKind
            size: btn.font.pixelSize
            color: btn.enabled ? LentoStyle.text : LentoStyle.textDim
        }
    }

    // Narrow (a large UI scale or a small window): the value controls move to a second row
    // and wrap there, so nothing is cut off at the right edge (Q27).
    readonly property real valuesWidth: speed.implicitWidth + semis.implicitWidth
                                        + centsCtl.implicitWidth + bpmCtl.implicitWidth
                                        + tapBtn.implicitWidth + 4 * LentoStyle.spacing
    readonly property bool narrow: row.implicitWidth + valuesWidth + 3 * LentoStyle.spacing
                                   > width

    GridLayout {
        id: grid
        anchors.fill: parent
        anchors.margins: LentoStyle.spacing
        columns: root.narrow ? 1 : 2
        columnSpacing: LentoStyle.spacing
        rowSpacing: LentoStyle.spacing

    RowLayout {
        id: row
        Layout.fillWidth: true
        spacing: LentoStyle.spacing

        Btn {
            iconKind: "prev"
            ToolTip.text: Tr.t("transport-go-to-start")
            onClicked: root.player.seek(0)
        }
        Btn {
            iconKind: "back"
            ToolTip.text: Tr.t("transport-back-2s")
            onClicked: root.player.seek(Math.max(0, root.player.position - 2))
        }
        Btn {
            id: playPause
            objectName: "playPause"
            iconKind: root.player.playing ? "pause" : "play"
            ToolTip.text: root.player.playing ? Tr.t("transport-pause") : Tr.t("transport-play")
            onClicked: root.player.togglePlay()
        }
        Btn {
            objectName: "stop"
            iconKind: "stop"
            ToolTip.text: Tr.t("qt-transport-stop")
            onClicked: root.stop()
        }
        Btn {
            iconKind: "fwd"
            ToolTip.text: Tr.t("transport-forward-2s")
            onClicked: root.player.seek(Math.min(root.player.duration, root.player.position + 2))
        }
        Btn {
            iconKind: "next"
            ToolTip.text: Tr.t("transport-go-to-end")
            onClicked: root.player.seek(root.player.duration)
        }
        Btn {
            id: loopButton
            objectName: "loop"
            text: "↻"
            checkable: true
            checked: root.player.loopOn
            enabled: root.hasSong && root.player.loopA >= 0 && root.player.loopB >= 0
            ToolTip.text: Tr.t("transport-loop")
            // The model is the truth: undo the button's own toggle and ask for the new state.
            onToggled: {
                const on = checked
                checked = Qt.binding(() => root.player.loopOn)
                root.player.setLoopOn(on)
            }
        }

        Label {
            objectName: "time"
            text: root.clock(root.player.position) + " / " + root.clock(root.player.duration)
            font.pixelSize: LentoStyle.fontSize * 1.4
            font.family: "monospace"
            color: LentoStyle.text
            Layout.leftMargin: LentoStyle.spacing
            Accessible.name: Tr.t("qt-transport-time")
            Accessible.role: Accessible.StaticText
        }

        // Q10: the detected key and the key after the pitch shift.
        KeyLabel {
            objectName: "keyLabel"
            player: root.player
            Layout.leftMargin: LentoStyle.spacing
        }

    }

    Flow {
        id: values
        Layout.fillWidth: root.narrow
        Layout.preferredWidth: root.valuesWidth
        Layout.preferredHeight: childrenRect.height
        Layout.alignment: Qt.AlignRight | Qt.AlignVCenter
        spacing: LentoStyle.spacing

        ValueControl {
            id: speed
            objectName: "speed"
            enabled: root.hasSong
            name: Tr.t("value-speed")
            value: root.player.speed
            from: 20
            to: 200
            step: 5
            fineStep: 1
            defaultValue: 100
            decimals: 1
            compactDecimals: true
            suffix: "%"
            xFactor: 100
            badge: Tr.t("value-speed-badge")
            onRequested: v => root.player.setSpeed(v)
        }

        ValueControl {
            id: semis
            objectName: "semitones"
            enabled: root.hasSong
            name: Tr.t("value-semitones")
            value: root.semitones
            from: -12
            to: 12
            step: 1
            defaultValue: 0
            suffix: " st"
            showSign: true
            badge: Tr.t("value-pitch-badge")
            onRequested: v => root.player.setPitch(v + root.cents / 100)
        }

        ValueControl {
            id: centsCtl
            objectName: "cents"
            enabled: root.hasSong
            name: Tr.t("value-cents")
            value: root.cents
            from: -99
            to: 99
            step: 5
            fineStep: 1
            defaultValue: 0
            suffix: " c"
            showSign: true
            badge: Tr.t("value-pitch-badge")
            onRequested: v => root.player.setPitch(root.semitones + v / 100)
        }
        // Q24: tempo of the grid (typed, stepped, reset clears it) and tap tempo.
        ValueControl {
            id: bpmCtl
            objectName: "bpm"
            enabled: root.hasSong
            name: Tr.t("value-bpm")
            value: root.player.bpm
            from: 20
            to: 300
            step: 1
            fineStep: 0.1
            decimals: 1
            optional: true
            badge: Tr.t("value-bpm-badge")
            onRequested: v => root.player.setBpm(v)
            onCleared: root.player.clearBpm()
        }

        Button {
            id: tapBtn
            objectName: "tap"
            enabled: root.hasSong
            text: Tr.t("value-tap")
            font.pixelSize: LentoStyle.fontSize
            height: LentoStyle.minControl
            implicitWidth: Math.max(LentoStyle.minControl, implicitContentWidth + 2 * LentoStyle.spacing)
            Accessible.name: Tr.t("value-tap")
            Accessible.role: Accessible.Button
            onClicked: root.player.tap()
        }
    }
    }
}
