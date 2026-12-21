// SPDX-License-Identifier: GPL-3.0-or-later
// Must fail: `qmltest.rs` asserts the runner reports this message as a Rust failure.
import QtQuick
import QtTest

TestCase {
    name: "failing"

    function test_wrong_sum() {
        compare(1 + 1, 3)
    }
}
