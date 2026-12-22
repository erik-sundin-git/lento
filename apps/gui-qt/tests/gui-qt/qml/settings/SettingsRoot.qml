// SPDX-License-Identifier: GPL-3.0-or-later
// Test root for the settings snapshots: `--theme light|dark` sets the theme, `--shot <png>`
// saves the settings form after 30 frames (exit 0; 5 = save failed; 4 = no grab in 20 s).
import QtQuick
import QtQuick.Controls
import org.lento.app

ApplicationWindow {
    id: root
    width: 560
    height: 440
    visible: true

    function argAfter(name) {
        const a = Qt.application.arguments
        const i = a.indexOf(name)
        return i >= 0 && i + 1 < a.length ? a[i + 1] : ""
    }

    Component.onCompleted: LentoStyle.theme = argAfter("--theme") || "light"

    Item {
        id: scene
        anchors.fill: parent
        Rectangle {
            anchors.fill: parent
            color: LentoStyle.panel
        }
        SettingsForm {
            anchors.fill: parent
            anchors.margins: 16
        }
    }

    FrameAnimation {
        running: true
        onTriggered: {
            if (currentFrame < 30)
                return
            running = false
            scene.grabToImage(function(result) {
                Qt.exit(result.saveToFile(root.argAfter("--shot")) ? 0 : 5)
            })
        }
    }
    Timer {
        running: true
        interval: 20000
        onTriggered: Qt.exit(4)
    }
}
