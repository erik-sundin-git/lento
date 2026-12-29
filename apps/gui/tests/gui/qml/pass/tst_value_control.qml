// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import org.lento.app

TestCase {
    id: tc
    name: "value_control"
    visible: true
    width: 400
    height: 100

    property var asked: []

    Component {
        id: speedComp
        ValueControl {
            name: "Speed"
            value: 100
            from: 20
            to: 200
            step: 5
            fineStep: 1
            defaultValue: 100
            decimals: 1
            compactDecimals: true
            suffix: "%"
            xFactor: 100
        }
    }

    Component {
        id: pitchComp
        ValueControl {
            name: "Semitones"
            value: 0
            from: -12
            to: 12
            step: 1
            defaultValue: 0
            suffix: " st"
            showSign: true
        }
    }

    Component {
        id: bpmComp
        ValueControl {
            name: "BPM"
            value: 0
            from: 20
            to: 300
            step: 1
            fineStep: 0.1
            decimals: 1
            optional: true
        }
    }

    function make(comp) {
        const c = createTemporaryObject(comp, tc)
        verify(c !== null)
        c.requested.connect(v => tc.asked.push(v))
        tc.asked = []
        return c
    }

    function test_speed_steps_5_and_fine_1() {
        const c = make(speedComp)
        c.stepBy(1, false)
        c.stepBy(-1, false)
        c.stepBy(1, true)
        compare(tc.asked, [105, 95, 101])
    }

    function test_speed_clamps_to_20_200() {
        const c = make(speedComp)
        c.value = 198
        c.stepBy(1, false)
        c.value = 22
        c.stepBy(-1, false)
        compare(tc.asked, [200, 20])
    }

    function test_pitch_steps_one_semitone_and_clamps() {
        const c = make(pitchComp)
        c.stepBy(1, false)
        c.value = 12
        c.stepBy(1, false)
        compare(tc.asked, [1, 12])
    }

    function test_reset_goes_to_default() {
        const c = make(speedComp)
        c.value = 140
        c.reset()
        compare(tc.asked, [100])
    }

    function test_typed_entry() {
        const c = make(speedComp)
        verify(c.commitText("75"))
        verify(c.commitText("75%"))
        verify(c.commitText("0.75x"))
        verify(c.commitText("0.75"))
        verify(c.commitText("0,75"))
        verify(c.commitText("1"))
        verify(c.commitText("4.9"))
        verify(c.commitText("5"))
        verify(c.commitText("0.75%"))
        verify(c.commitText("0.755"))
        verify(c.commitText("120.5 %"))
        verify(c.commitText("1.5X"))
        verify(c.commitText("500"))
        verify(!c.commitText("fast"))
        verify(!c.commitText("75%x"))
        verify(!c.commitText("75x%"))
        compare(tc.asked, [75, 75, 75, 75, 75, 100, 200, 20, 20, 75.5, 120.5, 150, 200])
        const p = make(pitchComp)
        verify(p.commitText("+3 st"))
        verify(p.commitText("-2"))
        compare(tc.asked, [3, -2])
    }

    function test_default_and_badge() {
        const c = make(speedComp)
        c.badge = "not 100%"
        verify(c.isDefault)
        compare(c.display, "100%")
        c.value = 80
        verify(!c.isDefault)
        compare(c.display, "80%")
        c.value = 75.5
        compare(c.display, "75.5%")
        c.value = 99.9
        verify(!c.isDefault)
        compare(c.display, "99.9%")
        const p = make(pitchComp)
        p.value = 2
        compare(p.display, "+2 st")
    }

    function test_buttons_have_accessible_names() {
        const c = make(speedComp)
        const names = []
        const walk = it => {
            if (it.Accessible && it.Accessible.name)
                names.push(it.Accessible.name)
            for (let i = 0; i < it.children.length; i++)
                walk(it.children[i])
        }
        walk(c)
        verify(names.length >= 3, "names: " + names)
    }

    // Q24: BPM typed, stepped, absent without a grid, reset clears.
    function test_bpm_typed_steps_and_clears() {
        const c = make(bpmComp)
        let cleared = 0
        c.cleared.connect(() => cleared++)
        compare(c.display, "--")
        verify(c.isDefault === false || c.value <= 0)
        c.stepBy(1, false)
        compare(tc.asked, [])
        verify(c.commitText("96"))
        compare(tc.asked, [96])
        c.value = 96
        compare(c.display, "96.0")
        c.stepBy(1, false)
        c.stepBy(-1, true)
        compare(tc.asked, [96, 97, 95.9])
        c.reset()
        compare(cleared, 1)
        compare(tc.asked.length, 3)
    }
}
