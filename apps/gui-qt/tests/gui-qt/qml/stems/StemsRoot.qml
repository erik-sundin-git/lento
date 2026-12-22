// SPDX-License-Identifier: GPL-3.0-or-later
// Test root for the stem strip and the key label (tests/gui-qt/stems.rs): `--item strip|key`
// shows one of them with fixed content on a 1000x160 scene; `--shot <png>` saves it after 5
// frames.
import QtQuick
import QtQuick.Controls
import org.lento.app

ApplicationWindow {
    id: root
    width: 1000
    height: 160
    visible: true

    function argAfter(name) {
        const a = Qt.application.arguments
        const i = a.indexOf(name)
        return i >= 0 && i + 1 < a.length ? a[i + 1] : ""
    }
    readonly property string shotPath: argAfter("--shot")
    readonly property bool keyItem: argAfter("--item") === "key"

    Item {
        id: scene
        anchors.fill: parent
        Rectangle {
            anchors.fill: parent
            color: LentoStyle.bg
        }
        StemStrip {
            visible: !root.keyItem
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: implicitHeight
            // Five stems, `vocals` split again; a muted drum track, a soloed child, one cut.
            rowsJson: JSON.stringify([
                { name: "vocals", label: "vocals", depth: 0, gain: 0, gainText: "0 dB", mute: false, solo: false, selected: false },
                { name: "vocals/lead", label: "lead", depth: 1, gain: -6, gainText: "-6 dB", mute: false, solo: true, selected: false },
                { name: "vocals/backing", label: "backing", depth: 1, gain: -12, gainText: "-12 dB", mute: false, solo: false, selected: false },
                { name: "drums", label: "drums", depth: 0, gain: 0, gainText: "0 dB", mute: true, solo: false, selected: false },
                { name: "bass", label: "bass", depth: 0, gain: 3, gainText: "+3 dB", mute: false, solo: false, selected: false },
                { name: "other", label: "other", depth: 0, gain: -60, gainText: "off", mute: false, solo: false, selected: false }
            ])
        }
        Rectangle {
            visible: root.keyItem
            anchors.centerIn: parent
            width: 360
            height: 60
            color: LentoStyle.panel
            KeyLabel {
                anchors.centerIn: parent
                keyText: Tr.t("key-label-shifted", { key: Tr.t("key-minor", { note: "A" }), shifted: Tr.t("key-minor", { note: "B" }) })
            }
        }
    }

    FrameAnimation {
        running: root.shotPath !== ""
        onTriggered: {
            if (currentFrame < 5)
                return
            running = false
            scene.grabToImage(function(result) {
                Qt.exit(result.saveToFile(root.shotPath) ? 0 : 5)
            })
        }
    }

    Timer {
        running: root.shotPath !== ""
        interval: 20000
        onTriggered: Qt.exit(4)
    }
}
