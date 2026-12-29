// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// "Is this the same song?": the file changed since its session was saved. Yes reuses the saved
// speed, loops and markers, No starts fresh; closing the dialog counts as No.
Dialog {
    id: root

    required property PlayerModel player
    property string name: ""

    objectName: "relinkDialog"
    parent: Overlay.overlay
    anchors.centerIn: parent
    modal: true
    implicitWidth: Math.min(360 * LentoStyle.scale, parent.width)
    title: Tr.t("dialog-relink-title")
    closePolicy: Popup.CloseOnEscape

    function refresh(): void {
        name = player.relinkName()
        if (name !== "")
            open()
    }

    function answer(yes: bool): void {
        if (name === "")
            return
        name = ""
        player.answerRelink(yes)
        close()
    }

    Connections {
        target: root.player
        function onRelinkChanged() { root.refresh() }
    }

    onRejected: answer(false)

    contentItem: Item {
        implicitHeight: question.implicitHeight
        Label {
            id: question
            width: Math.max(0, root.implicitWidth - root.leftPadding - root.rightPadding)
            text: Tr.t("dialog-relink-text", { name: root.name })
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            color: LentoStyle.text
            font.pixelSize: LentoStyle.fontSize
        }
    }

    footer: DialogButtonBox {
        Button {
            objectName: "relinkYes"
            text: Tr.t("dialog-yes")
            DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
            onClicked: root.answer(true)
        }
        Button {
            objectName: "relinkNo"
            text: Tr.t("dialog-no")
            DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
            onClicked: root.answer(false)
        }
    }
}
