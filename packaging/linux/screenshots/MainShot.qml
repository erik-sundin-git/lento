// SPDX-License-Identifier: GPL-3.0-or-later
// Render the real shell with a temporary practice session (capture.sh).
import QtQuick
import QtQuick.Controls
import org.lento.app

ThemedWindow {
    id: root
    width: 1600
    height: 900
    visible: true

    function arg(flag) {
        const args = Qt.application.arguments
        return args[args.indexOf(flag) + 1]
    }

    PlayerModel { id: pm }
    LoopsModel { id: loops }
    Shell {
        id: shell
        anchors.fill: parent
        player: pm
    }

    Component.onCompleted: {
        Actions.player = pm
        shell.openPath(arg("--song"))
    }

    property int step: 0
    Timer {
        interval: pm.idleInterval
        running: true
        repeat: true
        onTriggered: {
            pm.tick()
            if (root.step === 0 && pm.playing) {
                pm.pause()
                pm.setSpeed(75)
                pm.setBpm(120)
                pm.setLoop(8, 16)
                root.step++
            } else if (root.step === 1 && !pm.playing && pm.loopA === 8) {
                pm.saveLoop("Verse")
                pm.setLoop(48, 64)
                pm.saveLoop("Guitar solo")
                for (const t of [8, 24, 48, 72]) {
                    pm.seek(t)
                    pm.addMarkerAtPlayhead()
                }
                pm.setLoop(24, 40)
                pm.saveLoop("Chorus")
                pm.setLoopOn(true)
                pm.seek(30)
                root.step++
            } else if (root.step === 2) {
                loops.sync(pm)
                const markers = JSON.parse(loops.markersJson)
                if (markers.length !== 4 || Math.abs(pm.position - 30) > 0.01)
                    return
                const names = ["Verse", "Chorus", "Solo", "Outro"]
                markers.forEach((m, i) => pm.renameMarker(m.id, names[i]))
                root.step++
            }
        }
    }

    Timer {
        running: root.step === 3
        interval: 1000
        onTriggered: shell.grabToImage(result => Qt.exit(result.saveToFile(root.arg("--shot")) ? 0 : 5))
    }
    Timer {
        running: true
        interval: 30000
        onTriggered: Qt.exit(4)
    }
}
