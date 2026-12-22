// SPDX-License-Identifier: GPL-3.0-or-later
// Singleton: xtask lints this file with the `import` category off (a false file-level
// "not declared as singleton" warning; cxx-qt's generated qmldir declares it).
pragma Singleton
import QtQuick
import org.lento.app

// Window-level requests that views the sender does not own handle (Q11): the menu bar and the
// key filter call `trigger("settings")` or `trigger("export")`; `Main.qml` opens the dialog
// or the export page and `Drawer.qml` selects its tab. `player` is set by `Main.qml` for the
// views that sit in places without a `player` property (the drawer pages).
QtObject {
    id: root

    property PlayerModel player: null

    signal requested(string name)

    function trigger(name: string): void {
        requested(name)
    }
}
