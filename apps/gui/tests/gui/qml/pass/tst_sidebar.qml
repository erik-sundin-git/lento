// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls
import QtTest
import org.lento.app

// Q12: the sidebar's recent list and playlists, the drop handler and the relink dialog. The
// library works on temp directories (the test harness sets LENTO_SESSION_DIR and
// LENTO_PLAYLIST_DIR); file dialogs cannot be driven headless, so their handlers are called
// with a path.
TestCase {
    id: tc
    name: "sidebar"
    visible: true
    width: 400
    height: 700
    when: windowShown

    PlayerModel {
        id: model
    }

    LibraryModel {
        id: lib
    }

    Component {
        id: sidebarComp
        Sidebar {
            width: 300
            height: 650
            player: model
            library: lib
        }
    }

    // As in the shell: the sidebar with the window's file drop area on top.
    Component {
        id: shellComp
        Item {
            property alias side: side
            property alias files: files
            width: 300
            height: 650
            Sidebar {
                id: side
                anchors.fill: parent
                player: model
                library: lib
            }
            FileDrop {
                id: files
                anchors.fill: parent
                library: lib
            }
        }
    }

    Component {
        id: dropComp
        FileDrop {
            width: 100
            height: 100
            library: lib
        }
    }

    function find(item, objectName) {
        if (item.objectName === objectName)
            return item
        for (let i = 0; i < item.children.length; i++) {
            const r = find(item.children[i], objectName)
            if (r)
                return r
        }
        return null
    }

    function sidebar() {
        const s = createTemporaryObject(sidebarComp, tc)
        verify(s !== null)
        return s
    }

    function initTestCase() {
        // The runner seeds the recent list: "Seed A" (file exists) and seed-gone.wav (missing).
        const r = JSON.parse(lib.recent)
        compare(r.length, 2)
        compare(r[0].title, "seed-gone.wav")
        compare(r[1].title, "Seed A")
        compare(JSON.parse(lib.playlists).length, 0)
    }

    function test_1_empty_states() {
        const s = sidebar()
        const list = find(s, "recentList")
        compare(list.count, 2)
        verify(find(s, "newPlaylist") !== null)
        verify(find(s, "newPlaylist").Accessible.name !== "")
        compare(find(s, "prevTrack").visible, false)
    }

    function test_2_create_a_playlist_through_the_dialog() {
        const s = sidebar()
        const pl = find(s, "playlists")
        pl.askName(false)
        verify(pl.nameDialog.visible)
        pl.nameDialog.field.text = "Practice"
        pl.nameDialog.chosen("Practice")
        tryVerify(() => !pl.nameDialog.visible)
        compare(JSON.parse(lib.playlists).length, 1)
        compare(lib.active, 0)
        verify(!lib.createPlaylist("practice"))
        verify(lib.renamePlaylist(0, "Warm up"))
        compare(JSON.parse(lib.playlists)[0].name, "Warm up")
        verify(find(s, "playlistChoice").visible)
    }

    function test_3_add_tracks_reorder_and_remove() {
        const s = sidebar()
        lib.addTrack("/nonexistent/a.wav")
        lib.addTrack("file:///nonexistent/b%20b.wav")
        let rows = JSON.parse(lib.tracks)
        compare(rows.length, 2)
        compare(rows[1].title, "b b.wav")
        compare(rows[1].missing, true)
        const list = find(s, "trackList")
        compare(list.count, 2)
        lib.moveTrack(1, 0)
        compare(JSON.parse(lib.tracks)[0].title, "b b.wav")
        // The row buttons are named for screen readers.
        verify(find(s, "trackUp1").Accessible.name !== "")
        verify(find(s, "trackRemove0").Accessible.name !== "")
        lib.removeTrack(0)
        compare(JSON.parse(lib.tracks).length, 1)
        // A missing track does not open.
        compare(lib.playTrack(0), "")
    }

    function test_4_recent_rows_open_on_click_and_offer_a_playlist_choice() {
        const s = sidebar()
        const list = find(s, "recentList")
        compare(list.count, 2)
        tryVerify(() => find(list, "recentRow1") !== null) // delegates appear after the layout
        const gone = find(list, "recentRow0")
        const row = find(list, "recentRow1")
        verify(gone.Accessible.name.indexOf("seed-gone") >= 0, "name=[" + gone.Accessible.name + "]")
        const spy = createTemporaryObject(spyComp, tc, { target: s })
        mouseClick(gone)
        compare(spy.count, 0) // a missing file does not open
        mouseClick(row)
        compare(spy.count, 1)
        verify(spy.signalArguments[0][0].endsWith("seed-a.wav"))
        // The context menu: "Add to playlist" lists every playlist.
        lib.createPlaylist("Second")
        list.showMenu(1)
        const menu = list.contextMenu
        verify(menu.visible)
        verify(menu.path.endsWith("seed-a.wav"))
        menu.close()
        const path = JSON.parse(lib.recent)[1].path
        verify(lib.addRecentTo(1, path)) // what the submenu entry "Second" calls
        lib.selectPlaylist(1)
        const t = JSON.parse(lib.tracks)
        compare(t.length, 1)
        compare(t[0].title, "Seed A") // the stored title travels with the track
        lib.selectPlaylist(0)
        compare(JSON.parse(lib.tracks).length, 1) // the first playlist was not touched
    }

    function test_5_drop_opens_the_first_song_and_queues_the_rest() {
        const d = createTemporaryObject(dropComp, tc)
        const spy = createTemporaryObject(spyComp, tc, { target: d })
        d.handle(["file:///nonexistent/one.wav", "file:///nonexistent/two.flac", "file:///x/notes.txt"])
        compare(spy.count, 1)
        compare(spy.signalArguments[0][0], "/nonexistent/one.wav")
        compare(JSON.parse(lib.tracks).filter(t => t.title === "two.flac").length, 1)
        d.handle(["file:///x/notes.txt"])
        compare(spy.count, 1)
    }

    // Presses on `row` and moves to the middle of `target`; the button stays down.
    function dragTo(row, target) {
        const a = row.mapToItem(tc, row.width / 2, row.height / 2)
        const b = target.mapToItem(tc, target.width / 2, target.height / 2)
        mousePress(tc, a.x, a.y)
        for (let k = 1; k <= 8; k++)
            mouseMove(tc, a.x + (b.x - a.x) * k / 8, a.y + (b.y - a.y) * k / 8, 10, Qt.LeftButton)
        return b
    }

    // Named to run after the tests above (they run in name order and share `lib`).
    function test_8_a_recent_song_dragged_onto_the_playlist_is_added() {
        while (lib.active >= 0)
            lib.deletePlaylist(lib.active)
        const c = createTemporaryObject(shellComp, tc)
        const s = c.side
        const spy = createTemporaryObject(spyComp, tc, { target: s })
        const list = find(s, "recentList")
        const pl = find(s, "playlists")
        const zone = find(s, "songDrop")
        tryVerify(() => find(list, "recentRow1") !== null)
        const count = () => JSON.parse(lib.tracks).length

        // With no playlist yet the drop makes one.
        let b = dragTo(find(list, "recentRow1"), pl)
        verify(list.dragPath.endsWith("seed-a.wav"))
        tryVerify(() => zone.containsDrag)
        verify(!c.files.containsDrag) // not a file from outside
        compare(JSON.parse(lib.playlists).length, 0)
        mouseRelease(tc, b.x, b.y)
        compare(JSON.parse(lib.playlists).length, 1)
        compare(count(), 1)
        compare(JSON.parse(lib.tracks)[0].title, "Seed A")
        compare(list.dragPath, "")
        verify(!zone.containsDrag)
        compare(spy.count, 0) // a drag is not a click

        // Dropped back on the recent list: nothing.
        b = dragTo(find(list, "recentRow1"), find(list, "recentRow0"))
        mouseRelease(tc, b.x, b.y)
        compare(count(), 1)

        // A missing song does not drag.
        b = dragTo(find(list, "recentRow0"), pl)
        compare(list.dragPath, "")
        mouseRelease(tc, b.x, b.y)
        compare(count(), 1)

        // It joins the active playlist, and a click still opens.
        lib.createPlaylist("Other")
        lib.selectPlaylist(1)
        b = dragTo(find(list, "recentRow1"), pl)
        mouseRelease(tc, b.x, b.y)
        compare(count(), 1)
        lib.selectPlaylist(0)
        compare(count(), 1)
        mouseClick(find(list, "recentRow1"))
        compare(spy.count, 1)
    }

    Component {
        id: spyComp
        SignalSpy {
            signalName: "openRequested"
        }
    }

    function test_6_the_relink_dialog_asks_and_answers() {
        const d = createTemporaryObject(relinkComp, tc)
        verify(d !== null)
        compare(d.name, "")
        compare(d.visible, false)
        d.answer(true) // no question open: nothing happens
        compare(d.name, "")
    }

    Component {
        id: relinkComp
        Relink {
            player: model
        }
    }

    function test_7_the_audio_filter_lists_the_formats() {
        verify(lib.audioGlobs().indexOf("*.flac") >= 0)
        compare(lib.localPath("file:///tmp/a%20b.wav"), "/tmp/a b.wav")
        compare(lib.localPath("http://x/y"), "")
    }
}
