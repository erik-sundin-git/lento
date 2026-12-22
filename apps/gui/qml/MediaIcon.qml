// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// Q22: transport icons drawn by the app (plain geometric shapes), not font glyphs: the
// Unicode media symbols are missing from DejaVu, so they rendered as per-machine boxes.
// `kind`: prev, back, play, pause, stop, fwd, next. Sized from `size` (the button font).
Canvas {
    id: root

    property string kind: "play"
    property real size: 16
    property color color: "black"

    implicitWidth: size
    implicitHeight: size
    // Pure decoration: the owning button carries the accessible name.
    Accessible.ignored: true

    onKindChanged: requestPaint()
    onColorChanged: requestPaint()
    onWidthChanged: requestPaint()
    onHeightChanged: requestPaint()

    onPaint: {
        const ctx = getContext("2d")
        ctx.reset()
        ctx.fillStyle = root.color
        const s = Math.min(width, height)
        const u = s / 16
        ctx.translate((width - s) / 2, (height - s) / 2)
        // Right-pointing triangle with its left edge at x, spanning w by h, centred on y = 8.
        function tri(x, w, h, dir) {
            ctx.beginPath()
            if (dir > 0) {
                ctx.moveTo(x * u, (8 - h / 2) * u)
                ctx.lineTo((x + w) * u, 8 * u)
                ctx.lineTo(x * u, (8 + h / 2) * u)
            } else {
                ctx.moveTo((x + w) * u, (8 - h / 2) * u)
                ctx.lineTo(x * u, 8 * u)
                ctx.lineTo((x + w) * u, (8 + h / 2) * u)
            }
            ctx.closePath()
            ctx.fill()
        }
        function bar(x, w) {
            ctx.fillRect(x * u, 3 * u, w * u, 10 * u)
        }
        switch (root.kind) {
        case "play":
            tri(3, 11, 12, 1)
            break
        case "pause":
            bar(3.5, 3.5)
            bar(9, 3.5)
            break
        case "stop":
            ctx.fillRect(3.5 * u, 3.5 * u, 9 * u, 9 * u)
            break
        case "prev":
            bar(2, 2.5)
            tri(5, 9, 10, -1)
            break
        case "next":
            tri(2, 9, 10, 1)
            bar(11.5, 2.5)
            break
        case "back":
            tri(1, 7, 10, -1)
            tri(8, 7, 10, -1)
            break
        case "fwd":
            tri(1, 7, 10, 1)
            tri(8, 7, 10, 1)
            break
        }
    }
}
