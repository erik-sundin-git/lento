SPDX-License-Identifier: GPL-3.0-or-later

From the repository root in nix develop (Qt, Xvfb, lavapipe and FFmpeg):

    cargo build -p lento-gui
    bash packaging/linux/screenshots/capture.sh

The script renders main.png at 1600x900 for the README and AppStream. It creates
a synthetic song, playlist and session in a temporary directory. Check the
waveform, loop and marker labels before committing a new screenshot.
