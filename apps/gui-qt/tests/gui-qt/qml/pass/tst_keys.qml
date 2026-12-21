// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtTest
import org.lento.app

// SPEC-GUI-020 end to end: a key event sent to the window reaches the model through the
// window-level filter; a focused text field keeps its keys; the help key opens the list.
TestCase {
    id: tc
    name: "keys"
    width: 600
    height: 400
    visible: true
    when: windowShown

    PlayerModel { id: player }
    Help { id: help }
    TextField { id: field; width: 200 }

    function cleanup() {
        help.close()
    }

    function init() {
        field.focus = false
        field.text = ""
        forceActiveFocus()
        player.setSpeed(100)
    }

    function settle() {
        // The model publishes what the engine reports on its next ticks.
        for (let i = 0; i < 100 && player.speed === 100; ++i) {
            player.tick()
            wait(10)
        }
    }

    function test_equals_steps_the_speed() {
        compare(player.speed, 100)
        keyClick(Qt.Key_Equal)
        settle()
        compare(player.speed, 105)
    }

    function test_text_field_keeps_its_keys() {
        field.forceActiveFocus()
        keyClick(Qt.Key_Equal)
        for (let i = 0; i < 10; ++i) {
            player.tick()
            wait(10)
        }
        compare(field.text, "=")
        compare(player.speed, 100)
    }

    function test_question_mark_toggles_help() {
        verify(!help.visible)
        keyClick(Qt.Key_Question, Qt.ShiftModifier)
        tryCompare(help, "visible", true)
        compare(help.groups.length > 0, true)
    }

    function test_second_question_mark_closes_help() {
        keyClick(Qt.Key_Question, Qt.ShiftModifier)
        tryCompare(help, "visible", true)
        keyClick(Qt.Key_Question, Qt.ShiftModifier)
        tryCompare(help, "visible", false)
    }

    function test_escape_closes_help() {
        help.open()
        tryCompare(help, "visible", true)
        keyClick(Qt.Key_Escape)
        tryCompare(help, "visible", false)
    }

    function test_tab_and_space_work_in_the_dialog() {
        help.open()
        tryCompare(help, "visible", true)
        const close = help.footer.standardButton(Dialog.Close)
        for (let i = 0; i < 6 && !close.activeFocus; ++i)
            keyClick(Qt.Key_Tab)
        verify(close.activeFocus)
        keyClick(Qt.Key_Space)
        tryCompare(help, "visible", false)
        compare(player.playing, false)
    }
}
