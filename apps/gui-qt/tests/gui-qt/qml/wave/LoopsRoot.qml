// SPDX-License-Identifier: GPL-3.0-or-later
// Test root for markers and the loops page (tests/gui-qt/loops.rs): opens `--song <path>`,
// pauses at 3.5 s with a loop 2-5 s, adds markers "Verse" (1 s) and "Chorus" (4.5 s), then saves
// two named loops, and saves the scene to `--shot <png>` after a few frames. With `--page` the
// window shows the "Loops & markers" page, else the waveform with the markers. 4 = timeout,
// 5 = save failed.
import QtQuick
import QtQuick.Controls
import org.lento.app

ApplicationWindow {
    id: root
    readonly property bool page: Qt.application.arguments.indexOf("--page") >= 0
    width: root.page ? 460 : 1200
    height: root.page ? 640 : 420
    visible: true

    function argAfter(name) {
        const a = Qt.application.arguments
        const i = a.indexOf(name)
        return i >= 0 && i + 1 < a.length ? a[i + 1] : ""
    }
    readonly property string song: argAfter("--song")
    readonly property string shotPath: argAfter("--shot")
    // 0 opening, 1 paused and looped, 2 markers and loops added, 3 ready for the shot.
    property int step: 0
    readonly property PlayerModel pm: player

    Item {
        id: scene
        anchors.fill: parent
        Rectangle {
            anchors.fill: parent
            color: LentoStyle.bg
        }
        Waveform {
            visible: !root.page
            anchors.fill: parent
            id: waveform
            playerModel: player
        }
        Rectangle {
            visible: root.page
            anchors.fill: parent
            color: LentoStyle.panel
            LoopsPage {
                id: loopsPage
                anchors.fill: parent
                player: root.pm
            }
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
            if (root.step === 0 && player.playing) {
                player.pause()
                player.seek(3.5)
                player.setLoop(2, 5)
                root.step = 1
            } else if (root.step === 1 && !player.playing && Math.abs(player.position - 3.5) < 1e-3
                       && player.loopA === 2) {
                root.step = 2
                player.saveLoop("Intro")
                player.setLoop(6, 8.5)
                player.saveLoop("Solo")
                player.setLoop(2, 5)
                player.seek(1)
                player.addMarkerAtPlayhead()
                player.seek(4.5)
                player.addMarkerAtPlayhead()
                player.seek(3.5)
            } else if (root.step === 2 && !player.playing && Math.abs(player.position - 3.5) < 1e-3
                       && (root.page ? loopsPage.markerRows.length === 2 : waveform.markers.length === 2)) {
                const m = root.page ? loopsPage.markerRows : waveform.markers
                if (m[0].label !== "Verse") {
                    player.renameMarker(m[0].id, "Verse")
                    player.renameMarker(m[1].id, "Chorus")
                } else if (m[1].label === "Chorus" && (root.page || waveform.model.filled)) {
                    root.step = 3
                }
            }
        }
    }

    FrameAnimation {
        id: shot
        property int frames: 0
        running: root.step === 3 && root.shotPath !== ""
        onTriggered: {
            frames += 1
            if (frames < 8)
                return
            running = false
            scene.grabToImage(function(result) {
                Qt.exit(result.saveToFile(root.shotPath) ? 0 : 5)
            })
        }
    }

    Timer {
        running: true
        interval: 45000
        onTriggered: Qt.exit(4)
    }
}
