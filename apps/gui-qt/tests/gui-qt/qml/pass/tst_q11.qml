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
            player: model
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

    // Q21: the playback section writes the model, and the values go to the config and player.
    function test_playback_section_has_egui_ranges_and_updates_the_model() {
        const d = createTemporaryObject(dialogComp, tc)
        d.open()
        tryVerify(() => d.visible)
        const m = d.form.model
        try {
            const cf = find(d.form, "settingsCrossfade")
            verify(cf !== null)
            compare([cf.from, cf.to], [5, 20])
            cf.value = 17
            cf.valueModified()
            compare(m.crossfadeMs, 17)
            const nudge = find(d.form, "settingsNudge")
            compare([nudge.from, nudge.to], [1, 100])
            nudge.value = 40
            nudge.valueModified()
            compare(m.nudgeMs, 40)
            const pre = find(d.form, "settingsPreRoll")
            compare([pre.from, pre.to], [0, 100]) // tenths of a second: 0..10 s
            pre.value = 25
            pre.valueModified()
            compare(m.preRoll, 2.5)
            const ci = find(d.form, "settingsCountIn")
            compare([ci.from, ci.to], [0, 8])
            ci.value = 4
            ci.valueModified()
            compare(m.countIn, 4)
            const off = find(d.form, "settingsOffset")
            compare([off.from, off.to, off.stepSize], [-500, 500, 5])
            off.value = -15
            off.valueModified()
            compare(m.offsetMs, -15)
            const q = find(d.form, "settingsQuality")
            compare(q.count, 2)
            q.currentIndex = 1
            q.activated(1)
            compare(m.quality, 1)
            const rw = find(d.form, "settingsRewind")
            rw.value = 30
            rw.valueModified()
            compare(m.rewind, 3)
        } finally {
            // The config file is shared by the later cases of this run: put the defaults back
            // even when a check above failed.
            const set = (name, value) => {
                const c = find(d.form, name)
                if (c === null)
                    return
                c.value = value
                c.valueModified()
            }
            set("settingsOffset", 0)
            set("settingsPreRoll", 0)
            set("settingsCountIn", 0)
            set("settingsRewind", 0)
            set("settingsCrossfade", 10)
            set("settingsNudge", 10)
            const q = find(d.form, "settingsQuality")
            if (q !== null) {
                q.currentIndex = 0
                q.activated(0)
            }
            d.close()
        }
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
