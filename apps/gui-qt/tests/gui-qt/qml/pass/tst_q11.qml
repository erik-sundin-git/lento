// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtTest
import org.lento.app

TestCase {
    id: tc
    name: "q11"
    visible: true
    width: 900
    height: 700
    when: windowShown

    PlayerModel {
        id: model
    }

    Component {
        id: pageComp
        ExportPage {
            width: 400
            height: 600
            player: model
        }
    }

    Component {
        id: dialogComp
        SettingsDialog {
            parent: tc
        }
    }

    Component {
        id: hintComp
        FirstRun {}
    }

    function find(item, objectName) {
        if (item.objectName === objectName)
            return item
        const kids = item.children
        for (let i = 0; i < kids.length; i++) {
            const r = find(kids[i], objectName)
            if (r)
                return r
        }
        return null
    }

    function test_export_page_without_a_song_cannot_start() {
        const p = createTemporaryObject(pageComp, tc)
        verify(p !== null)
        verify(!find(p, "exportStart").enabled)
        verify(!find(p, "exportCancel").enabled)
        verify(!find(p, "exportProgress").visible)
        compare(find(p, "exportFormat").count, 7)
        compare(find(p, "exportStart").Accessible.name, Tr.t("export-start"))
    }

    function test_export_page_choices_reach_the_model() {
        const p = createTemporaryObject(pageComp, tc)
        const scope = find(p, "exportScope")
        verify(!find(p, "exportPasses").visible)
        scope.currentIndex = 2
        scope.activated(2)
        verify(find(p, "exportPasses").visible)
    }

    function test_settings_dialog_applies_theme_scale_and_language_at_once() {
        const d = createTemporaryObject(dialogComp, tc)
        d.open()
        tryVerify(() => d.visible)
        const theme = find(d.form, "settingsTheme")
        verify(theme !== null)
        theme.currentIndex = 2
        theme.activated(2)
        compare(LentoStyle.theme, "dark")
        theme.currentIndex = 1
        theme.activated(1)
        compare(LentoStyle.theme, "light")
        const scale = find(d.form, "settingsScale")
        scale.activated(3)
        compare(LentoStyle.uiScale, 1.5)
        const lang = find(d.form, "settingsLanguage")
        lang.activated(2)
        compare(Tr.language, "sv")
        compare(Tr.t("settings-title"), "Inställningar")
        lang.activated(1)
        compare(Tr.language, "en")
        d.close()
        LentoStyle.uiScale = 1.0
    }

    function test_first_run_hint_steps_and_close_hides_it() {
        const h = createTemporaryObject(hintComp, tc)
        h.settings.firstRunPending = true
        h.offer()
        tryVerify(() => h.visible)
        compare(h.step, 0)
        find(h.contentItem, "firstRunNext").clicked()
        compare(h.step, 1)
        find(h.contentItem, "firstRunBack").clicked()
        compare(h.step, 0)
        find(h.contentItem, "firstRunClose").clicked()
        tryVerify(() => !h.visible)
        h.offer() // once per run: it does not come back
        verify(!h.visible)
    }
}
