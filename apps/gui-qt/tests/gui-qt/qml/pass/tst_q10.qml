// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtTest
import org.lento.app

TestCase {
    id: tc
    name: "q10"
    visible: true
    width: 1000
    height: 600
    when: windowShown

    PlayerModel {
        id: model
    }

    readonly property string rows: JSON.stringify([
        { name: "vocals", label: "vocals", depth: 0, gain: 0, gainText: "0 dB", mute: false, solo: false, selected: false },
        { name: "vocals/lead", label: "lead", depth: 1, gain: -6, gainText: "-6 dB", mute: true, solo: false, selected: false },
        { name: "drums", label: "drums", depth: 0, gain: 3, gainText: "+3 dB", mute: false, solo: true, selected: false }
    ])

    Component {
        id: stripComp
        StemStrip {
            width: 1000
            player: model
        }
    }
    Component {
        id: panelComp
        StemsPanel {
            width: 340
            height: 600
            player: model
        }
    }
    Component {
        id: keyComp
        KeyLabel {
            player: model
        }
    }

    function find(item, objectName) {
        if (item.objectName === objectName)
            return item
        const kids = item.children ? Array.from(item.children) : []
        if (item.contentItem)
            kids.push(item.contentItem)
        for (let i = 0; i < kids.length; i++) {
            const r = find(kids[i], objectName)
            if (r)
                return r
        }
        return null
    }

    function test_strip_is_hidden_without_stems() {
        const s = createTemporaryObject(stripComp, tc)
        verify(!s.visible)
        compare(s.implicitHeight, 0)
    }

    function test_strip_shows_a_row_per_stem_with_names_and_owned_keys() {
        const s = createTemporaryObject(stripComp, tc, { rowsJson: rows })
        verify(s.visible)
        verify(s.implicitHeight > 0)
        for (let i = 0; i < 3; i++) {
            const g = find(s, "stem-gain-" + i)
            verify(g !== null)
            compare(g.ownsKeys, true)
            verify(find(s, "stem-mute-" + i) !== null)
            verify(find(s, "stem-solo-" + i) !== null)
        }
        compare(find(s, "stem-gain-1").Accessible.name, Tr.t("stems-fader", { name: "lead" }))
        compare(find(s, "stem-mute-2").Accessible.name, Tr.t("stems-mute", { name: "drums" }))
        compare(find(s, "stem-solo-0").Accessible.name, Tr.t("stems-solo", { name: "vocals" }))
        compare(find(s, "stem-gain-0").value, 0)
        compare(find(s, "stem-gain-1").value, -6)
        compare(find(s, "stem-mute-1").on, true)
        compare(find(s, "stem-solo-2").on, true)
        compare(find(s, "stem-mute-0").on, false)
    }

    function test_strip_buttons_and_sliders_send_commands() {
        const s = createTemporaryObject(stripComp, tc, { rowsJson: rows })
        const spy = createTemporaryObject(spyComp, tc, { target: s, signalName: "acted" })
        mouseClick(find(s, "stem-mute-2"))
        compare(spy.count, 1)
        compare(spy.signalArguments[0][0], "mute")
        compare(spy.signalArguments[0][1], 2)
        mouseClick(find(s, "stem-solo-0"))
        compare(spy.signalArguments[1][0], "solo")
        const g = find(s, "stem-gain-0")
        g.value = -20
        g.moved()
        compare(spy.signalArguments[2][0], "gain")
        compare(spy.signalArguments[2][2], -20)
    }

    Component {
        id: spyComp
        SignalSpy {}
    }

    function test_panel_without_a_song_cannot_split() {
        const p = createTemporaryObject(panelComp, tc)
        verify(p !== null)
        verify(!find(p, "stemsSplit").enabled)
        compare(find(p, "stemsStatus").text, Tr.t("stems-open-song"))
        compare(find(p, "stemsBackend").Accessible.name, Tr.t("stems-choose-model"))
        compare(find(p, "stemsSplit").Accessible.name, Tr.t("stems-split"))
        verify(find(p, "stemsBackend").count > 0)
        verify(!find(p, "stemsProgress").visible)
        verify(!find(p, "stemsCancel").visible)
        verify(!find(p, "stemsResplit").visible)
        verify(!find(p, "stemsError").visible)
    }

    function test_key_label_is_hidden_without_a_key_and_names_itself() {
        const k = createTemporaryObject(keyComp, tc)
        verify(!k.visible)
        compare(k.text, "")
        k.keyText = Tr.t("key-label", { key: Tr.t("key-major", { note: "C" }) })
        verify(k.visible)
        compare(k.text, "Key: C major")
        compare(k.Accessible.name, k.text)
    }

    function test_key_texts_exist_in_both_languages() {
        Tr.setLanguage("sv")
        compare(Tr.t("key-minor", { note: "D" }), "D-moll")
        compare(Tr.t("key-label-shifted", { key: "A", shifted: "B" }), "Tonart: A → B")
        Tr.setLanguage("en")
    }
}
