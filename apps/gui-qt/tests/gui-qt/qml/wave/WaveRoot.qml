// SPDX-License-Identifier: GPL-3.0-or-later
// Test root for the waveform (tests/gui-qt/wave_view.rs): opens `--song <path>`, pauses at
// 3.5 s with a loop 2-5 s, waits for the whole pyramid, then either
// `--shot <png>`: saves the scene after 5 frames (exit 0, 5 = save failed), or
// `--zoom-run <secs>`: plays and zooms from the whole song to 0.2 s around the centre over
// 75 % of <secs> (the spike S3 run), prints frame-time statistics, exits 0.
// No result within 45 s exits 4.
import QtQuick
import QtQuick.Controls
import org.lento.app

ApplicationWindow {
    id: root
    width: 1920
    height: 420
    visible: true

    function argAfter(name) {
        const a = Qt.application.arguments
        const i = a.indexOf(name)
        return i >= 0 && i + 1 < a.length ? a[i + 1] : ""
    }
    readonly property string song: argAfter("--song")
    readonly property string shotPath: argAfter("--shot")
    readonly property real zoomSecs: parseFloat(argAfter("--zoom-run") || "0")
    // 0: opening, 1: paused and looped, 2: ready.
    property int step: 0

    Item {
        id: scene
        anchors.fill: parent
        Rectangle {
            anchors.fill: parent
            color: LentoStyle.bg
        }
        Waveform {
            id: waveform
            anchors.fill: parent
            playerModel: player
        }
    }

    PlayerModel {
        id: player
    }
    FrameAnimation {
        running: player.frameDriven
        onTriggered: player.tick()
    }
    Timer {
        interval: player.idleInterval
        repeat: true
        running: !player.frameDriven
        onTriggered: player.tick()
    }

    Component.onCompleted: player.open(song)

    Connections {
        target: player
        function onTicked() {
            // Opening plays at once; pause once it does.
            if (root.step === 0 && player.playing) {
                player.pause()
                player.seek(3.5)
                player.setLoop(2, 5)
                root.step = 1
            } else if (root.step === 1 && !player.playing && Math.abs(player.position - 3.5) < 1e-3
                       && player.loopA === 2 && waveform.model.filled) {
                root.step = 2
                if (root.zoomSecs > 0)
                    player.play()
            }
        }
    }

    // --shot: a few frames after ready, grab the scene.
    FrameAnimation {
        id: shot
        property int frames: 0
        running: root.step === 2 && root.shotPath !== ""
        onTriggered: {
            frames += 1
            if (frames < 5)
                return
            running = false
            scene.grabToImage(function(result) {
                Qt.exit(result.saveToFile(root.shotPath) ? 0 : 5)
            })
        }
    }

    // --zoom-run: exponential zoom around the centre; collect frame intervals and fill times.
    FrameAnimation {
        id: zoom
        property var intervals: []
        property var fills: []
        running: root.step === 2 && root.zoomSecs > 0
        onTriggered: {
            const el = elapsedTime
            if (currentFrame > 1) {
                intervals.push(frameTime * 1000)
                fills.push(waveform.model.fillMicros())
            }
            const k = Math.min(1, el / (root.zoomSecs * 0.75))
            const span = player.duration * Math.pow(0.2 / player.duration, k)
            waveform.model.zoomAt(waveform.width / 2, span / (waveform.model.secsPerPx * waveform.width))
            if (el < root.zoomSecs)
                return
            running = false
            const p99 = function(v) {
                const s = v.slice().sort(function(a, b) { return a - b })
                return s[Math.min(s.length - 1, Math.floor(s.length * 0.99))]
            }
            const fps = intervals.length / el
            console.log("zoom-run: frames " + intervals.length + " avg_fps " + fps.toFixed(1)
                        + " p99_ms " + p99(intervals).toFixed(2) + " fill_p99_us " + p99(fills).toFixed(0))
            Qt.exit(0)
        }
    }

    Timer {
        running: true
        interval: 45000
        onTriggered: Qt.exit(4)
    }
}
