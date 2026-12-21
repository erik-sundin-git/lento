// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest

TestCase {
    name: "sample"

    function test_arithmetic() {
        compare(1 + 1, 2)
    }

    function test_item_geometry() {
        const item = createTemporaryObject(rect, this)
        verify(item !== null)
        compare(item.width, 40)
    }

    Component {
        id: rect
        Rectangle { width: 40; height: 10 }
    }
}
