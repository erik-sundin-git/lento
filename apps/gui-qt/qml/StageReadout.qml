// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// Stage mode readouts (SPEC-GUI-003, Q13): speed, pitch and time in big tabular numerals, the
// active loop's name beside them. Read-only: it only shows what the model says. Sizes come from
// `LentoStyle` (numerals 32-72 px). Shown by `Shell` in stage mode only.
Rectangle {
    id: root

    required property PlayerModel player

    readonly property var loopRows: JSON.parse(loops.loopsJson)
    readonly property string activeLoop: {
        for (const row of loopRows) {
            if (row.active)
                return row.name
        }
        return ""
    }
    // Pitch in cents, as the model stores it (semitones plus cents, same sign).
    readonly property int totalCents: Math.round(player.pitch * 100)

    // Speed as `100%`, one decimal for a fractional speed (the egui stage text).
    function speedText(p: real): string {
        return Math.abs(p - Math.round(p)) < 0.05 ? Math.round(p) + "%" : p.toFixed(1) + "%"
    }

    // `+2 st`, `-1 st -20 c`, `+30 c`, `0 st` (the egui stage text).
    function pitchText(cents: int): string {
        const st = Math.trunc(cents / 100)
        const c = cents - st * 100
        const sign = n => (n >= 0 ? "+" : "") + n
        if (st === 0 && c === 0)
            return "0 st"
        if (c === 0)
            return sign(st) + " st"
        if (st === 0)
            return sign(c) + " c"
        return sign(st) + " st " + sign(c) + " c"
    }

    // m:ss.fff, as the transport bar.
    function clock(secs: real): string {
        const ms = Math.round(Math.max(0, secs) * 1000)
        const m = Math.floor(ms / 60000)
        const s = Math.floor(ms / 1000) % 60
        return m + ":" + (s < 10 ? "0" : "") + s + "." + String(ms % 1000).padStart(3, "0")
    }

    LoopsModel {
        id: loops
    }
    Connections {
        target: root.player
        function onTicked() { loops.sync(root.player) }
    }
    Component.onCompleted: loops.sync(root.player)

    implicitHeight: row.implicitHeight + 2 * LentoStyle.spacing
    color: LentoStyle.panel
    Accessible.role: Accessible.StaticText
    Accessible.name: Tr.t("qt-stage-readouts")

    component Numeral: Label {
        required property string label
        font.pixelSize: LentoStyle.stageNumeral
        font.features: ({ "tnum": 1 })
        color: LentoStyle.accent
        Accessible.role: Accessible.StaticText
        Accessible.name: label
    }

    RowLayout {
        id: row
        anchors.fill: parent
        anchors.margins: LentoStyle.spacing
        spacing: LentoStyle.spacing * 3

        Numeral {
            objectName: "stageSpeed"
            label: Tr.t("qt-stage-speed")
            text: root.speedText(root.player.speed)
        }
        Numeral {
            objectName: "stagePitch"
            label: Tr.t("qt-stage-pitch")
            text: root.pitchText(root.totalCents)
        }
        Label {
            objectName: "stageTime"
            Layout.fillWidth: true
            text: root.clock(root.player.position) + " / " + root.clock(root.player.duration)
            font.pixelSize: LentoStyle.stageNumeral * 0.75
            font.features: ({ "tnum": 1 })
            color: LentoStyle.text
            elide: Text.ElideRight
            Accessible.role: Accessible.StaticText
            Accessible.name: Tr.t("qt-stage-time")
        }
        Label {
            objectName: "stageLoop"
            visible: root.activeLoop !== ""
            text: root.activeLoop
            font.pixelSize: LentoStyle.stageLabel
            color: LentoStyle.textDim
            elide: Text.ElideRight
            Layout.maximumWidth: root.width / 3
            Accessible.role: Accessible.StaticText
            Accessible.name: Tr.t("qt-stage-loop")
        }
    }
}
