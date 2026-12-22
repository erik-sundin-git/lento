// SPDX-License-Identifier: GPL-3.0-or-later
// Test root for the drawer pages (tests/gui-qt/pages.rs): `--page trainer|mix` shows one page
// with a few non-default values on a 360x760 scene; `--shot <png>` saves it after 5 frames.
import QtQuick
import QtQuick.Controls
import org.lento.app

ApplicationWindow {
    id: root
    width: 360
    height: 760
    visible: true

    function argAfter(name) {
        const a = Qt.application.arguments
        const i = a.indexOf(name)
        return i >= 0 && i + 1 < a.length ? a[i + 1] : ""
    }
    readonly property string shotPath: argAfter("--shot")
    readonly property bool mixPage: argAfter("--page") === "mix"

    PlayerModel {
        id: player
    }

    Item {
        id: scene
        anchors.fill: parent
        Rectangle {
            anchors.fill: parent
            color: LentoStyle.panel
        }
        Loader {
            anchors.fill: parent
            sourceComponent: root.mixPage ? mixComp : trainerComp
        }
    }

    Component {
        id: mixComp
        MixPage {
            id: page
            player: player
            Component.onCompleted: {
                page.act("preset", 4)
                page.act("preamp", -2)
                page.act("balance", -20)
                page.act("mode", 3)
            }
        }
    }
    Component {
        id: trainerComp
        TrainerPage {
            id: page
            player: player
            Component.onCompleted: {
                page.act("start", 60)
                page.act("target", 90)
                page.act("atTarget", 2)
                page.act("gate", 1)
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
