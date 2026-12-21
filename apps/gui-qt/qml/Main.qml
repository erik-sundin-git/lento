// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

ApplicationWindow {
    id: root
    title: Tr.t("qt-window-title")
    width: 960
    height: 600
    visible: true

    AppBridge {
        id: bridge
        status: "ready"
    }

    color: LentoStyle.bg

    Label {
        anchors.centerIn: parent
        text: bridge.status
        color: LentoStyle.text
        font.pixelSize: LentoStyle.fontSize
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
        roundTripOk = bridge.status === "smoke" && statusChanges === 1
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
}
