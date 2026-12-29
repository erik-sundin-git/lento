// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as Controls
import QtTest
import org.lento.app

// Q19 follow-up: the Fusion style uses allocated sizes in its implicit-width
// calculations. The drawer and confirmation dialog must not feed that back into
// their own widths (SPEC-GUI-001, SPEC-GUI-030).
TestCase {
    id: tc
    name: "layoutWidths"
    visible: true
    width: 1920
    height: 1000
    when: windowShown

    PlayerModel {
        id: model
    }

    Component {
        id: drawerComp
        Drawer {
            property real extraWidth: 0
            width: Math.max(340 * LentoStyle.scale, Math.ceil(tabsNeed)) + extraWidth
            height: 900
            player: model
        }
    }

    Component {
        id: confirmComp
        ConfirmDialog {
            title: Tr.t("qt-playlist-delete")
            message: "Practice"
        }
    }

    Component {
        id: spyComp
        SignalSpy { signalName: "confirmed" }
    }

    function checkTabs(drawer, bar) {
        tryVerify(() => {
            if (bar.implicitWidth !== drawer.tabsNeed || bar.width !== drawer.width || bar.count !== 5)
                return false
            for (let i = 0; i < bar.count; ++i) {
                const tab = bar.itemAt(i)
                const expected = tab.implicitWidth * Math.max(1, bar.width / drawer.tabsNeed)
                if (Math.abs(tab.width - expected) >= 0.5)
                    return false
            }
            return true
        })
    }

    function test_tabs_have_an_independent_natural_width() {
        failOnWarning(/(TabBar|TabButton): Binding loop detected for property "(implicitWidth|width)"/)
        const oldScale = LentoStyle.uiScale
        const oldLanguage = Tr.language
        try {
            LentoStyle.uiScale = 1
            Tr.setLanguage("en")
            const drawer = createTemporaryObject(drawerComp, tc)
            verify(drawer !== null)
            const bar = findChild(drawer, "drawerTabs")
            verify(bar !== null)
            checkTabs(drawer, bar)
            const before = bar.itemAt(0).width
            drawer.extraWidth = 100
            checkTabs(drawer, bar)
            verify(bar.itemAt(0).width > before)
            LentoStyle.uiScale = 2
            Tr.setLanguage("sv")
            checkTabs(drawer, bar)
            compare(bar.itemAt(0).font.pixelSize, 28)
        } finally {
            LentoStyle.uiScale = oldScale
            Tr.setLanguage(oldLanguage)
        }
    }

    function test_confirm_dialog_fits_text_and_buttons() {
        failOnWarning(/ConfirmDialog: Binding loop detected for property "(implicitWidth|width)"/)
        const oldScale = LentoStyle.uiScale
        try {
            LentoStyle.uiScale = 1
            const d = createTemporaryObject(confirmComp, tc)
            verify(d !== null)
            const spy = createTemporaryObject(spyComp, tc, { target: d })
            d.open()
            tryVerify(() => d.opened)
            verify(d.width >= d.implicitHeaderWidth)
            verify(d.width >= d.implicitFooterWidth)
            const before = d.width
            d.message = "A much longer practice playlist name for the width regression"
            tryVerify(() => d.width > before)
            verify(d.contentItem.width >= d.contentItem.implicitWidth - 0.5)
            LentoStyle.uiScale = 2
            tryVerify(() => d.contentItem.width >= d.contentItem.implicitWidth - 0.5)
            verify(d.standardButton(Controls.Dialog.Yes).visible)
            verify(d.standardButton(Controls.Dialog.No).visible)
            d.reject()
            compare(spy.count, 0)
            d.open()
            d.accept()
            compare(spy.count, 1)
        } finally {
            LentoStyle.uiScale = oldScale
        }
    }
}
