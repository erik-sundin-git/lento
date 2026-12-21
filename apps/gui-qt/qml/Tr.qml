// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick
import org.lento.app

// UI strings from the Fluent files (ADR 0010): `Tr.t(id)` or `Tr.t(id, { name: value })`.
// Reading `revision` inside `t` makes every binding that calls it re-evaluate when the
// language changes. The xtask check requires each literal id of a call to exist in the en and sv files.
QtObject {
    id: root

    readonly property TrBackend backend: TrBackend {}
    readonly property string language: backend.language

    function t(id: string, args: var): string {
        void backend.revision
        if (args === undefined || args === null)
            return backend.translate(id)
        const pairs = []
        for (const k of Object.keys(args))
            pairs.push(k, String(args[k]))
        return backend.translateArgs(id, pairs)
    }

    // `code` is `en`, `sv` or a `LANG`-style value.
    function setLanguage(code: string): void {
        backend.switchLanguage(code)
    }
}
