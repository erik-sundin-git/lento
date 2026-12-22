// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import org.lento.app

// The three-step first-run hint (SPEC-GUI-031): "drag to loop", "set A/B while playing", "try
// the trainer". Shown once per run unless dismissed for good (`[gui] first_run_hint`); Close
// only hides it for this run. A non-modal popup at the bottom right.
Popup {
    id: root
    objectName: "lentoFirstRun"

    property int step: 0
    readonly property int steps: 3
    readonly property var stepIds: ["first-run-step-1", "first-run-step-2", "first-run-step-3"]
    // Offered at most once per run: set when it first opens.
    property bool offered: false

    // Opens the hint when the config does not say "don't show again" (once per run).
    function offer(): void {
        if (offered || !hintSettings.firstRunPending)
            return
        offered = true
        step = 0
        open()
    }

    readonly property SettingsModel settings: hintSettings

    SettingsModel {
        id: hintSettings
    }

    parent: Overlay.overlay
    x: parent ? parent.width - width - 12 : 0
    y: parent ? parent.height - height - 90 * LentoStyle.scale : 0
    width: 340 * LentoStyle.scale
    modal: false
    focus: false
    closePolicy: Popup.CloseOnEscape
    padding: LentoStyle.spacing
    background: Rectangle {
        color: LentoStyle.surface
        border.color: LentoStyle.border
        border.width: 1
        radius: LentoStyle.radius
    }

    contentItem: ColumnLayout {
        spacing: LentoStyle.spacing
        Accessible.role: Accessible.Pane
        Accessible.name: Tr.t("first-run-title")

        Label {
            text: Tr.t("first-run-title")
            color: LentoStyle.text
            font.bold: true
            font.pixelSize: LentoStyle.fontSize
            Layout.fillWidth: true
            Accessible.name: text
        }
        Label {
            objectName: "firstRunProgress"
            text: Tr.t("first-run-progress", { n: root.step + 1, total: root.steps })
            color: LentoStyle.textDim
            font.pixelSize: LentoStyle.fontSize
            Accessible.name: text
        }
        Label {
            objectName: "firstRunText"
            text: Tr.t(root.stepIds[root.step])
            color: LentoStyle.text
            wrapMode: Text.Wrap
            font.pixelSize: LentoStyle.fontSize
            Layout.fillWidth: true
            Accessible.name: text
        }
        RowLayout {
            Button {
                objectName: "firstRunBack"
                text: Tr.t("first-run-back")
                enabled: root.step > 0
                Layout.preferredHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                onClicked: root.step -= 1
                Accessible.name: text
            }
            Button {
                objectName: "firstRunNext"
                text: Tr.t("first-run-next")
                enabled: root.step + 1 < root.steps
                Layout.preferredHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                onClicked: root.step += 1
                Accessible.name: text
            }
        }
        RowLayout {
            Button {
                objectName: "firstRunDismiss"
                text: Tr.t("first-run-dont-show")
                Layout.preferredHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                onClicked: {
                    hintSettings.dismissFirstRunHint()
                    root.close()
                }
                Accessible.name: text
            }
            Button {
                objectName: "firstRunClose"
                text: Tr.t("first-run-close")
                Layout.preferredHeight: LentoStyle.minControl
                font.pixelSize: LentoStyle.fontSize
                onClicked: root.close()
                Accessible.name: text
            }
        }
    }
}
