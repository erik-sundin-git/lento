// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.spike
import SpikeWave

ApplicationWindow {
    id: win
    // 1920 physical px at any scale; the shot is always 1920x420 logical (dpr 1 under Xvfb).
    width: mode === "shot" ? 1920 : Math.round(1920 / Screen.devicePixelRatio)
    height: 420
    visible: true
    title: "Lento Qt spike"
    // Fixed size in the measured runs and the shot, so tiling compositors float it at 1920x420.
    readonly property bool fixedSize: mode === "zoom" || mode === "shot"
    minimumWidth: fixedSize ? width : 0
    maximumWidth: fixedSize ? width : 100000
    minimumHeight: fixedSize ? height : 0
    maximumHeight: fixedSize ? height : 100000

    readonly property string mode: Qt.application.arguments.length > 1 ? Qt.application.arguments[1] : ""


    Backend {
        id: backend
        onWorkDone: total => {
            console.log("workDone total=" + total + " counter=" + backend.counter);
            if (win.mode === "s2")
                Qt.exit(total === 2000 && backend.counter === 2000 ? 0 : 3);
        }
    }

    ColumnLayout {
        id: page
        anchors.fill: parent
        spacing: 4
        RowLayout {
            Layout.margins: 4
            Button {
                text: "Start work"
                onClicked: backend.startWork(2000)
            }
            Label { text: backend.status + " " + backend.counter }
            Label { text: "view " + wave.viewLen.toFixed(3) + " s" }
        }
        WaveformItem {
            id: wave
            Layout.fillWidth: true
            Layout.fillHeight: true
            activeFocusOnTab: true
            Accessible.role: Accessible.Slider
            Accessible.name: "Waveform"
            Accessible.description: "Song overview, view " + viewLen.toFixed(1) + " s"
            Accessible.focusable: true

            function xOf(t) { return (t - viewStart) / viewLen * width }

            Rectangle { // A-B loop shading
                visible: wave.loopB > wave.loopA
                x: wave.xOf(wave.loopA)
                width: wave.xOf(wave.loopB) - x
                height: parent.height
                color: "#3000c000"
                border.color: "#00a000"
            }
            Rectangle { // playhead
                x: wave.xOf(wave.playhead) - 1
                width: 2
                height: parent.height
                color: "#e02020"
            }
        }
    }

    FrameAnimation {
        running: win.mode === "zoom"
        onTriggered: wave.tick()
    }

    // S5: grab after a fixed number of rendered frames (not wall time): the pyramid is
    // complete before the window opens and nothing animates, so frame 10 is the steady state.
    FrameAnimation {
        id: shotFrames
        running: false
        onTriggered: {
            if (currentFrame < 10)
                return;
            running = false;
            page.grabToImage(r => {
                r.saveToFile(Qt.application.arguments[2]);
                Qt.quit();
            });
        }
    }

    Component.onCompleted: {
        if (mode === "zoom")
            wave.startAutoRun(8);
        else if (mode === "s2")
            backend.startWork(2000);
        else if (mode === "a11y") {
            console.log("a11y: " + wave.a11yReport());
            Qt.callLater(Qt.quit);
        } else if (mode === "shot") {
            // S5: the shot must not depend on the desktop (platform theme font/palette, font
            // DPI): pixel-sized pinned font (FONTCONFIG_FILE has DejaVu only), light palette.
            font.family = "DejaVu Sans";
            font.pixelSize = 13;
            palette.window = palette.button = "#efefef";
            palette.windowText = palette.buttonText = palette.text = "#000000";
            palette.base = "#ffffff";
            shotFrames.start();
        }
    }
}
