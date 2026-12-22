// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

ApplicationWindow {
    id: root
    title: Tr.t("qt-window-title")
    width: shotSize.width > 0 ? shotSize.width : 960
    height: shotSize.width > 0 ? shotSize.height : 600
    visible: true
    onClosing: playerModel.closing() // Q20: the last session save

    AppBridge {
        id: bridge
        status: "ready"
    }

    // The scene root: `--shot` grabs this item (the window's own content item has no QML
    // engine, so it cannot be grabbed). Window-wide content goes inside it; ApplicationWindow
    // `header`/`footer`/`menuBar` sit outside it and would be missing from snapshots, so the
    // transport bar and menus belong inside `scene` too.
    Item {
        id: scene
        anchors.fill: parent

        Rectangle {
            anchors.fill: parent
            color: LentoStyle.bg
        }

        Shell {
            id: shell
            anchors.fill: parent
            player: playerModel
            onHelpRequested: help.open()
        }

        // Keyboard shortcut list (Q6); the window-level key filter toggles it, the Help menu opens it.
        Help {
            id: help
        }

        // Q11: settings dialog, first-run hint and the window-level requests.
        SettingsDialog {
            id: settingsDialog
            player: playerModel
        }
        FirstRun {
            id: firstRun
        }
        QtObject {
            objectName: "lentoActions" // the key filter calls `trigger(name)`
            function trigger(name) { Actions.trigger(name) }
        }
        Connections {
            target: Actions
            function onRequested(name) {
                if (name === "settings")
                    settingsDialog.open()
                else if (name === "export")
                    shell.drawerOpen = true
            }
        }
        Timer {
            interval: 500
            running: root.shotPath === "" && !root.smoke
            onTriggered: firstRun.offer()
        }
    }

    // The engine bridge (Q2). Ticks every frame while playing or dragging, else at 30 Hz.
    PlayerModel {
        id: playerModel
        Component.onCompleted: Actions.player = playerModel
    }

    FrameAnimation {
        running: playerModel.frameDriven
        onTriggered: playerModel.tick()
    }

    Timer {
        interval: playerModel.idleInterval
        repeat: true
        running: !playerModel.frameDriven
        onTriggered: playerModel.tick()
    }

    // `--smoke` (tests): the window loads, the Rust property round-trips through QML, a few
    // frames render, then the app exits 0; any mismatch exits 3, no frames within 20 s exits 4.
    readonly property bool smoke: Qt.application.arguments.indexOf("--smoke") >= 0
    property int statusChanges: 0
    property bool roundTripOk: false

    Connections {
        target: bridge
        function onStatusChanged() { root.statusChanges += 1 }
    }

    Component.onCompleted: {
        if (!smoke)
            return
        bridge.status = "smoke"
        roundTripOk = bridge.status === "smoke" && statusChanges === 1 && playerModel.state === "empty"
    }

    FrameAnimation {
        running: root.smoke
        onTriggered: if (currentFrame >= 3) Qt.exit(root.roundTripOk ? 0 : 3)
    }

    Timer {
        running: root.smoke
        interval: 20000
        onTriggered: Qt.exit(4)
    }

    // `--shot <png> [--size WxH] [--frames N]` (tests; defaults 1920x420 and 5
    // frames, the only place they are defined): after N rendered
    // frames save the scene item to <png> and exit 0; save failure exits 5, no grab in
    // 20 s exits 4. Needs the RHI scene graph (Xvfb + lavapipe).
    function argAfter(name) {
        const a = Qt.application.arguments
        const i = a.indexOf(name)
        return i >= 0 && i + 1 < a.length ? a[i + 1] : ""
    }
    readonly property string shotPath: argAfter("--shot")
    readonly property size shotSize: {
        const m = /^(\d+)x(\d+)$/.exec(shotPath ? (argAfter("--size") || "1920x420") : "")
        return m ? Qt.size(parseInt(m[1]), parseInt(m[2])) : Qt.size(0, 0)
    }
    readonly property int shotFrames: parseInt(argAfter("--frames") || "5")

    FrameAnimation {
        running: root.shotPath !== ""
        onTriggered: {
            if (currentFrame < root.shotFrames)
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
