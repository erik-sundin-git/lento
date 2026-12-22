// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import org.lento.app

// The detected key, and the key after the pitch shift (M7-08): "Key: C major" or
// "Key: C major → D major". Empty (and hidden) until the analysis has found a key.
Label {
    id: root

    property PlayerModel player: null
    // The text; tests set it to show a label without an analysis.
    property string keyText: keys.label

    visible: keyText !== ""
    text: keyText
    color: LentoStyle.text
    font.pixelSize: LentoStyle.fontSize
    Accessible.name: keyText
    Accessible.role: Accessible.StaticText

    KeyModel {
        id: keys
    }

    Connections {
        target: root.player
        function onTicked(): void {
            keys.sync(root.player)
        }
    }

    onPlayerChanged: keys.sync(root.player)
    Component.onCompleted: keys.sync(root.player)
}
