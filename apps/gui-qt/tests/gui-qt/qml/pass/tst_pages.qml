// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import org.lento.app

TestCase {
    id: tc
    name: "pages"
    visible: true
    width: 400
    height: 800
    when: windowShown

    PlayerModel {
        id: pm
    }

    Component {
        id: mixComp
        MixPage {
            width: 380
            height: 780
            player: pm
        }
    }
    Component {
        id: trainerComp
        TrainerPage {
            width: 380
            height: 780
            player: pm
        }
    }

    function kidsOf(item) {
        const kids = item.children ? Array.from(item.children) : []
        if (item.contentItem)
            kids.push(item.contentItem)
        return kids
    }

    function find(item, objectName) {
        if (item.objectName === objectName)
            return item
        const kids = kidsOf(item)
        for (let i = 0; i < kids.length; i++) {
            const r = find(kids[i], objectName)
            if (r)
                return r
        }
        return null
    }

    // Every interactive control has an accessible name.
    function checkNames(item, path) {
        const kids = kidsOf(item)
        for (let i = 0; i < kids.length; i++) {
            const k = kids[i]
            const isControl = typeof k.clicked === "function" || typeof k.moved === "function"
            if (isControl && k.Accessible.name === "")
                fail("control without Accessible.name: " + path + "/" + (k.objectName || k))
            checkNames(k, path + "/" + k.objectName)
        }
    }

    function test_mix_preamp_goes_through_the_model() {
        const p = createTemporaryObject(mixComp, tc)
        verify(p !== null)
        const v = find(p, "preamp")
        verify(v !== null)
        compare(p.model.preamp, 0)
        v.stepBy(1, false)
        compare(p.model.preamp, 0.5)
        compare(v.value, 0.5)
        v.reset()
        compare(p.model.preamp, 0)
    }

    function test_mix_band_slider_owns_keys_and_sets_a_band() {
        const p = createTemporaryObject(mixComp, tc)
        const s = find(p, "band-3")
        verify(s !== null)
        verify(s.ownsKeys)
        s.value = 4
        s.moved()
        compare(p.model.bands[3], 4)
        p.act("band3", 0)
        compare(p.model.bands[3], 0)
    }

    function test_mix_toggles_modes_and_volume() {
        const p = createTemporaryObject(mixComp, tc)
        verify(p.model.eqOn)
        mouseClick(find(p, "eqOn"))
        verify(!p.model.eqOn)
        mouseClick(find(p, "mode-3"))
        compare(p.model.mode, 3)
        p.act("volume", -60)
        verify(p.model.muted)
        p.act("volume", -6)
        verify(!p.model.muted)
        compare(p.model.volume, -6)
        p.act("balance", 1000)
        compare(p.model.balance, 100)
    }

    function test_mix_controls_have_accessible_names() {
        checkNames(createTemporaryObject(mixComp, tc), "mix")
    }

    function test_trainer_values_use_the_egui_ranges() {
        const p = createTemporaryObject(trainerComp, tc)
        verify(p !== null)
        p.act("start", 5)
        compare(p.model.start, 20)
        p.act("target", 500)
        compare(p.model.target, 200)
        p.act("step", 0)
        compare(p.model.step, 0.1)
        p.act("every", 500)
        compare(p.model.every, 99)
        const e = find(p, "every")
        e.requested.connect(v => p.act("every", v))
        e.stepBy(-1, false)
        compare(p.model.every, 98)
    }

    function test_trainer_needs_a_loop_and_options_toggle() {
        const p = createTemporaryObject(trainerComp, tc)
        verify(!p.model.canStart)
        verify(!find(p, "toggle").enabled)
        mouseClick(find(p, "at-target-1"))
        compare(p.model.atTarget, 1)
        mouseClick(find(p, "gate"))
        verify(p.model.gate)
        verify(find(p, "gate").checked)
        mouseClick(find(p, "gate"))
        verify(!p.model.gate)
    }

    function test_trainer_controls_have_accessible_names() {
        checkNames(createTemporaryObject(trainerComp, tc), "trainer")
    }
}
