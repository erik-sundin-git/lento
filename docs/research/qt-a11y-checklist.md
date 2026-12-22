<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Qt GUI accessibility: manual Orca + Accerciser check (spike S4, SPEC-GUI-031)

Owner's check before the GUI switch (Q18). About 20 min per desktop (GNOME and KDE). Automated
coverage already exists (`apps/gui-qt/tests/gui-qt/a11y.rs`, `qml/a11y/tst_a11y.qml`: names,
roles, waveform proxies, Tab order through `QAccessible`); this list checks that the **AT-SPI
bridge** carries them to a real screen reader.

## Setup
1. `nix develop -c cargo build --release -p lento-gui-qt` (repo root).
2. Make a test song: `sox -n -r 44100 -c 1 /tmp/a11y.wav synth 30 sine 220` (or any file).
3. Turn accessibility on: GNOME Settings > Accessibility > Screen Reader on; KDE: start
   `orca` from a terminal (Qt needs `QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1` if the app was started
   before the bridge: export it for all steps below).
4. Start the app: `QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 target/release/lento-gui-qt` and open the
   song (Ctrl+O). Set a loop (`[` for A, `]` for B) and a marker (`M`) near 0:03.

## A. Accerciser (tree)
Start `nix run nixpkgs#accerciser`; pick "Lento" in the left tree.
- [ ] Window "Lento" has a menu bar with File, View, Edit, Playback, Help.
- [ ] Panes "Library sidebar", "Drawer", and a tool bar "Transport" exist.
- [ ] Under the waveform area: Slider "Waveform" (Value shows the position in seconds),
      "Playhead 0:0x.x", Buttons "Loop A 0:0x.x", "Loop B 0:0x.x", "marker Marker 1 0:0x.x",
      and a second Slider "Waveform overview".
- [ ] Every button/slider/check box in the Transport bar and drawer has a name (no empty
      names, no "unknown" roles). Note any that do.
- [ ] Interface tab on "Loop A": the Action interface lists "Press"; double-click it in
      Accerciser: the playhead jumps to loop A.
- [ ] On "Waveform" (Value interface): the current value follows the playhead while playing.

## B. Orca (speech)
Start `orca`. Use Tab / Shift+Tab to move; keys below are the app's own.
- [ ] Tab from the menu bar: Orca says each stop with name and role, e.g. "New playlist, button",
      "Resize the library sidebar, splitter", "Waveform, slider", "Save loop, button". The
      order is: library sidebar, waveform, drawer, transport bar (menus open with Alt).
- [ ] Every Tab stop shows a visible focus ring (the waveform: accent outline).
- [ ] Focus "Waveform": Orca says "Waveform slider" and the position.
- [ ] Play with the waveform focused (Space): Orca does not talk constantly (the value may be
      announced about once a second at most).
- [ ] Loop A/B and the markers are not Tab stops; reach them with flat review. Orca review keys (Orca+Left/Right on laptop layout, or KP 4/6 on desktop layout) over the
      waveform area read: "Playhead 0:03.3", "Loop A 0:02.0", "Loop B 0:06.0", "marker Marker 1 ...".
- [ ] Transport buttons: "Play"/"Pause", "Stop", "Back 2 s", "Forward 2 s", "Loop" read with their
      state (checked / not checked for toggles).
- [ ] Speed, pitch, cents: Orca says the control name and value ("Speed value", spin/edit).
- [ ] Open Help (Help menu) and Settings: Orca announces the dialog title; Esc closes
      it and focus returns to the main window.
- [ ] Enter on a focused button activates it. (Space plays even on a focused button: the window
      key filter takes it, as in the egui app; not a bug.)

## C. Record the result
For each desktop: pass/fail per box, Orca version, Qt version (`qmake6 -v`), and for each failure the Accerciser path plus what Orca said. Put it
in `docs/milestones/M7.md` (or an issue). A failure that is a missing name or role is a one-line
`Accessible.*` fix in `apps/gui-qt/qml`; a bridge failure (nothing in Accerciser) means check
`QT_LINUX_ACCESSIBILITY_ALWAYS_ON`, `at-spi2-core` running, and `QT_ACCESSIBILITY=1`.
